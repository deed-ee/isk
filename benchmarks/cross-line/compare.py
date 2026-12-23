"""Cross-line cart rule without collection syntax: where do defects escape?

Works on temporary copies of showcase/orders. This is a scripted reference,
not an agent trial.
"""

import argparse
from concurrent.futures import ThreadPoolExecutor
import json
from pathlib import Path
import random
import shutil
import statistics
import subprocess
import sys
import tempfile
from time import perf_counter_ns

HERE = Path(__file__).resolve().parent
ORDERS = HERE.parents[1] / "showcase/orders"
sys.path[:0] = [str(HERE.parent / "http"), str(ORDERS)]
from acceptance import BIND, build_cli, request, server
from shop import Problem, check_line


def oracle(cart):
    """Independent whole-cart calculation in Python."""
    subtotal = 0
    for quantity, price in cart:
        gross = quantity * price
        subtotal += gross - (gross // 10 if quantity >= 10 else 0)
    discount = subtotal // 20 if len(cart) >= 2 and subtotal >= 10000 else 0
    return {"discount_cents": discount, "total_cents": subtotal - discount}


def aggregate(url, cart, field="total_cents"):
    """One line batch, a host-side sum, then one scalar cart decision."""
    rows = request(url, "/batch/reserve_line", [
        dict(known=True, available=q, quantity=q, unit_cents=p) for q, p in cart])
    subtotal = sum(row["total_cents"] for row in rows)
    if field == "gross":
        subtotal += sum(row["discount_cents"] for row in rows)
    return request(url, "/cart_total", dict(subtotal_cents=subtotal, lines=len(cart)))


def fold(url, cart, threaded=True):
    """ISK owns the sum; the host carries the state between requests."""
    state = dict(subtotal_cents=0, lines=0)
    for quantity, price in cart:
        result = request(url, "/add_line", dict(state, quantity=quantity, unit_cents=price))
        state = result if threaded else dict(result, subtotal_cents=0)
    return request(url, "/cart_total", state)


# name: (file, original, replacement)
DEFECTS = {
    "baseline": None,
    "policy_threshold": ("main.isk", "subtotal_cents < 10000", "subtotal_cents <= 10000"),
    "policy_sums_gross": ("main.isk", "subtotal_cents + line.total_cents",
                          "subtotal_cents + line.total_cents + line.discount_cents"),
    "refusal_misspelled": ("stock.isk", '"insufficient_stock"', '"insufficent_stock"'),
    "refusal_added": ("stock.isk", "if within_limit(quantity) {",
                      'if quantity == 13 { "discontinued" } else { if within_limit(quantity) {'),
}


def stage(work, name):
    app = work / name
    shutil.copytree(ORDERS, app, ignore=shutil.ignore_patterns(".isk-build", "__pycache__"))
    # Records must precede the functions in the entry file.
    records, functions = (HERE / "cart.isk").read_text().split("\nfn ", 1)
    entry = app / "src/main.isk"
    imports, code = entry.read_text().split("\n", 1)
    entry.write_text(f"{imports}\n{records}{code}\nfn {functions}")
    with (app / "service.toml").open("a") as file:
        file.write((HERE / "service.toml").read_text())
    cases = app / "cases.json"
    cases.write_text(json.dumps(json.loads(cases.read_text()) +
                                json.loads((HERE / "cases.json").read_text())))
    if DEFECTS[name]:
        file, before, after = DEFECTS[name]
        path = app / "src" / file
        text = path.read_text()
        if text.count(before) != 1:
            raise RuntimeError(f"seed does not apply once: {name}")
        text = text.replace(before, after)
        path.write_text(text + "}\n" if name == "refusal_added" else text)
    return app


def passes(cli, command, app):
    result = subprocess.run([cli, command, app], capture_output=True, text=True)
    if result.returncode not in (0, 1) or (command == "verify" and not result.stdout):
        raise RuntimeError(result.stderr)
    return result.returncode == 0


def verdict(cli, work, name):
    app = stage(work, name)
    return name, app, dict(check=passes(cli, "check", app), verify=passes(cli, "verify", app))


def carts():
    rng = random.Random(1010)
    edges = [[(10, 1000), (1, 1000)], [(1, 5000), (1, 5000)], [(1, 10000)], [(1, 9999), (1, 1)],
             [(10, 1000), (1, 999)]]
    return edges + [[(rng.randint(1, 25), rng.randint(1, 3000)) for _ in range(rng.randint(1, 8))]
                    for _ in range(40)]


def host_accepts_refusal(url, quantity, available):
    row = dict(known=True, available=available, quantity=quantity, unit_cents=100)
    try:
        return check_line(row, request(url, "/batch/reserve_line", [row])[0])
    except Problem as exc:
        return f"HTTP {exc.status}"


def timings(url):
    for size in (2, 8, 32):
        cart = [(i % 25 + 1, 299) for i in range(size)]
        rows = {"aggregate": [], "fold": []}
        for trial in range(22):
            pair = [("aggregate", aggregate), ("fold", fold)]
            for name, run in pair if trial % 2 else pair[::-1]:
                start = perf_counter_ns()
                result = run(url, cart)
                elapsed = perf_counter_ns() - start
                if result != oracle(cart):
                    raise AssertionError((name, size))
                if trial >= 2:
                    rows[name].append(elapsed)
        for name, values in rows.items():
            print(json.dumps({"kind": "timing", "candidate": name, "lines": size,
                              "median_ns": statistics.median(values), "ns": values}))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--isk", type=Path, help="existing CLI; default builds the debug CLI")
    parser.add_argument("--timings", action="store_true")
    args = parser.parse_args()
    cli = args.isk.resolve() if args.isk else build_cli()
    with tempfile.TemporaryDirectory() as directory:
        with ThreadPoolExecutor(4) as pool:
            runs = list(pool.map(lambda name: verdict(cli, Path(directory), name), DEFECTS))
        inputs = carts()
        for name, app, result in runs:
            with server([cli, "serve", app, *BIND]) as url:
                variants = {name: (aggregate, fold)}
                if name == "baseline":
                    variants["host_sums_gross"] = (lambda u, c: aggregate(u, c, "gross"), None)
                    variants["host_drops_state"] = (None, lambda u, c: fold(u, c, False))
                for label, pair in variants.items():
                    wrong = {arm: None if run is None else sum(run(url, c) != oracle(c) for c in inputs)
                             for arm, run in zip(("aggregate", "fold"), pair)}
                    if label == "baseline" and not (result["check"] and result["verify"]
                                                    and not any(wrong.values())):
                        raise AssertionError((result, wrong))
                    print(json.dumps({"kind": "defect", "seed": label, **result, "carts": len(inputs),
                                      "wrong": wrong,
                                      "refusal": host_accepts_refusal(url, 5, 4),
                                      "quantity_13": host_accepts_refusal(url, 13, 20)}), flush=True)
                if name == "baseline" and args.timings:
                    baseline = app
        if args.timings:
            with server([cli, "serve", baseline, *BIND]) as url:
                timings(url)


if __name__ == "__main__":
    main()
