"""Loopback HTTP and SQLite adapter. ISK is the authority for reservation decisions."""

import argparse
from contextlib import closing, contextmanager
from http.client import HTTPConnection, HTTPException
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import re
import signal
import sqlite3
import subprocess
from urllib.parse import urlsplit


ROOT = Path(__file__).resolve().parent
ID = re.compile(r"[A-Za-z0-9_-]{1,64}")
SCHEMA = """
CREATE TABLE IF NOT EXISTS products (
    sku TEXT PRIMARY KEY NOT NULL,
    unit_cents INTEGER NOT NULL CHECK(unit_cents BETWEEN 1 AND 1000000000),
    available INTEGER NOT NULL CHECK(available BETWEEN 0 AND 1000000)
);
CREATE TABLE IF NOT EXISTS orders (
    order_id TEXT PRIMARY KEY NOT NULL,
    sku TEXT NOT NULL REFERENCES products(sku),
    quantity INTEGER NOT NULL CHECK(quantity > 0),
    unit_cents INTEGER NOT NULL,
    discount_cents INTEGER NOT NULL CHECK(discount_cents >= 0),
    total_cents INTEGER NOT NULL CHECK(total_cents >= 0),
    status TEXT NOT NULL CHECK(status IN ('reserved','cancelled'))
);
CREATE INDEX IF NOT EXISTS reserved_stock ON orders(sku, status);
"""


class Problem(Exception):
    def __init__(self, status, message, **details):
        super().__init__(message)
        self.status = status
        self.body = {"error": message, **details}


def unique(pairs):
    result = dict(pairs)
    if len(result) != len(pairs):
        raise Problem(400, "duplicate JSON field")
    return result


def validate(body, **fields):
    issues = {}
    for key, bounds in fields.items():
        value = body.get(key)
        if bounds is ID:
            if not isinstance(value, str) or not ID.fullmatch(value):
                issues[key] = ID.pattern
        elif type(value) is not int or not bounds[0] <= value <= bounds[1]:
            issues[key] = {"integer": bounds}
    for key in body.keys() - fields.keys():
        issues[key] = "unknown"
    if issues:
        raise Problem(422, "invalid input", issues=issues)


def decision(port, product, quantity):
    payload = dict(available=product["available"], unit_cents=product["unit_cents"],
                   quantity=quantity)
    try:
        with closing(HTTPConnection("127.0.0.1", port, timeout=4)) as client:
            client.request("POST", "/reserve", json.dumps(payload),
                           {"Content-Type": "application/json"})
            response = client.getresponse()
            if response.status != 200:
                raise Problem(502, "reservation policy unavailable")
            result = json.load(response)
    except (OSError, HTTPException, ValueError):
        raise Problem(502, "reservation policy unavailable") from None
    if not isinstance(result, dict):
        raise Problem(502, "invalid reservation response")
    if result.get("status") in ("insufficient_stock", "quantity_limit"):
        raise Problem(409, result["status"], available=product["available"])
    # Validate storage invariants even after a policy change.
    if (result.get("status") != "reserved"
            or any(type(result.get(k)) is not int or result[k] < 0
                   for k in ("remaining", "discount_cents", "total_cents"))
            or result["remaining"] != product["available"] - quantity
            or result["total_cents"] + result["discount_cents"] != product["unit_cents"] * quantity):
        raise Problem(502, "inconsistent reservation response")
    return result


def product(db, sku):
    row = db.execute("SELECT * FROM products WHERE sku=?", (sku,)).fetchone()
    if not row:
        raise Problem(404, "unknown product")
    return dict(row)


def order(db, key):
    row = db.execute("SELECT * FROM orders WHERE order_id=?", (key,)).fetchone()
    if not row:
        raise Problem(404, "unknown order")
    return dict(row)


def reserve(db, port, body):
    validate(body, order_id=ID, sku=ID, quantity=(1, 1000000))
    key, sku, quantity = body["order_id"], body["sku"], body["quantity"]
    previous = db.execute("SELECT * FROM orders WHERE order_id=?", (key,)).fetchone()
    if previous:
        if (previous["sku"], previous["quantity"]) != (sku, quantity):
            raise Problem(409, "order_id already used for a different request")
        return 200, dict(previous)
    item = product(db, sku)
    result = decision(port, item, quantity)
    db.execute("UPDATE products SET available=? WHERE sku=?", (result["remaining"], sku))
    db.execute("""INSERT INTO orders
                  (order_id,sku,quantity,unit_cents,discount_cents,total_cents,status)
                  VALUES (?,?,?,?,?,?,'reserved')""",
               (key, sku, quantity, item["unit_cents"], result["discount_cents"],
                result["total_cents"]))
    return 201, order(db, key)


def write(db, port, path, body):
    # Serialize writers before checking a retry key or reading stock.
    db.execute("BEGIN IMMEDIATE")
    match path:
        case ["products"]:
            validate(body, sku=ID, unit_cents=(1, 1000000000), available=(0, 1000000))
            if db.execute("SELECT 1 FROM products WHERE sku=?", (body["sku"],)).fetchone():
                raise Problem(409, "sku already exists")
            db.execute("INSERT INTO products(sku,unit_cents,available) VALUES (:sku,:unit_cents,:available)", body)
            return 201, product(db, body["sku"])
        case ["products", sku, "restock"]:
            validate(body, quantity=(1, 1000000))
            item = product(db, sku)
            reserved = db.execute("""SELECT COALESCE(SUM(quantity),0) FROM orders
                                     WHERE sku=? AND status='reserved'""", (sku,)).fetchone()[0]
            if item["available"] + reserved + body["quantity"] > 1000000:
                raise Problem(409, "stock capacity exceeded")
            db.execute("UPDATE products SET available=available+? WHERE sku=?", (body["quantity"], sku))
            return 200, product(db, sku)
        case ["orders"]:
            return reserve(db, port, body)
        case ["orders", key, "cancel"]:
            validate(body)
            existing = order(db, key)
            if existing["status"] == "reserved":
                db.execute("UPDATE products SET available=available+? WHERE sku=?",
                           (existing["quantity"], existing["sku"]))
                db.execute("UPDATE orders SET status='cancelled' WHERE order_id=?", (key,))
            return 200, order(db, key)
        case _:
            raise Problem(404, "unknown route")


def read(db, path):
    match path:
        case ["products", sku]:
            return product(db, sku)
        case ["orders", key]:
            return order(db, key)
        case ["products"]:
            return [dict(row) for row in db.execute("SELECT * FROM products ORDER BY sku LIMIT 100")]
        case ["orders"]:
            return [dict(row) for row in db.execute("SELECT * FROM orders ORDER BY rowid DESC LIMIT 100")]
        case _:
            raise Problem(404, "unknown route")


class Handler(BaseHTTPRequestHandler):
    timeout = 6

    def payload(self):
        if self.headers.get_content_type() != "application/json":
            raise Problem(415, "expected application/json")
        lengths = self.headers.get_all("Content-Length", [])
        if len(lengths) != 1 or "Transfer-Encoding" in self.headers:
            raise Problem(400, "expected a single Content-Length")
        try:
            size = int(lengths[0])
            if not 0 < size <= 16384:
                raise Problem(413, "expected 1..16384 bytes")
            body = json.loads(self.rfile.read(size), object_pairs_hook=unique)
        except (ValueError, RecursionError):
            raise Problem(400, "invalid JSON") from None
        if not isinstance(body, dict):
            raise Problem(400, "expected a JSON object")
        return body

    def dispatch(self):
        path = self.path.removeprefix("/").split("/")
        if not all(ID.fullmatch(part) for part in path):
            raise Problem(404, "unknown route")
        body = self.payload() if self.command == "POST" else None
        with closing(sqlite3.connect(self.server.database, timeout=5)) as db, db:
            db.execute("PRAGMA foreign_keys=ON")
            db.row_factory = sqlite3.Row
            if body is None:
                return 200, read(db, path)
            return write(db, self.server.policy, path, body)

    def respond(self):
        try:
            status, data = self.dispatch()
        except Problem as exc:
            status, data = exc.status, exc.body
        except sqlite3.Error:
            status, data = 503, {"error": "storage unavailable"}
        encoded = json.dumps(data).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(encoded)))
        self.end_headers()
        self.wfile.write(encoded)

    do_GET = do_POST = respond


@contextmanager
def policy(cli, bundle):
    command = ["serve-built", bundle] if bundle else ["serve", ROOT]
    with subprocess.Popen([cli, *command, "--bind", "127.0.0.1:0"],
                          stdout=subprocess.PIPE, text=True) as process:
        try:
            address = json.loads(process.stdout.readline())["listening"]
            yield urlsplit(address).port
        finally:
            process.terminate()
            try:
                process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                process.kill()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--db", required=True, type=Path)
    parser.add_argument("--port", type=int, default=8090)
    parser.add_argument("--host", default="127.0.0.1", help="adapter listener only; policy stays on loopback")
    parser.add_argument("--isk", default="isk")
    parser.add_argument("--bundle", type=Path)
    args = parser.parse_args()
    args.db.parent.mkdir(exist_ok=True, parents=True)
    with closing(sqlite3.connect(args.db)) as db:
        db.executescript(SCHEMA)
    signal.signal(signal.SIGTERM, signal.default_int_handler)
    with policy(args.isk, args.bundle) as port, ThreadingHTTPServer((args.host, args.port), Handler) as server:
        server.database = args.db
        server.policy = port
        print(json.dumps({"listening": f"http://{args.host}:{server.server_port}"}), flush=True)
        server.serve_forever()


if __name__ == "__main__":
    try:
        main()
    except KeyboardInterrupt:
        pass
