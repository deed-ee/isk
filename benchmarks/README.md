# Agent Development Efficiency benchmarks

The permanent target is less total agent effort per correct, verified,
maintainable software change, subject to safety, determinism, runtime, and
memory constraints. This pilot supports ISK, Rust, and Python without
requiring new ISK syntax.

## Public tasks

- **`gcd-u64` (implement):** Implement `gcd(a, b)` for two unsigned 64-bit
  integers. Return their greatest common divisor as an unsigned 64-bit
  integer; `gcd(0, 0) = 0` and `gcd(48, 18) = 6`. Do not call a predefined
  GCD function, use external packages, read input, or print. Submit the
  function only; the evaluator supplies the entry point.
- **`gcd-coprime` (modify):** In the provided working GCD implementation,
  add `coprime(a, b)` with the same input domain. Return a Boolean that is
  true exactly when `gcd(a, b) = 1`. Reuse `gcd`, preserve its behavior, and
  follow the same library and I/O restrictions. For example,
  `coprime(8, 15)` is true and `coprime(0, 0)` is false.

Add debugging, refactoring, cross-module changes, unfamiliar-project
comprehension, and application extensions as the compiler supports them.
Rotate tasks and hold out validation cases; don't tune the language to pass
this pilot.

The [controller task catalog](controller-tasks.md) defines the first
showcase-based bug fix, extension, and semantic refactor. These experiments
are separate from the existing numerical reference runner.

The [HTTP reference](http/README.md) exercises the controller over real
loopback requests against both ISK and Python. It also checks deployment
of a separately built ISK shipping service.

## Controller verification reference

Run `python3 benchmarks/verification/compare.py` from the repository root.
The runner appends [four explicit roots](verification/roots.isk) to a temporary
copy of the showcase. One seed accepts a blocked reset. The other rejects a
clear reset and renames `transition`, leaving the selector with a stale name.
Both workflows start from the same failing bytes per case. Full-first supplies
the initial failure oracle; after the scripted guard repair both run all four
tests. The rename stays in place in the second case.

Each JSON line records the ordered roots and failures in each phase, missed
failures, total executions and wall times. `first_feedback_ns` includes
selection when used; `total_test_ns` sums the two `isk test` calls, including
native harness builds and process startup. CLI build, file writes and repair
time are excluded. This is a fixed-order correctness experiment, not an
agent trial or a speed ranking. See [ADR 0002](../docs/adr/0002-explicit-test-runner.md).

## Reproduce the reference baseline

```sh
python3 benchmarks/pilot.py --task all --trials 3 > pilot-results.jsonl
```

This runs only the checked-in implementations. Each task uses the same
vectors in all three languages; the modification task also reruns the GCD
checks. The runner requires Python 3 and the project's Rust toolchain.
`--trials 1` is the lightweight CI check. `wall_time_ms` is program build
time for reference records (null for Python); `runtime_ns` includes process
startup, computation, and output after one warm-up. Don't use these tiny
programs to rank language performance or agent productivity.

### Read a reference result record

The first line of the [checked-in reference results](results/2026-11-21-reference.jsonl)
is one trial. Its fields follow the [result schema](result.schema.json).

| Fields | What this record says |
| --- | --- |
| `schema_version`, `candidate`, `trial` | This is a schema version 1 record for trial `1` of a checked-in `reference` implementation. The separate `benchmark.version` field is `"2"`. |
| `task.id`, `task.suite`, `task.language`, `task.toolchain` | The runner evaluated the `gcd-u64` task in the `numerical` suite using `isk`. The toolchain field records the ISK source fingerprint and backend Rust compiler version. |
| `outcome.completed`, `outcome.tests_passed`, `outcome.notes` | Both flags are `true`. The trial finished and the warm-up and timed runs both produced the expected output. The empty notes list records no failure details. |
| `measurements.wall_time_ms` | Building the trial program took `56.199502` milliseconds. This field is `null` in the Python reference rows because the runner skips the build step for Python. |
| `measurements.runtime_ns` | After one warm-up, the timed process took `972182` nanoseconds, including startup, computation, and output. |
| `model` and authoring measurements | The runner used checked-in code, so `model` and the `input_tokens`, `output_tokens`, `tool_calls`, `failed_builds`, and `correction_iterations` measurements are `null`. The version 2 `authoring` object is absent in version 1. |

## Run and report agent trials

Use independent fresh sessions. Supply the matching public task, toolchain
documentation, and starter code (for the modification). Supply equivalent
capabilities and pin model/version, sampling settings, tools, time and
iteration budgets, harness revision, and toolchain for each comparison
group. Randomize trial order. Do not expose reference solutions (except the
modification starter) or validator fixtures in agent workspaces. Evaluate
submitted code in an isolated environment; this runner must not execute it.
Review maintainability under the same rubric in all groups.

Write one JSON Lines record per trial using [the result schema](result.schema.json).
Version 1 records from the reference runner contain no authoring metrics.
Version 2 adds agent authoring metadata and measurements:

- Count all input/output model tokens using the named tokenizer, plus tool
  calls, agent iterations, compilation failures, test failures, and correction
  iterations. Count iterations as model turns and corrections as revisions
  after the first submitted implementation. `context_tokens` is the portion
  of input tokens spent on repository or program context.
- Verification experiments should also record `validation_cycles` and
  `test_cycles` (distinct validation and test invocations, including failures)
  and `test_time_ms` (elapsed time spent executing tests, separate from
  program runtime). These optional version 2 fields preserve older records.
- Record `wall_time_ms` from task start to submission of the finally verified
  change (or trial stop for failures). Record final verification and whether
  the first submitted implementation passed the same requirements. Capture
  per-trial model/tool cost in USD if available, including failed attempts.
- Report success rate across independent runs and variability or uncertainty
  alongside timing and effort. Report cost per verified success as total cost
  across **all** trials divided by the number of verified successes; report
  unavailable if costs are missing or there are no successes. Leave missing
  measurements `null`, never zero or interpolated.

Keep batches of raw results, including failures, in `benchmarks/results/` or
link them from the benchmark history if stored externally. Name the batch by
date and suite, retain exact prompts and settings, and label reference-only
runs separately. Don't replace old batches when the compiler, model, or
tasks change.

For verification experiments, use seeded controller repairs and compare
focused-first verification against full-first verification on the same ISK
revision. Both groups must pass the same full final suite. Report failures
missed by the focused pass, end-to-end time and tokens, test execution time,
validation and correction cycles, success rate, and cost per verified change.
Run equivalent task groups in Rust and Python separately to distinguish
language and tooling effects. No focused-selection advantage has been measured.

## History

- [2026-12-22 cross-line cart rule](results/2026-12-22-cross-line/README.md):
  seeded policy, host and refusal defects, a deterministic reference.
- [2026-12-17 cart policy timings](results/2026-12-17-carts/README.md):
  serial versus batched HTTP decisions, a deterministic reference.

- [2026-12-17 order policy edits](results/2026-12-17-orders/README.md):
  16 constrained model trials plus two separate deterministic rule plans.
  Smaller context did not reduce corrections on these tasks.
- [2026-12-15 shipping maintenance](results/2026-12-15-shipping/README.md):
  96 constrained model trials comparing two ISK views, Rust and Python.
  At the same larger output limit, explicit decision tables reduced observed
  correction turns from 31 to 16 across the two models and all four arms.

![Median total tokens, text versus semantic arm: controller rename 2,012 vs 1,544; controller repair 1,988 vs 2,068; parcel rename 2,902 vs 1,710.](results/agent-pilot-tokens.svg)

All 30 first submissions passed. Compare bars **within a task**: the parcel
pilot offered search and range reads in both arms; the controller pilot did
not. On controller repair, no session used the extra semantic operations.
These are tooling comparisons on one model, not language rankings. See the
linked reports below for distributions, timings, submissions and limitations.
Regenerate the chart from the published JSONL with `python3 benchmarks/results/plot_tokens.py`.

- [2026-11-21 reference baseline](results/2026-11-21-reference.jsonl):
  three repetitions per task and language, 18 records total. These are
  correctness and startup/build timing measurements, not authoring results.

- [2026-11-22 controller agent pilot](results/2026-11-22-controller/README.md):
  20 live sessions comparing text and semantic tools on the same ISK revision,
  with first submissions, failed-start history and reproducible grading.
- [2026-11-22 multi-caller rename](results/2026-11-22-parcel/README.md):
  ten fresh sessions with grep, range reads, ordinary edits and CLI tests
  in both groups. A tooling comparison, not a language comparison.

The [proposed dependency workflow experiment](../docs/research/design-evaluation.md#dependency-workflow-experiment-proposed)
will measure package discovery, integration, and update effort once local
interfaces exist. It does not change the numerical pilot.
