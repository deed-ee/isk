# Cross-line cart rule · 2026-12-22

Scripted reference, not an agent trial. 45 carts per seed: five boundary
carts and 40 seeded random carts, checked against a Python oracle.

| Seed | `check` | `verify` | Wrong, aggregate | Wrong, fold |
|---|---|---|---:|---:|
| None | pass | pass | 0 | 0 |
| Host sums gross prices | pass | **pass** | 40 | n/a |
| Host drops fold state | pass | **pass** | n/a | 45 |
| Policy threshold off by one | pass | fail | 3 | 3 |
| Policy adds gross prices | pass | fail | 0 | 40 |
| Refusal reason misspelled | pass | fail | 0 | 0 |
| Refusal reason added | pass | **pass** | 6 | 6 |

Bold marks defects that verification accepted. Both refusal seeds make the
order adapter's `check_line` answer 502 for the affected line. The added
reason refuses quantity 13, which no fixture covers; that also changes six
cart totals. The misspelled reason fails an existing example.

| Lines | Aggregate median ms | Fold median ms |
|---:|---:|---:|
| 2 | 3.35 | 5.04 |
| 8 | 3.58 | 16.27 |
| 32 | 3.94 | 62.90 |

20 timed pairs per size after two warm-up pairs, alternating order, release
CLI on Linux, 4 virtual CPUs (Intel Xeon, 2.10 GHz). Includes HTTP, the
Python client and worker startup; excludes SQLite and compilation. An earlier
run on the same machine measured 4.07 vs 62.42 ms at 32 lines. Do not compare
absolute values with the cart run, which used different hardware.
[Raw results](results.jsonl) · [ADR 0011](../../../docs/adr/0011-cross-line-pricing.md)
