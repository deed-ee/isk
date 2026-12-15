# ADR 0005: Host stateless services from checked functions

**Provisional.** The offline controller has no external request interface.
Compare handwritten HTTP adapters with a generic host: can an agent expose
a second application with zero per-application host code, keeping names,
types and argument order in checked ISK? Reject a design that needs parallel
signature declarations, runs the demonstration `main`, or exposes helpers.

Use an explicit allowlist in `service.toml`, separate from package metadata.
The host provides HTTP, JSON, validation and process lifetime. The compiler
generates a native dispatch harness for checked functions. Keep the existing
`u64`/`bool` subset; evaluate richer data types separately. A one-process
in-memory adapter would be cheaper but a panic, stack overflow or runaway
handler could stop unrelated requests. Start with one child per invocation.

Require parity with a Python reference on all 50 valid controller inputs,
4xx on invalid inputs, contract errors before listening, service survival
after a failing handler, and a runnable bundle without a compiler on PATH.
Build once, cap body size, active workers and execution time. Measure host
round trips separately from language tasks. No agent productivity, throughput,
memory isolation or production availability claim follows from these checks.

**Observed.** The [shared runner](../../benchmarks/http/README.md) passed
50 valid and 18 invalid requests per implementation. Local Linux medians
were 1.32 ms (ISK host) and 0.45 ms (Python reference) initially, then
3.84 and 2.21 ms during concurrent builds. The process and thread models
differ; use these as smoke observations only. Both shipping operations use
the same host without application-specific Rust. A moved bundle served
requests on empty PATH. A failed arithmetic request returned 500 and the
next call succeeded. A release shipping bundle also returned 1095 cents
in the read-only, non-root Ubuntu container. Keep the host provisional;
measure process cost and the maintenance task before adding pooling or
language-level networking.
