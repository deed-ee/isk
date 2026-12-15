# ADR 0004: Distinguish state and event roles?

**Provisional hypothesis.** Distinct internal domains could help agents
detect swapped roles and missing cases before executing tests. Compare with
numeric IDs plus a role and case lint on the same Rust template. Require
both clean arms to agree with the unchanged ISK transition and independent
oracle on 98 input combinations and a seven-step trace. Seed a swapped
internal call, omitted Trip and well-typed Trip to Stopped. Credit only
the expected compiler diagnostic; test every buildable mutant.

For adoption require fewer undetected defects than comparable tooling
or measured repair savings, preserved numeric boundary behavior and at
most 5% regression in median native transition time on matched workloads.
This first reference check measures detection only.

**Result and decision.** Run `python3 benchmarks/controller-types/compare.py`
from the repository root with stable Rust and Python 3. Both clean Rust
implementations and ISK passed all 105 observations, including unknown IDs,
blocked Ready and latched Fault.

| Defect | Numeric lint | Numeric behavior | Typed build | Typed behavior |
|---|---|---|---|---|
| Swapped internal roles | caught | failed | E0308 | not runnable |
| Omitted Trip | caught | failed | E0004 | not runnable |
| Trip to Stopped | missed | failed | passed | failed |

Keep the language unchanged. The fixture-specific lint recognizes literal
role names and case labels, not aliases or data flow. The typed arm uses
exhaustive matching without a wildcard; neither arm protects the raw numeric
boundary against argument reversal. Next compare maintenance under renaming
and indirection. No agent or runtime measurements were collected.
