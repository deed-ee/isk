# Controller HTTP reference

Run `python3 benchmarks/http/acceptance.py` from a checkout with stable
Rust and Python 3.11+. The runner builds the CLI, starts the two loopback
servers on OS-selected ports and sends identical requests. The independent
outcome table covers every state/event/interlock combination. Invalid
requests include duplicate keys, missing and additional fields, mistyped
values, unknown IDs, oversized bodies and access to a private helper.

The two `median_http_ns` values include a new loopback connection per
request, host routing, validation and serialization. ISK also starts a
fresh native child, Python a handler thread. Excludes initial compiler
and service startup. These are reference observations, **not** language
runtime comparisons or model trials.

Separate ISK-only checks run a relocated shipping bundle with empty PATH,
compare OpenAPI against the source, make concurrent requests and exercise
scaffolding, invalid exports and recovery from division by zero.

The order workflow also compares `verify --changed` to a full run after a
seeded limit error. It checks stale snapshots, failed policy edits, a
successful repair and changes to fixtures. Live adapter tests cover order
replay, failed SQLite inserts, five competing claims on the last unit,
restart with a prebuilt policy, stock capacity and repeated cancellation.
These are deterministic integration checks, separate from the
[order model pilot](../orders/README.md).

## Repair feedback

Run `python3 -B benchmarks/http/feedback.py http://127.0.0.1:8080` against
`isk serve showcase/shipping`. To reproduce the first-error baseline,
run the same script against a separate checkout of `8e5213d` with its
matching compiler and shipping source. Use `cargo run --locked -- serve
showcase/shipping` inside that checkout.

The script sends `{"grams":0,"express":"true","extra":1}` to `/quote`.
After each 422 it fixes **only named fields**, using known correct values
and removing unknown keys. It requires the repaired request to return
1095 cents. This deterministic policy is a diagnostic comparison, not a
model run. An agent could also consult the schema and fix several fields
without seeing every error. See [ADR 0006](../../docs/adr/0006-service-feedback.md).

## Pending maintenance trial (#23)

Use the same task in fresh copies of each implementation:

> Add event 5, StartTimeout. In Starting it must return Fault regardless
> of the interlock. All other states stay unchanged on this event. Preserve
> prior transitions and the request/response contract. Reject event 6.

Freeze the host, CLI, acceptance harness and graders before trials. Provide
the ISK project or Python reference, equivalent run/test commands, the same
model version, budgets, search and edit tools. Evaluate every old case and
the new event across ten state/interlock pairs, retaining all failed attempts.
Report first and final correctness, tokens, tool calls, correction cycles and
time to verified change separately from host timings. Compare ISK semantic
tools against ISK text-only in a separate experiment. No agent runs yet.
