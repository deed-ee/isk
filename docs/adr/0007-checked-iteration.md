# ADR 0007: Shorten the edit/check loop

**Provisional.** Evaluate diagnostics, verification and data modeling
independently. The existing CLI stops on the first error, runs all supplied
roots, and assembles checkout results from four separate functions.

1. Agents cannot see independent failures in one response. Binding output
   fields in TOML also repeats argument plumbing and price computation.
2. Use a broken pricing application and a checkout that must preserve its
   JSON keys while moving business rules into a reusable local module.
3. Candidates: closed named records with required scalar fields and typed
   projection; explicitly qualified local functions with private helpers.
   Keep the package registry and nested imports out of the first prototype.
4. Require one diagnostic pass across independent bodies, no invalid edit
   plans, one compact public interface query, one checked construction for
   the complete receipt and no rerun of an unrelated passing root.
5. Reject missing, duplicate, extra and mistyped fields, inaccessible
   functions and invalid module paths. Preserve first-error commands.
6. Represent records by value with borrowed immutable text. No backend
   execution for inspection or diagnosis. Revalidate complete edit candidates.
   Reuse only successful local test evidence with matching dependencies;
   never reuse executable artifacts. CI runs full tests.
7. Baselines: first-only diagnostics, explicit full tests, flat functions
   and ADR 0006's host composition. Use the same checkout cases and a
   held-out repair task. Record failed trials as well as successes.
8. A tool can collect diagnostics and select tests without language changes.
   Host composition can join fields, but cannot check a named value passed
   between ISK functions. A naming convention cannot enforce privacy.
9. New costs include schema declarations, linking, stale-cache handling
   and false-positive typo suggestions. Keep edits advisory and incremental
   testing explicit. No claim of separate native compilation.
10. Reject on incorrect cache reuse, source corruption, privacy leaks or
    behavior changes. Keep provisional until controlled trials show fewer
    repair turns without lower verified correctness or disproportionate cost.

## Reference results

`python3 benchmarks/repair/compare.py` verified the same refund program in
three scripted corrections with first-error feedback and one with batch
feedback. This policy fixes only reported names. No model trial yet.
`tests/iteration.rs` checks joint validation, ambiguous and ill-typed edits,
nominal records and privacy. Two cold roots ran, both were reused unchanged,
then changing a private helper reran only its dependent root and exposed
the same failure as full execution. A repeat reran the failure.
This measures executions, not a wall-clock speedup.

Shipping now calls one record producer instead of four scalar handlers.
All four existing fixtures and HTTP acceptance passed. The pricing interface
returns two signatures and excludes the private base price. Linking uses
one joined snapshot; records are entry-defined, imports one level deep,
and structural or parse errors may still stop diagnosis early. No evidence
yet that these choices beat equally equipped tooling for autonomous agents.
