# ADR 0010: Bounded policy batches and atomic carts

**Provisional hypothesis.** Agents can handle independent order lines by
reusing one checked scalar policy, with one request and indexed failures
instead of discovering errors a line at a time. Compare against calling
that policy separately for each line. Require identical ordered results,
lower median loopback time at 32 lines, one worker with the existing
two-second deadline, and no partial writes on failure.

An opt-in `batch_max` derives an array interface from the existing service
contract. Validate each input before launching the worker. Use the existing
framing and evaluate each row in order. The order adapter rejects duplicate
SKUs before evaluating the snapshot: otherwise two rows could spend the
same stock. It holds a SQLite write transaction across evaluation, checks
the results, and stores the header, ordered lines and inventory together.
Preserve single-line receipt shape and retry keys across migration.

The [reference run](../../benchmarks/results/2026-12-17-carts/README.md)
matched all rows and reduced the 32-row median from 33.54 to 1.16 ms.
[Acceptance checks](../../benchmarks/http/acceptance.py) returned both a
stock and a missing-product error together. A failed second insert left
both stocks unchanged. One of five competing carts won the last unit;
losing carts never consumed their other item. Restart, migration and
repeated cancellation preserved receipts and inventory.

This tests the tooling alternative before introducing language syntax.
It supports independent decisions, not arbitrary collections, cross-line
discounts or typed error variants. The Python adapter totals cents and owns
storage. The write lock limits throughput. No agent iteration improvement
has been measured. Try a cross-line policy before choosing collection semantics.
