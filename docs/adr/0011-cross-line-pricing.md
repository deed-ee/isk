# ADR 0011: Cross-line pricing without collection syntax

- Status: provisional

## Context and alternatives

[ADR 0010](0010-atomic-carts.md) batches independent decisions. A cart
discount depends on all lines together: 5% off when at least two lines
total 10,000 cents after line discounts. ISK has no collections, so compare
two tooling-only candidates that need no language change:

- **Aggregate:** batch the lines, sum them in the host, then make one scalar
  `cart_total` call.
- **Fold:** `add_line` returns a record; the host sends that state back with
  the next line, then calls `cart_total`.

## Hypothesis and acceptance criteria

If a scalar call over host aggregates is correct and policy defects still
fail `isk verify`, collection syntax is not needed for this rule. Require
results identical to an independent oracle. Count seeded defects that
`isk check` and `isk verify` accept although carts are priced wrongly or a
refusal is unusable. Fold must justify its extra requests by catching more.

## Evidence and decision

The [scripted run](../../benchmarks/results/2026-12-22-cross-line/README.md)
priced all 45 carts correctly with both candidates.

- `verify` caught defects inside ISK. It missed the host defect in both
  candidates: a sum over gross prices, or state lost between requests.
- Fold moves the addition into ISK but not the iteration. At 32 lines its
  median was 62.90 ms against 3.94 ms. **Reject fold over HTTP.**
- Text refusals are open. A misspelled reason failed only because a fixture
  covers it. A newly added reason passed `check` and `verify`, then became a
  502 in the order adapter.

Keep aggregate as the reference pattern for one rule over sums and counts.
Speed gives no reason to add collections. The remaining argument for them is
ownership: the sum sits outside checked source.

Next, try the tooling alternative for refusals first: let `service.toml`
declare the allowed text outputs, and have verification reject others and
report values no fixture covers. Consider variants with exhaustive matching
only if that misses defects in a maintenance task.

Limits: seeds and carts were written by the author of the candidates. No
agent took part, so this shows where defects escape, not how often agents
make them. The showcase does not adopt this example discount.
