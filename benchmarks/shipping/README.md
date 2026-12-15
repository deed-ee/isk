# Shipping maintenance pilot

**Hypothesis:** supplying only relevant blocks reduces tokens for a verified
change without increasing correction turns or losing correctness. Compare
`compact` to `isk` within a model. Separately compare the three full-source
arms. The second model checks whether observations depend on the first one.

Two independent tasks start from `showcase/shipping/src` at `4ff8112` or
matching Python and Rust ports. One changes eligibility, signatures, callers
and an existing check. The other changes express pricing and exposes the
premium in the typed checkout result. Both concern the application API, not
HTTP deployment. Exact tasks and instructions are in `run.py`.

Each model receives two repetitions per task and arm, in the same shuffled
order. Temperature zero, fresh conversations, at most three submissions per
trial. No model-selected tools. An exact-string editor applies each proposed
patch to the original files. Invalid JSON, ambiguous edits, compilation
failures and wrong answers consume turns. The model sees its prior answers
and short failure feedback. The compact view uses checked callers plus
task-specific filtering and blank-line block extraction on this fixed
fixture. It is not a general context selector. ISK arms share a language hint.

The evaluator replaces the demo entry and compares observed outputs with an
external oracle for 36 weight/subtotal/method combinations plus four existing
checks. It tests eligibility, quotes, order identity, labels and totals; the
premium task also checks the new field and public function. Model prompts
exclude the generated harness and expected outputs. Review passing edits
for direct reuse, scope, style and test integrity. Counts refer to test
outcomes; neither the harness nor the review proves general correctness.

## Reproduce

Use Linux with `bwrap`, user namespaces, merged `/usr`, GCC, Python 3,
rustup and `isk` on PATH. The installed ISK compiler must match the checkout.
The evaluator uses disposable namespaces, a read-only toolchain and sources,
an empty environment, no external network, bounded temporary storage and
timeouts. No automatic fallback to running submitted code on the host.

```sh
python3 -B benchmarks/shipping/run.py  # offline baseline check
```

Only with `IONOS_API_TOKEN` set and after checking current
[prices](https://cloud.ionos.de/preise), these commands incur API charges:

```sh
python3 -B benchmarks/shipping/run.py --model Qwen/Qwen3.8-27B > first.jsonl
python3 -B benchmarks/shipping/run.py --model Qwen/Qwen3-Coder-Next > second.jsonl
python3 -B benchmarks/shipping/report.py first.jsonl second.jsonl
```

Maximum 48 requests per batch. The estimate uses the listed token prices,
request byte limit plus framing allowance, and 1,536 completion tokens by
default (version 1). Add `--structured` for version 2 (explicit decision
tables, 4,096 tokens) or `--control` for version 3 (original tasks, 4,096).
See [results](../results/2026-12-15-shipping/README.md) for all six batches.
Keep partial logs on interruptions. Each JSONL row includes the exact initial
prompt, provider usage, submitted edits and results in `outcome.notes`.
Timings include API latency and verification. Build and runtime errors share
a channel, so separate build counts are unavailable. Tokenizer versions,
provider snapshots and separate context token counts are undisclosed.
The benchmark fingerprint includes the installed executable and fixture
bytes. These repeated prompts are not independent samples of real projects.
