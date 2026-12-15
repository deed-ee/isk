"""Loopback HTTP reference checks. Timings include the host, not agent work."""

from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager
from http.client import HTTPConnection
import itertools
import json
import os
from pathlib import Path
import signal
import statistics
import subprocess
import sys
import tempfile
from time import perf_counter_ns
from urllib.parse import urlsplit


ROOT = Path(__file__).resolve().parents[2]
CONTROLLER = ROOT / "showcase/controller"
SHIPPING = ROOT / "showcase/shipping"
BIND = ["--bind", "127.0.0.1:0"]


def build_cli():
    output = subprocess.check_output(
        ["cargo", "build", "--locked", "--bin", "isk", "--message-format=json"],
        cwd=ROOT, text=True,
    )
    return Path(next(row["executable"] for row in map(json.loads, output.splitlines())
                     if row.get("executable") and row["target"]["name"] == "isk"))


@contextmanager
def server(command, env=None):
    with subprocess.Popen(command, stdout=subprocess.PIPE, text=True, env=env) as process:
        try:
            with ThreadPoolExecutor(1) as pool:
                try:
                    line = pool.submit(process.stdout.readline).result(timeout=30)
                except TimeoutError:
                    process.kill()
                    raise
            yield urlsplit(json.loads(line)["listening"])
        finally:
            if process.poll() is None:
                if os.name == "posix" and command[0] != sys.executable:
                    process.send_signal(signal.SIGINT)
                else:
                    process.terminate()
                try:
                    process.wait(timeout=8)
                except subprocess.TimeoutExpired:
                    process.kill()
                    raise


def request(url, path, body=None, status=200, media="application/json"):
    conn = HTTPConnection(url.hostname, url.port, timeout=6)
    if isinstance(body, dict):
        body = json.dumps(body)
    try:
        conn.request("GET" if body is None else "POST", path, body, {"Content-Type": media})
        response = conn.getresponse()
        data = json.loads(response.read())
        if response.status != status or (status >= 400 and not data.get("error")):
            raise AssertionError((path, status, response.status, data))
        return data
    finally:
        conn.close()


def expect(actual, expected):
    if json.dumps(actual, sort_keys=True) != json.dumps(expected, sort_keys=True):
        raise AssertionError((actual, expected))


def controller(url, label):
    expect(request(url, "/health"), {"ok": True})
    # Independent state × event oracle, with interlock blocked then clear.
    table = (("00030", "11431", "22432", "33333", "44434"),
             ("10030", "12431", "22432", "33334", "14434"))
    times = []
    for state, event, clear in itertools.product(range(5), range(5), [False, True]):
        body = {"event": event, "interlock_clear": clear, "state": state}
        start = perf_counter_ns()
        result = request(url, "/transition", body)
        times.append(perf_counter_ns() - start)
        expect(result, {"next_state": int(table[clear][state][event])})
    invalid = [
        ("{", 400), ("[]", 400), ("{}{}", 400),
        ('{"state":0,"state":1,"event":1,"interlock_clear":true}', 400),
        ({}, 422), ({**body, "extra": 0}, 422), ({**body, "state": -1}, 422),
        ({**body, "state": 5}, 422), ({**body, "event": 99}, 422),
        ({**body, "event": True}, 422), ({**body, "event": 1.0}, 422),
        ({**body, "state": "1"}, 422), ({**body, "interlock_clear": 0}, 422),
        ({**body, "interlock_clear": None}, 422), (" " * 16385, 413),
    ]
    for payload, expected in invalid:
        request(url, "/transition", payload, expected)
    request(url, "/transition", body, 415, "text/plain")
    request(url, "/transition", status=405)
    request(url, "/advance", body, 404)
    print(json.dumps({"reference": label, "valid": len(times), "invalid": len(invalid)+3,
                      "median_http_ns": statistics.median(times)}))


def bundle_checks(cli, work):
    bundle = work / "bundle"
    subprocess.check_output([cli, "build-service", SHIPPING, bundle])
    # Move the artifact and start with no Rust tools or source lookup.
    deploy = bundle.rename(work / "deployed")
    spec = json.loads(subprocess.check_output([cli, "service-spec", SHIPPING]))
    expect(sorted(spec["paths"]), ["/free_shipping", "/quote"])
    schema = spec["paths"]["/quote"]["post"]["requestBody"]["content"]["application/json"]["schema"]
    expect(schema["properties"]["grams"], {"type": "integer", "minimum": 1, "maximum": 30000})
    with server([deploy / cli.name, "serve-built", deploy, *BIND], dict(os.environ, PATH="")) as url:
        expect(request(url, "/openapi.json"), spec)
        order = {"subtotal_cents": 5000, "express": True}
        expect(request(url, "/free_shipping", order), {"eligible": False})
        expect(request(url, "/quote", dict(order, grams=1001)), {"shipping_cents": 1095})
        request(url, "/quote", dict(order, grams=0), 422)
        request(url, "/base_price", {"grams": 10}, 404)
        def quote(i):
            return request(url, "/quote", dict(order, grams=i, express=False))
        with ThreadPoolExecutor(4) as pool:
            expect(list(pool.map(quote, range(1, 13))), [{"shipping_cents": 0}] * 12)


def scaffold_checks(cli, work):
    app = work / "shop"
    subprocess.check_output([cli, "new", app, "--service"])
    subprocess.check_output([cli, "test", app, "verify_total"])
    with server([cli, "serve", app, *BIND]) as url:
        expect(request(url, "/total", {"quantity": 3, "price_cents": 250}), {"total_cents": 750})
    config = app / "service.toml"
    for invalid in ["[post.missing]", "[post.main]", "[post.total]\nbounds={foo=[0,1]}",
                    "[post.total]\nbounds={quantity=[9,2]}"]:
        config.write_text(invalid + '\nresult="value"\n')
        result = subprocess.run([cli, "service-spec", app], capture_output=True)
        if result.returncode != 1 or b"ISK-SERVICE-001" not in result.stderr:
            raise AssertionError(result)
    config.write_text('[post.divide]\nresult="value"\n')
    (app / "src/main.isk").write_text(
        "fn divide(n: u64) -> u64 { let log = print(n); 12 / n }\n"
        "fn main() { print(1 / 0) }\n")
    with server([cli, "serve", app, *BIND]) as url:
        request(url, "/divide", {"n": 0}, 500)
        expect(request(url, "/divide", {"n": 3}), {"value": 4})


if __name__ == "__main__":
    cli = build_cli()
    with server([cli, "serve", CONTROLLER, *BIND]) as address:
        controller(address, "isk")
    with server([sys.executable, Path(__file__).with_name("reference.py")]) as address:
        controller(address, "python")
    with tempfile.TemporaryDirectory() as directory:
        bundle_checks(cli, Path(directory))
        scaffold_checks(cli, Path(directory))
    print("Shipping bundle, concurrency, service scaffold and failure recovery passed.")
