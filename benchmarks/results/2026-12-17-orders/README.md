# Order policy edits · 2026-12-17

**Less input did not mean fewer retries.** We compared full ISK project
inputs with one checked context response. Each model saw two different
tasks twice per arm. See the [protocol](../../orders/README.md) and
the [27B](orders-27b.jsonl) and [Coder](orders-coder.jsonl) logs for all
16 trials, including unsuccessful responses, usage and exact edits.

| Model / view | First /4 | Final /4 | Retries | Input | Output | Median ms (range) | EUR/pass |
|---|---:|---:|---:|---:|---:|---|---:|
| Qwen3.8-27B full | 4 | 4 | 0 | 5490 | 3437 | 3449 (2266–4596) | .00287 |
| Qwen3.8-27B context | 4 | 4 | 0 | 2724 | 4744 | 4612 (2538–7559) | .00347 |
| Qwen3-Coder-Next full | 0 | 2 | 6 | 14650 | 720 | 2323 (1995–2763) | .00139 |
| Qwen3-Coder-Next context | 0 | 0 | 8 | 9612 | 771 | 2797 (2135–3616) | n/a |

27B passed both tasks in both views; the smaller input cost more due
to output tokens. Coder passed only the quantity task in the full arm.
Failures included adding `pub` to the discount declaration, missing the
8–9 exclusion and changing an out-of-domain result. The exact signature
check rejects even some formatting changes. The model did not choose its
own tools. These are repeated constrained edits, not independent samples
of projects or a general model ranking.

Estimated cost including failures: €0.0302064 from [IONOS list prices](https://cloud.ionos.de/preise)
and provider usage. Python 3.14.4, rustc 1.100.0, Bubblewrap 0.11.1.
The later [reference](reference.jsonl) used `plan-rules` to rewrite just
the checked body. Both examples passed the same verifier without model
generation. This is a deterministic check on known tasks, **not** a third
model arm. The planner supports only single-axis piecewise constant policies.
