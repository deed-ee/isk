# One policy call per cart · 2026-12-17

The [loopback reference](../../http/batches.py) compares serial HTTP
requests (fresh connection and process per line) with one request and
worker for the same ordered rows. Both run the same `reserve_line` policy.
Two warm-up pairs then 20 timed pairs per size, alternating order. Each
pair must return identical results, including declines for quantities above
25. The inputs have 25 units in stock, quantities 1 through N and price 299.

| Lines | Serial median ms | Batch median ms |
|---:|---:|---:|
| 2 | 2.09 | 0.99 |
| 8 | 11.44 | 1.54 |
| 32 | 33.54 | 1.16 |

[Raw nanoseconds](timings.jsonl) on Linux, Intel i5-14450HX, locally
installed release CLI. Run with the current checkout:

```sh
cargo install --locked --path .
isk build-service showcase/orders .isk-build/cart-bundle
python3 -B benchmarks/http/batches.py .isk-build/cart-bundle
```

This includes HTTP, Python client processing and worker startup. It excludes
SQLite, the shop adapter, agent work and compilation. An earlier exploratory
run measured 47.13 vs 1.69 ms at 32 rows. Host load varies; do not infer
that larger batches are faster or extrapolate to production throughput.
See [ADR 0010](../../../docs/adr/0010-atomic-carts.md).
