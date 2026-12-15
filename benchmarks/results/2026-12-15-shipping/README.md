# Shipping maintenance · 2026-12-15

**Keep the decision table, test context selection separately.** Across both
models at 4,096 output tokens, the original task produced 16/32 first-pass
and 18/32 final passes. Explicit contracts produced 23/32 and 25/32.
Correction turns fell from 31 to 16, including unsuccessful retries.
These are exploratory observations on repeated prompts, not evidence that
ISK outperforms another language or that the change generalizes.

## What ran

[Protocol and reproduction](../../shipping/README.md). Two tasks × two
repeats × four views × two hosted models × three settings = 96 trials,
195 model responses. Each trial starts fresh. Every attempted edit and
failure is retained in the six JSONL files here, validated against schema
v2. The model chose edits; the harness applied them and supplied feedback.
This tests constrained model editing, not autonomous tool use.

| Log prefix | Model | First /16 | Final /16 | Extra turns | EUR | EUR/pass |
|---|---|---:|---:|---:|---:|---:|
| shipping | Qwen3.8-27B | 4 | 5 | 24 | .17252 | .03450 |
| shipping | Qwen3-Coder-Next | 2 | 4 | 28 | .02922 | .00731 |
| structured | Qwen3.8-27B | 16 | 16 | 0 | .10005 | .00625 |
| structured | Qwen3-Coder-Next | 7 | 9 | 16 | .02012 | .00224 |
| control | Qwen3.8-27B | 14 | 15 | 3 | .13219 | .00881 |
| control | Qwen3-Coder-Next | 2 | 3 | 28 | .02887 | .00962 |

`shipping` ran first (1,536 tokens). All 35 unsuccessful 27B answers hit
the completion cap; none of Coder's did. `structured` added explicit
decision tables, call relationships and a 4,096-token cap. `control`
then used the same higher cap without those extra instructions. The
follow-ups were designed after seeing failures. No randomized ordering
between settings; repetitions at temperature zero may be identical.
The extra instructions and decision table are a bundle, not isolated effects.

## Final passes by view (out of four each)

| Model / setting | ISK full | ISK compact | Rust full | Python full |
|---|---:|---:|---:|---:|
| 27B original | 0 | 1 | 2 | 2 |
| 27B structured | 4 | 4 | 4 | 4 |
| 27B control | 3 | 4 | 4 | 4 |
| Coder original | 0 | 2 | 0 | 2 |
| Coder structured | 4 | 2 | 1 | 2 |
| Coder control | 0 | 1 | 0 | 2 |

Within ISK, 27B structured used 2,376 input and 11,867 output tokens
with selected blocks vs 3,814 and 9,418 with full source. Both passed
without retries, but the smaller prompt cost more. Coder structured needed
two corrections on full ISK and four on compact ISK. No consistent win
for compact context. Prefer full context for this small fixture until
selection can preserve relevant examples and caller relationships.

The original and control Coder runs never passed the premium task. Some
edits added the new surcharge on top of the old one. Other failures included
unsupported operators and missed callers. Review also found passing edits
that duplicate eligibility logic (original compact ISK) or expand existing
tests despite instructions (structured Python). Counts measure behavior,
not strict adherence or maintainability. The harness returns only a short
error, sometimes just a traceback header. Source idioms, ISK syntax hints
and feedback quality differ; the language arms are descriptive baselines.

ISK source `4ff8112`, rustc 1.100.0, Python 3.14.4, bubblewrap 0.11.1.
Estimated total **€0.482955** from provider usage, including retries, at
[IONOS list prices](https://cloud.ionos.de/preise) per million input/output
tokens (€0.40/2.70 and €0.15/0.80 respectively). No billing adjustments
included. For per-arm ranges, medians, tokens and cost per pass run:

```sh
python3 -B benchmarks/shipping/report.py benchmarks/results/2026-12-15-shipping/*.jsonl
```
