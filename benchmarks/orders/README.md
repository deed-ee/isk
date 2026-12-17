# Order maintenance: supplied files vs checked context

Use the Linux requirements of the [shipping runner](../shipping/README.md)
and install the current `isk` first. The harness stages isolated copies
of `showcase/orders` with a flat entry manifest and new decision tables.
Two tasks: exclude quantities 8–9 while preserving the original upper limit,
and introduce non-monotonic discount tiers. Original checks still apply.

```sh
python3 -B benchmarks/orders/compare.py    # offline: both seeds must fail
python3 -B benchmarks/orders/reference.py  # offline: apply planned body edits in memory
```

In the model pilot both arms get the same task and syntax instructions.
`full` supplies the two ISK sources, manifest, exports, examples and rules.
`context` supplies the JSON from one `isk context` query. Both use the same
compiler span to replace one declaration. The runner rejects signature
changes, extra functions and print calls. It runs `isk verify` inside
Bubblewrap, with four additional hidden tests for interior and out-of-domain
values. Retries get the first two fixture failures and failing test names
or a diagnostic. At most three responses per trial, fresh histories,
two repetitions per task, seeded shuffled order. Preparation includes the
query in both arms. No database or live order traffic is sent to the model.

Optional **billed** calls with `IONOS_API_TOKEN` set, up to 24 requests per
model, 4,096 completion tokens and a 16,000-byte request cap each:

```sh
python3 -B benchmarks/orders/compare.py --model Qwen/Qwen3.8-27B > orders-27b.jsonl
python3 -B benchmarks/orders/compare.py --model Qwen/Qwen3-Coder-Next > orders-coder.jsonl
python3 -B benchmarks/shipping/report.py orders-27b.jsonl orders-coder.jsonl
```

Keep all outcomes including partial logs. Provider snapshots are not pinned.
The [first results](../results/2026-12-17-orders/README.md) predate the
addition of `plan-rules`, which changes the compiler fingerprint. The
deterministic reference was built after seeing the model failures.
