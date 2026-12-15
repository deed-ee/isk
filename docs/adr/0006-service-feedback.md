# ADR 0006: Text values and one-pass service feedback

**Status: provisional.** Decide on the language and host changes separately.

1. The shipping API exposes one number or flag per request. A caller
   building a checkout summary must discover separate endpoints, associate
   the order ID and interpret prices. A malformed request reports only the
   first invalid field. Agent effort has not been measured.
2. A checkout requires a customer-supplied reference, a textual delivery
   label and multiple calculated fields. A numeric ID table loses arbitrary
   Unicode references or needs an external registry.
3. Candidate language meaning: immutable UTF-8 `text`, literal or supplied
   by a caller, with exact equality. No implicit number conversions or
   normalization. Candidate host meaning: combine independently checked
   functions by shared parameter name into one flat response.
4. Require one invocation to report all independent field errors across a
   batch and one HTTP request per checkout. Baselines: first-error-only
   requests and one HTTP call per result. Measure reference diagnostics
   separately from agent attempts, time and tokens.
5. Reject malformed literals, mixed-type comparisons, inconsistent input
   types and unknown functions before running a handler. Preserve source
   byte spans and machine-readable field paths.
6. Preserve scalar arithmetic and evaluation order. No leaked or
   process-global input strings. One bounded worker per request, including
   composite responses. Text must survive quotes, newlines and NUL without
   entering process arguments or being interpreted as program source.
7. Reproduce shipping totals against the existing endpoints, plus malformed
   requests and exact Unicode round trips. Reserve a separate application
   (returns eligibility) and a fresh model for a later maintenance trial.
8. A host alone can combine existing functions and accumulate errors.
   Try that before adding record syntax. A host can echo strings but cannot
   give ISK functions arbitrary text inputs, comparisons and returned labels
   without an extra encoding convention.
9. Text needs literal decoding, type checks, worker transport and schema
   mapping. Keep `text` contextual so existing identifiers still work.
   Host composition adds one field-to-function mapping, no repeated types.
10. Reject on lost data, hidden partial success, stale semantic edits or
    missed errors. Keep provisional until a controlled trial shows fewer
    iterations without loss of correctness or unacceptable runtime cost.

## Reference results

The [scripted comparison](../../benchmarks/http/README.md#repair-feedback)
used the same `/quote` request and known corrections on both hosts. At
`8e5213d` the errors appeared in four rounds: `grams`, `subtotal_cents`,
`express`, `extra`. The new host named all four in one round; both then
returned 1095. This is five versus two requests including verification.
It measures available feedback, not agent reasoning or token savings.

The shared acceptance suite exercises a relocated bundle, checks all four
checkout fields and round-trips Unicode, quotes, newline and NUL. The mixed
batch retained five independent input errors, two output differences,
an unknown operation and a subsequent pass. Text is borrowed during native
evaluation. IPC uses length-prefixed UTF-8; transport copies inputs for each
field that consumes them (up to 16 outputs). Composition can repeat business
logic, so it is not evidence that native records are unnecessary. Keep both
features experimental pending independent trials and cost measurements.
