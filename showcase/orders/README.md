# Reserve an order against SQLite stock

ISK checks quantity and availability and computes discounts, the remaining
stock and the charge. The standard-library Python adapter (`shop.py`)
provides a loopback HTTP API, idempotency and SQLite transactions, calling
the compiled ISK policy on a private loopback port. Python 3.11+ and the
installed CLI are sufficient with stable Rust on PATH.

From the repository root:

```sh
cargo install --locked --path .
isk verify showcase/orders
python3 showcase/orders/shop.py --db .isk-build/shop.sqlite
```

In another terminal:

```sh
curl -sS http://127.0.0.1:8090/products -H 'Content-Type: application/json' \
  -d '{"sku":"A1","available":30,"unit_cents":299}'
curl -sS http://127.0.0.1:8090/orders -H 'Content-Type: application/json' \
  -d '{"order_id":"O1","sku":"A1","quantity":10}'
curl -sS http://127.0.0.1:8090/products/A1
curl -sS http://127.0.0.1:8090/orders/O1
curl -sS http://127.0.0.1:8090/orders/O1/cancel -H 'Content-Type: application/json' -d '{}'
```

Ten units cost 2,691 cents after a 299-cent discount. Reservations use
1–25 units. Ten or more qualify for 10% off, rounded down in cents on
the line total. Cancellation restores stock exactly once. A repeated order
ID with identical SKU and quantity returns the stored order (including a
cancelled state); a different payload yields 409. Declined attempts do not
consume the ID. Restock with `POST /products/A1/restock` and `{"quantity":3}`.
Restocking is additive, not idempotent. Capacity is one million units per
SKU including reservations. IDs use 1–64 ASCII letters, digits, `_` or `-`.
`GET /orders` lists up to 100 newest orders; `GET /products` lists the first
100 SKUs alphabetically.

## Atomic carts

Create a second product and submit both lines together:

```sh
curl -sS http://127.0.0.1:8090/products -H 'Content-Type: application/json' \
  -d '{"sku":"B2","available":10,"unit_cents":100}'
curl -sS http://127.0.0.1:8090/orders -H 'Content-Type: application/json' \
  -d '{"order_id":"O2","items":[{"sku":"A1","quantity":10},{"sku":"B2","quantity":2}]}'
```

The receipt totals 2,891 cents. Discounts and limits apply per SKU.
Send 1–32 distinct SKUs. The ordered list and request shape are part of
the retry key comparison. Duplicate SKUs return 422. ISK evaluates the
whole list via `/batch/reserve_line`. Business failures return 409 with
`issues` containing zero-based `index`, `sku`, `available` and `error`
(`unknown_product`, `quantity_limit` or `insufficient_stock`). Correct all
reported lines and retry the same ID. Cancel the entire cart with
`POST /orders/O2/cancel` and `{}`.

On startup the adapter migrates the original single-line SQLite schema in
one transaction. Back up the database before upgrading; old adapters cannot
read the new schema. Rebuild the ISK bundle alongside the adapter.

`BEGIN IMMEDIATE` serializes writers before checking a retry key or stock.
The policy runs inside this transaction; a worker outage or failed insert
rolls back the reservation. This deliberately trades throughput for a small
local reference. No user authentication, payment
processing or external fulfillment. `isk serve showcase/orders` alone
exposes only the stateless policy, not the database API.

## Run a prebuilt Linux bundle

```sh
isk build-service showcase/orders .isk-build/orders-bundle
cp showcase/orders/shop.py .isk-build/orders-bundle/
docker build -f deploy/orders.Dockerfile -t isk-orders:local .isk-build/orders-bundle
docker run --name isk-orders-demo --read-only --cap-drop=ALL \
  --security-opt=no-new-privileges -v isk-orders-data:/data \
  -p 127.0.0.1:18091:8090 isk-orders:local
```

This image needs no compiler. Reuse the named volume to retain orders.
The host build must be ABI-compatible with the target container.
Run `python3 benchmarks/http/acceptance.py` to check live requests, concurrent
reservation, retries, rollback, persistence and cancellation.
