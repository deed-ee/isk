# ADR 0002: Explicit single-file test execution

**Status:** Provisional

**Hypothesis:** Named test roots and per-symbol results let agents verify a
change without writing a driver or inferring which function failed from
process output. The baseline is building and running a program with a
handwritten `main` that calls the desired checks.

**Decision:** Accept explicit zero-argument boolean roots from one checked
source snapshot. Build one temporary harness with the Rust backend. Run each
unique root in declaration order in its own process, reporting false returns
separately from abnormal exits. Keep normal builds and full CI unchanged.
Do not add test syntax, discovery, automatic selection, or cached binaries.

**Evidence and limits:** The CLI regression covers ordered, deduplicated
results for true, false, and panicking roots plus rejection of unknown or
invalid roots. The prototype has no execution timeout or sandbox. It makes no
claim about agent effort or runtime improvement. Before extending it, compare
driver-based and explicit-root runs on the same revision and report equivalent
outcomes, verification time, agent tokens, and correction cycles. For focused
verification, also measure tests missed relative to the full suite.

**Selector consistency and experiment.** Previously `affected-tests` could
recommend `main` even though `test` rejected it. Share the signature predicate
and require a full fallback on any invalid inventory entry. This adds a
constant-time check per supplied name; no extra parsing or compilation.

Hypothesis: on a known body change, agents can see the same failures sooner
by running fewer roots first. Compare against full-first on identical
controller sources. Require zero missed failures, full fallback on a removed
name and identical final outcomes. Measure time to first report and total
test time including harness builds. A smaller test count alone does not
justify a default change. Keep final full verification mandatory.

**Reference result.** One local Linux run of the
[seeded comparison](../../benchmarks/README.md#controller-verification-reference)
on the `7cd8ae3` controller, times in ms (focused-first / full-first):

| Seed | First feedback | Total test time | Roots executed | Missed failures |
|---|---:|---:|---:|---:|
| Body only | 105 / 115 | 200 / 218 | 6 / 8 | 0 |
| Removed name | 108 / 115 | 204 / 208 | 8 / 8 | 0 |

Both workflows found the seeded failure and passed the full repaired suite.
The body case selected two transitive callers; the stale name correctly
required all four tests. Even the identical full runs varied in time.
Keep selection advisory: one run, fixed order, two defects and scripted
repairs cannot establish agent savings or reliable speedups.
