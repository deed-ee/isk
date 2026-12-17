# ADR 0009: Context and verification for an order service

**Provisional hypothesis.** A checked change query plus a single verification
command should reduce discovery and verification calls for cross-module
maintenance without hiding rule failures. The previous shipping pilot found
that reducing prompt size alone did not reliably help. Preserve call and
contract information, and distinguish test evidence from proof.

Baseline: inspect the target and callers, resolve exported routes, read
examples and rules, supply test names, then invoke each suite separately.
Require one read-only query for a checked definition, callers, dependencies,
reachable checks, exposed operations and applicable fixtures. Require one
offline command to run source tests, examples and tables. Compare a seeded
stock boundary failure with a full run. A second unchanged pass may reuse
successful evidence, but failures and changed dependencies must run again.
No changes to the ISK type system or application metadata are necessary.

Use the existing checked call graph and service resolver. Make test discovery
an explicit `verify_` convention. Cache only local deterministic outcomes,
never executables; invalidate conservatively. Full checks remain mandatory
in CI. Exclude runtime database state from this cache.

Use a real SQLite-backed application to exercise the policy. Keep transaction
coordination in the application adapter and policy in checked ISK. Require
atomic reservation, idempotent retries, persistent receipts and no oversell
under concurrent attempts. Keep local-only deployment separate from the
stateless ISK host. No claims of native SQL, general effects or production
authentication. Evaluate developer effort separately from reference tests.

## Evidence and follow-up

The [HTTP suite](../../benchmarks/http/acceptance.py) seeded a strict
comparison at 25 units. Both full and changed checks caught the same
`verify_limit` failure, example mismatch and table violation. Changed mode
ran 3 of 4 roots and 8 of 12 fixture cases; the unchanged discount checks
were reused. Warm verification skipped all 16 checks. This counts executions,
not elapsed savings. Five competing requests for one unit yielded one
reservation. A failed insert rolled back inventory, retry keys survived a
restart and repeating cancellation did not create stock.

In [16 model trials](../../benchmarks/results/2026-12-17-orders/README.md),
the query reduced input tokens for both models but did not reduce retries.
Do not silently replace complete context with this view. The Coder model
often changed visibility when asked to replace a declaration. Test a
narrower transformation: keep the entire signature and derive a balanced
decision tree from an already validated one-input table. Follow only
unchanged-argument public forwarders; reject arithmetic, effects, recursion,
multiple inputs, nonliteral results and more than 64 resulting bands.
Collect every existing threshold and successor as possible change points
and preserve the existing value outside the route domain. Restrict rewrites
to a single body and type-check the complete candidate. Applying additionally
requires a matching project snapshot and a full passing verification run.

Both original tasks passed this deterministic reference, including hidden
out-of-domain probes. This is post-hoc tooling evidence, not independent
agent evidence or grounds to introduce new syntax. A table cannot decide
what a business should require. Other consumers of a shared policy still
need explicit coverage. File replacement is atomic, not a transaction
against concurrent writers. The Python adapter and SQLite are exercised
by separate integration tests.
