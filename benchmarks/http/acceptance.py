"""Loopback HTTP reference checks. Timings include the host, not agent work."""

from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager
from http.client import HTTPConnection
import itertools
import json
import os
import shutil
from pathlib import Path
import signal
import sqlite3
import statistics
import subprocess
import sys
import tempfile
from time import perf_counter_ns
from urllib.parse import urlsplit


ROOT = Path(__file__).resolve().parents[2]
CONTROLLER = ROOT / "showcase/controller"
SHIPPING = ROOT / "showcase/shipping"
ORDERS = ROOT / "showcase/orders"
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
    if isinstance(body, (dict, list)):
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
    expect(sorted(spec["paths"]), ["/checkout", "/free_shipping", "/quote"])
    schema = spec["paths"]["/quote"]["post"]["requestBody"]["content"]["application/json"]["schema"]
    expect(schema["properties"]["grams"], {"type": "integer", "minimum": 1, "maximum": 30000})
    method = spec["paths"]["/checkout"]["post"]["requestBody"]["content"]["application/json"]["schema"]
    expect(method["properties"]["method"], {"type": "string", "enum": ["standard", "express"]})
    with server([deploy / cli.name, "serve-built", deploy, *BIND], dict(os.environ, PATH="")) as url:
        expect(request(url, "/openapi.json"), spec)
        order = {"subtotal_cents": 5000, "express": True}
        expect(request(url, "/free_shipping", order), {"eligible": False})
        expect(request(url, "/quote", dict(order, grams=1001)), {"shipping_cents": 1095})
        request(url, "/quote", dict(order, grams=0), 422)
        request(url, "/base_price", {"grams": 10}, 404)
        feedback_checks(cli, url, work)
        def quote(i):
            return request(url, "/quote", dict(order, grams=i, express=False))
        with ThreadPoolExecutor(4) as pool:
            expect(list(pool.map(quote, range(1, 13))), [{"shipping_cents": 0}] * 12)


def feedback_checks(cli, url, work):
    info = json.loads(subprocess.check_output([cli, "service-spec", SHIPPING, "checkout"]))
    expect(info["outputs"]["total_cents"]["args"], ["order_id", "grams", "subtotal_cents", "method"])
    expect(info["outputs"]["total_cents"]["function"], "checkout")
    expect(info["inputs"]["method"]["choices"], ["standard", "express"])
    report = json.loads(subprocess.check_output([cli, "service-test", SHIPPING]))
    expect(report["ok"], True)
    cases = json.loads((SHIPPING / "cases.json").read_text())
    for case in cases:
        expect(request(url, "/" + case["operation"], case["input"]), case["expect"])
    reference = '注文 🚚 "A"\n\x00:123'
    order = dict(cases[0]["input"], order_id=reference)
    expect(request(url, "/checkout", order), dict(cases[0]["expect"], order_id=reference))
    invalid = {"grams": 0, "subtotal_cents": False, "method": "air", "extra": 1}
    quote = request(url, "/quote", {"grams": 0, "express": "true", "extra": 1}, 422)
    expect([i["field"] for i in quote["issues"]], ["express", "grams", "subtotal_cents", "extra"])
    detail = request(url, "/checkout", invalid, 422)
    expect({i["field"]: i["code"] for i in detail["issues"]},
           {"grams": "range", "subtotal_cents": "type", "method": "choice",
            "order_id": "missing", "extra": "unknown"})
    # A bad case must not hide a second mismatch or a subsequent passing case.
    path = work / "mixed.json"
    path.write_text(json.dumps([
        dict(cases[0], input=invalid),
        dict(cases[0], expect=dict(cases[0]["expect"], delivery="wrong", total_cents=0)),
        dict(cases[0], operation="unknown"), cases[1],
    ]))
    run = subprocess.run([cli, "service-test", SHIPPING, path], capture_output=True)
    expect(run.returncode, 1)
    records = json.loads(run.stdout)["cases"]
    expect([case["ok"] for case in records], [False, False, False, True])
    expect(records[0]["detail"], detail)
    expect([issue["field"] for issue in records[1]["detail"]["issues"]], ["delivery", "total_cents"])
    expect(records[2]["detail"]["available"], ["checkout", "free_shipping", "quote"])


def decision_checks(cli, work):
    app = work / "decision"
    shutil.copytree(SHIPPING, app)
    rules = app / "quote.rules.json"
    command = [cli, "service-test", app, rules]
    good = json.loads(subprocess.check_output(command))
    expect(len(good["cases"]), 48)
    expect(sorted({case["rule"] for case in good["cases"]}), list(range(7)))

    # One missing interval and one double match, diagnosed before worker build.
    table = json.loads(rules.read_text())
    table["rules"][5]["when"]["grams"] = [1000, 4999]
    invalid = work / "invalid.json"
    invalid.write_text(json.dumps(table))
    result = subprocess.run([cli, "service-test", app, invalid], capture_output=True)
    expect(result.returncode, 1)
    issues = json.loads(result.stderr)["issues"]
    expect(sorted({(i["code"], i["input"]["grams"], tuple(i["rules"])) for i in issues}),
           [("gap", 5000, ()), ("overlap", 1000, (4, 5))])

    pricing = app / "src/pricing.isk"
    pricing.write_text(pricing.read_text().replace("grams <= 5000", "grams < 5000"))
    expect(json.loads(subprocess.check_output(command[:-1]))["ok"], True)
    result = subprocess.run(command, capture_output=True)
    expect(result.returncode, 1)
    failures = [case for case in json.loads(result.stdout)["cases"] if not case["ok"]]
    expect(len(failures), 6)
    expect(sorted({case["input"]["grams"] for case in failures}), [5000])
    expect(sorted({case["rule"] for case in failures}), [2, 5])


def workflow_checks(cli, work):
    app = work / "workflow"
    shutil.copytree(ORDERS, app)
    def run(*args, status=0):
        result = subprocess.run([cli, *args], cwd=app, capture_output=True)
        if result.returncode != status:
            raise AssertionError((args, result.stderr, result.stdout))
        return json.loads(result.stdout or result.stderr)

    info = run("context", "stock::within_limit")
    expect(info["callers"], ["allowed", "stock::decision"])
    expect(sorted(info["operations"]), ["allowed", "reserve", "reserve_line"])
    expect(info["operations"]["reserve_line"]["batch_max"], 32)
    expect(sorted(info["fixtures"]), ["allowed.rules.json", "cases.json"])
    expect(info["tests"], ["verify_last_unit", "verify_limit", "verify_refusal"])
    span = info["definition"]
    expect(Path(span["path"]).read_bytes()[span["start"]:span["end"]].decode(), span["source"])
    expect(span["source"].startswith("pub fn within_limit"), True)
    expect(len(run("verify")["tests"]), 4)
    warm = run("verify", "--changed")
    expect(len(warm["reused"]), 4)
    expect(all(f["reused"] for f in warm["fixtures"].values()), True)
    stock = app / "src/stock.isk"
    stock.write_text(stock.read_text().replace("quantity <= 25", "quantity < 25"))
    changed = run("verify", "--changed", status=1)
    expect(changed["reused"], ["verify_discount"])
    expect(changed["fixtures"]["discount.rules.json"]["reused"], True)
    expect(changed["fixtures"]["allowed.rules.json"]["failures"][0]["input"], {"quantity": 25})
    expect(changed["fixtures"]["cases.json"]["ok"], False)
    expect(run("verify", "--changed", status=1)["reused"],
           ["verify_last_unit", "verify_refusal", "verify_discount"])
    full = run("verify", status=1)
    def failures(report):
        return ([test["symbol"]["name"] for test in report["tests"] if test["status"] != "passed"],
                {name: suite["failures"] for name, suite in report["fixtures"].items() if not suite["ok"]})
    expect(failures(changed), failures(full))
    expect(failures(full)[0], ["verify_limit"])
    # Follow the public forwarder to its policy. Stale and failing plans
    # must leave the entire project source intact.
    plan = ["plan-rules", ".", "allowed.rules.json"]
    preview = run(*plan)
    expect(preview["target"], "stock::within_limit")
    original = stock.read_bytes()
    example = app / "cases.json"
    clean = example.read_text()
    example.write_text(clean.replace('"total_cents": 6728', '"total_cents": 0'))
    stale = run(*plan, "--apply", preview["snapshot"], status=1)
    expect("ISK-EDIT-005" in stale["error"], True)
    rejected = run(*plan, "--apply", run(*plan)["snapshot"], status=1)
    expect(rejected["applied"], False)
    expect(stock.read_bytes() == original, True)
    example.write_text(clean)
    expect(run(*plan, "--apply", preview["snapshot"])["applied"], True)
    expect(run("verify")["ok"], True)
    expect(run(*plan)["edit"]["replacement"], preview["edit"]["replacement"])
    discount = app / "discount.rules.json"
    discount.write_text(discount.read_text().replace('"percent": 10', '"percent": 7'))
    expect(run("verify", "--changed", status=1)["fixtures"]["discount.rules.json"]["ok"], False)
    entry = app / "src/main.isk"
    entry.write_text(entry.read_text().replace("verify_limit()", "verify_limit(unused: bool)"))
    expect(run("verify", "--changed", status=1)["ok"], False)
    shutil.copyfile(ORDERS / "src/main.isk", entry)
    (app / "service.toml").unlink()
    expect(run("verify", "--changed", status=1)["ok"], False)


def batch_checks(cli, bundle):
    with server([cli, "serve-built", bundle, *BIND]) as url:
        path = "/batch/reserve_line"
        spec = request(url, "/openapi.json")["paths"][path]["post"]
        expect(spec["requestBody"]["content"]["application/json"]["schema"]["maxItems"], 32)
        row = dict(known=True, available=20, quantity=10, unit_cents=299)
        request(url, "/batch/reserve", [row], 404)
        request(url, path, [], 422)
        request(url, path, [row]*33, 422)
        request(url, path, '[{"known":true,"known":false}]', 400)
        errors = request(url, path, [dict(row, quantity=0), row, dict(row, known=1)], 422)
        expect([e["index"] for e in errors["issues"]], [0, 2])
        rows = [dict(row, unit_cents=i+1) for i in range(32)]
        expect(request(url, path, rows), [request(url, "/reserve_line", r) for r in rows])


def cart_checks(url, db):
    a = dict(sku="C1", quantity=10)
    b = dict(sku="C2", quantity=2)
    cart = dict(order_id="cart", items=[a, b])
    for line, price in [(a, 299), (b, 100)]:
        request(url, "/products", dict(sku=line["sku"], available=10, unit_cents=price), 201)
    for invalid in [[], [a,a], [a,None], [dict(b, quantity=True)], [a]*33]:
        request(url, "/orders", dict(cart, items=invalid), 422)
    bad = [a, dict(b, quantity=11), dict(b, sku="missing")]
    errors = request(url, "/orders", dict(cart, items=bad), 409)
    expect([(e["index"], e["sku"], e["error"]) for e in errors["issues"]],
           [(1, "C2", "insufficient_stock"), (2, "missing", "unknown_product")])
    expect(request(url, "/products/C1")["available"], 10)
    with sqlite3.connect(db) as conn:
        conn.execute("""CREATE TRIGGER reject_line BEFORE INSERT ON order_lines WHEN NEW.position=1
                        BEGIN SELECT RAISE(ABORT, 'second line'); END""")
        request(url, "/orders", cart, 503)
        conn.execute("DROP TRIGGER reject_line")
    conn.close()
    request(url, "/orders/cart", None, 404)
    for sku in ["C1", "C2"]:
        expect(request(url, "/products/"+sku)["available"], 10)
    receipt = request(url, "/orders", cart, 201)
    expect(receipt, dict(order_id="cart", status="reserved", total_cents=2891, discount_cents=299,
                         items=[dict(a, unit_cents=299, total_cents=2691, discount_cents=299),
                                dict(b, unit_cents=100, total_cents=200, discount_cents=0)]))
    expect(request(url, "/orders", cart), receipt)
    request(url, "/orders", dict(cart, items=[b,a]), 409)
    request(url, "/products/C2/restock", {"quantity":999991}, 409)
    expect(request(url, "/products/C2")["available"], 8)
    return cart, receipt


def order_checks(cli, work):
    db = work / "shop.db"
    # A previous installation already deducted its reserved stock.
    with sqlite3.connect(db) as conn:
        conn.executescript("""
            CREATE TABLE products(sku TEXT PRIMARY KEY, unit_cents INTEGER, available INTEGER);
            INSERT INTO products VALUES ('old', 35, 3);
            CREATE TABLE orders(order_id TEXT PRIMARY KEY, sku TEXT, quantity INTEGER,
                                unit_cents INTEGER, discount_cents INTEGER, total_cents INTEGER, status TEXT);
            INSERT INTO orders VALUES ('legacy','old',2,35,0,70,'reserved');
        """)
    conn.close()
    command = [sys.executable, ORDERS / "shop.py", "--db", db, "--port", "0", "--isk", cli]
    with server(command) as url:
        legacy = dict(order_id="legacy", sku="old", quantity=2)
        expect(request(url, "/orders", legacy)["total_cents"], 70)
        expect(request(url, "/products/old")["available"], 3)
        cart, stored = cart_checks(url, db)
        item = {"sku": "A1", "available": 11, "unit_cents": 299}
        expect(request(url, "/products", item, 201), item)
        request(url, "/products", item, 409)
        request(url, "/orders", {"quantity": True}, 422)
        request(url, "/orders", '{"sku":"A1","sku":"B2"}', 400)
        body = {"order_id": "first", "sku": "A1", "quantity": 10}
        request(url, "/orders", dict(body, quantity=26), 409)
        # An insert failure after the stock update must roll back both changes.
        with sqlite3.connect(db) as db_conn:
            db_conn.execute("""CREATE TRIGGER reject BEFORE INSERT ON order_lines
                               BEGIN SELECT RAISE(ABORT, 'seeded'); END""")
            request(url, "/orders", body, 503)
            expect(request(url, "/products/A1"), item)
            db_conn.execute("DROP TRIGGER reject")
        db_conn.close()
        receipt = request(url, "/orders", body, 201)
        expect(receipt, dict(body, unit_cents=299, discount_cents=299, total_cents=2691, status="reserved"))
        expect(request(url, "/orders", body), receipt)
        request(url, "/orders", dict(body, quantity=1), 409)
        expect(request(url, "/products/A1")["available"], 1)

        def claim(i):
            conn = HTTPConnection(url.hostname, url.port, timeout=8)
            try:
                payload = dict(order_id=f"last-{i}", items=[
                    dict(sku="C2", quantity=1), dict(sku="A1", quantity=1)])
                conn.request("POST", "/orders", json.dumps(payload), {"Content-Type":"application/json"})
                response = conn.getresponse()
                data = json.loads(response.read())
                if response.status == 409:
                    expect(data["issues"], [dict(index=1, sku="A1", error="insufficient_stock", available=0)])
                return response.status
            finally:
                conn.close()
        with ThreadPoolExecutor(5) as pool:
            expect(sorted(pool.map(claim, range(5))), [201, 409, 409, 409, 409])
        expect(request(url, "/products/A1")["available"], 0)
        expect(request(url, "/products/C2")["available"], 7)
    # Restart with a separately built policy and the same SQLite file.
    bundle = work / "order-bundle"
    subprocess.check_output([cli, "build-service", ORDERS, bundle])
    batch_checks(cli, bundle)
    with server([*command, "--bundle", bundle]) as url:
        expect(request(url, "/orders/first"), receipt)
        expect(len(request(url, "/orders")), 4)
        expect(request(url, "/orders", cart), stored)
        for _ in range(2):
            expect(request(url, "/orders/cart/cancel", {}), dict(stored, status="cancelled"))
        expect(request(url, "/orders", cart)["status"], "cancelled")
        expect(request(url, "/products/C1")["available"], 10)
        expect(request(url, "/products/C2")["available"], 9)
        request(url, "/orders/legacy/cancel", {})
        expect(request(url, "/products/old")["available"], 5)
        request(url, "/products/A1/restock", {"quantity": 1000000}, 409)
        for _ in range(2):
            expect(request(url, "/orders/first/cancel", {})["status"], "cancelled")
        expect(request(url, "/orders", body)["status"], "cancelled")
        expect(request(url, "/products/A1")["available"], 10)
        expect(request(url, "/products/A1/restock", {"quantity": 3})["available"], 13)


def scaffold_checks(cli, work):
    decision_checks(cli, work)
    app = work / "shop"
    subprocess.check_output([cli, "new", app, "--service"])
    subprocess.check_output([cli, "test", app, "verify_total"])
    subprocess.check_output([cli, "service-test", app])
    with server([cli, "serve", app, *BIND]) as url:
        expect(request(url, "/total", {"quantity": 3, "price_cents": 250}), {"total_cents": 750})
    config = app / "service.toml"
    for invalid in ["[post.missing]", "[post.main]", "[post.total]\nbounds={foo=[0,1]}",
                    "[post.total]\nbounds={quantity=[9,2]}", "[post.total]\nchoices={quantity=['one']}",
                    "[post.total]\nfields={price='total'}"]:
        config.write_text(invalid + '\nresult="value"\n')
        result = subprocess.run([cli, "service-spec", app], capture_output=True)
        if result.returncode != 1 or b"ISK-SERVICE-001" not in result.stderr:
            raise AssertionError(result)
    config.write_text('[post.summary.fields]\nfirst="first"\nsecond="second"\n')
    (app / "src/main.isk").write_text(
        "fn first(id: u64) -> u64 { id }\nfn second(id: text) -> text { id }\nfn main() {}")
    conflict = subprocess.run([cli, "service-spec", app], capture_output=True)
    if conflict.returncode != 1 or b"conflicting types" not in conflict.stderr:
        raise AssertionError(conflict)
    config.write_text('[post.divide]\nresult="value"\n[post.both.fields]\na="echo"\nb="divide"\n')
    (app / "src/main.isk").write_text(
        "fn divide(n: u64) -> u64 { let log = print(n); 12 / n }\n"
        "fn echo(key: text) -> text { key }\n"
        "fn main() { print(1 / 0) }\n")
    with server([cli, "serve", app, *BIND]) as url:
        failure = request(url, "/both", {"n": 0, "key": "hidden"}, 500)
        expect(failure, {"error":"ISK handler failed"})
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
        workflow_checks(cli, Path(directory))
        order_checks(cli, Path(directory))
    print("Shipping, scaffold, policy batches, atomic carts, migration and recovery passed.")
