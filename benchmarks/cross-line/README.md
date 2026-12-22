# Cross-line cart rule

Appends an example cart discount to temporary copies of `showcase/orders`,
seeds defects in the policy and in the host code, and records which ones
`isk check` and `isk verify` accept. The showcase itself is not modified.

```sh
python3 -B benchmarks/cross-line/compare.py             # defects only
python3 -B benchmarks/cross-line/compare.py --timings   # adds loopback timings
```

Pass `--isk target/release/isk` to time a release CLI. The run fails if the
unseeded baseline does not match the Python oracle. See
[ADR 0011](../../docs/adr/0011-cross-line-pricing.md) and the
[recorded run](../results/2026-12-22-cross-line/README.md).
