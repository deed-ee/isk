# ADR 0008: Check service decisions before proposing syntax

**Provisional.** Agents may need fewer verification rounds if they can
check an entire decision table and see concrete counterexamples in one
invocation. The shipping pilot found 16 vs 31 correction turns with explicit
rules and caller guidance at equal output limits. That bundled prompt
experiment did not measure executable contracts or prove a language benefit.

Baseline: four hand-written shipping fixtures. A one-gram boundary change
at 5,000 grams should be detected even when those examples pass. Require
one offline check, no extra runtime work for deployed requests, and a
replayable witness for each gap, overlap or output mismatch encountered.
Reject invalid input domains and output shapes before building a worker.
Cap expansion at 256 requests and keep the normal regression suite.

Prototype as a semantic library operation and an optional service-test
input, not a second implementation of application logic or a new language
construct. Restrict predicates to conjunctions of inclusive integer ranges
and exact finite choices. Splitting each axis at every predicate boundary
makes membership constant inside each resulting cell. Testing endpoints
is sufficient to check the table's partition, not the implementation's
behavior inside the cells. Compare with plain fixtures before considering
native syntax. Keep unmeasured agent effects provisional.

## Reference results

`benchmarks/http/acceptance.py` ran all 48 probes for seven quote rules.
Changing `grams <= 5000` to `grams < 5000` left all four hand-written
cases passing. Six probes identified the 5,000-gram mismatch in rules 2
and 5 in one run. A separate malformed table reported both an overlap at
1,000 grams and a gap at 5,000 grams before compilation. This is seeded
regression evidence, not an additional model trial. No language syntax
or production request checks are required for these results.
