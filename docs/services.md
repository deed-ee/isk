# Stateless HTTP services

Use stable Rust on the build machine. From the repository root, install
the CLI once, or substitute `cargo run --locked --` for `isk` below.

```sh
cargo install --locked --path .
isk new shop --service
isk test shop verify_total
isk service-test shop
isk service-spec shop
isk serve shop
```

In another terminal:

```sh
curl -sS http://127.0.0.1:8080/health
curl -sS http://127.0.0.1:8080/openapi.json
curl -sS http://127.0.0.1:8080/total \
  -H 'Content-Type: application/json' \
  -d '{"price_cents":250,"quantity":3}'
# {"total_cents":750}
```

The [starter](../src/starter/main.isk) multiplies the price in cents by
the quantity. Edit `shop/src/main.isk`, rerun the tests and restart the
service. `serve` takes a snapshot at startup. Stop with Ctrl+C or SIGTERM
on Unix. `--bind 127.0.0.1:0` asks the OS for a free port; read the
`listening` URL from the first JSON line on stdout.

## Expose a checked function

In the project root, next to the optional `isk.toml`, create a regular
`service.toml` file. Only declared operations become POST routes.

```toml
[post.total]
result = "total_cents"
bounds = { price_cents = [0, 1000000000], quantity = [1, 1000000] }
```

`[post.total]` selects the ISK function `total` and the path `/total`.
`result` names the single response field. Optional `bounds` are inclusive
integer ranges for `u64` parameters. Unbounded inputs accept the full
unsigned 64-bit range; clients using floating-point JSON numbers should
stay within their exact integer range. The host reserves `health`.

The checked signature supplies all required input names, types and argument
order. A request is a flat JSON object, including `{}` for a zero-argument
function. Use JSON booleans for `bool`, integer literals for `u64` and
strings for `text`. Result fields use the same scalar types.
The bootstrap still requires `fn main()`, but the
host invokes the exported function directly. Handler `print` output is
discarded rather than mixed into the response.

`isk service-spec <project>` checks the application and configuration and
emits OpenAPI 3.1 JSON without invoking rustc or opening a socket. Compare
the spec before and after changes: a parameter rename changes a JSON key,
and an exported function rename requires updating `service.toml`. Source
commands such as `check` and `rename` include imported source in validation.

## One request, several fields

Omit `result` and `fields` for a function returning a record with 1–16
scalar fields. The [shipping configuration](../showcase/shipping/service.toml)
invokes `checkout` once and derives the response schema from `Receipt`:

```toml
[post.checkout]
bounds = { grams = [1, 30000], subtotal_cents = [0, 1000000000] }
choices = { method = ["standard", "express"] }
```

Alternatively, map 1–16 keys to scalar functions using a table such as
`[post.summary.fields]` with `shipping_cents = "quote"` and
`free = "free_shipping"`. The host merges parameters by name and rejects conflicting types. Each
function receives its own arguments in declaration order. The optional
`choices` list restricts a text input to distinct exact values. A field
mapping does not expose a separate route for the underlying function.
All outputs run in one worker under one deadline; any failure discards
the entire result. These are flat host objects, not ISK record types.

```sh
curl -sS http://127.0.0.1:8080/checkout \
  -H 'Content-Type: application/json' \
  -d '{"order_id":"Köln-42","grams":1001,"subtotal_cents":5000,"method":"express"}'
# {"delivery":"Next day","order_id":"Köln-42","shipping_cents":1095,"total_cents":6095}
```

## Bounded batches

Set `batch_max = 32` in an existing `[post.function]` table to enable
`POST /batch/function` alongside `POST /function`. The maximum is 1–64.
Send a nonempty JSON array of input objects and receive one output object
per input in order. `isk context`, `service-spec` and OpenAPI expose the
limit. The entire request shares the 16 KiB body limit and a single worker
deadline. Invalid rows return 422 with zero-based `issues[].index` before
execution; a worker failure fails the request. A business refusal is an
ordinary result. The host provides no database transaction. See the
[order adapter](../showcase/orders/README.md) for all-or-nothing storage.

## Short feedback loop for agents

```sh
isk service-spec showcase/shipping checkout
isk service-test showcase/shipping
```

With an operation name, `service-spec` gives just its inputs, constraints,
output types, function names and argument lists as versioned JSON. Use
`isk inspect showcase/shipping checkout --json` for a specific function.

`service-test <project> [file]` defaults to `<project>/cases.json`. Provide
a nonempty array of cases with an operation name, input and exact expected
response. See the [complete fixture](../showcase/shipping/cases.json).

```json
[
  {
    "operation": "free_shipping",
    "input": {"subtotal_cents": 5000, "express": false},
    "expect": {"eligible": true}
  }
]
```

The command compiles once and runs the full batch without listening on a
port. The JSON report preserves case order and zero-based indexes. Failed
cases include input issues, unknown operations, worker failures or per-field
output differences. Any failure exits 1. Malformed files and setup errors
stop the command before the batch. HTTP framing, body limits and status
codes still require the [HTTP acceptance suite](../benchmarks/http/README.md).

For well-formed objects, HTTP 422 and offline input failures share one
`issues` array. Each issue identifies a `field`, a `code` (`missing`,
`unknown`, `type`, `range` or `choice`) and, for declared fields, the
`expected` schema. Correct all reported fields together before retrying.

## Decision tables

Pass one object instead of an array to test a complete set of pricing rules:

```sh
isk service-test showcase/shipping showcase/shipping/quote.rules.json
```

The [quote table](../showcase/shipping/quote.rules.json) covers all valid
inputs with seven disjoint rules. A smaller example for `free_shipping`:

```json
{
  "operation": "free_shipping",
  "rules": [
    {"when": {"express": true}, "expect": {"eligible": false}},
    {"when": {"express": false, "subtotal_cents": [0,4999]}, "expect": {"eligible": false}},
    {"when": {"express": false, "subtotal_cents": [5000,1000000000]}, "expect": {"eligible": true}}
  ]
}
```

`when` combines constraints with AND. Omit an input to match its entire
domain. Numbers match exactly or by inclusive `[low,high]`; booleans and
text match exactly. Text inputs need explicit `choices` in `service.toml`.
`expect` supplies all output fields with their checked types. Order gives
no priority. A gap or overlap exits 1 before compilation with JSON on
stderr including witness inputs and zero-based matching rule indexes.

For a valid table the command tests both ends of each interval and every
combination with boolean and text choices. The report on stdout includes
`rule`, `input` and any differences. Limits: 256 rules and 256 generated
cases per table. Coverage applies to the **table**; sampling cannot prove
the program correct between boundaries. Keep example and regression tests.

## Examples

| Start | Request | Result |
|---|---|---|
| `isk serve showcase/controller` | `POST /transition` with `{"state":1,"event":1,"interlock_clear":true}` | `{"next_state":2}` |
| `isk serve showcase/shipping` | `POST /quote` with `{"grams":1001,"subtotal_cents":5000,"express":true}` | `{"shipping_cents":1095}` |
| Same shipping service | `POST /free_shipping` with `{"subtotal_cents":5000,"express":false}` | `{"eligible":true}` |

The [controller](../showcase/README.md) is a simulation. The client supplies
the current state and retains the returned value. The HTTP boundary rejects
unknown IDs; direct ISK calls retain the original fallback behavior.
The [shipping policy](../showcase/shipping/src/main.isk) has three public
operations. Run its internal tests with:

```sh
isk test showcase/shipping verify_standard verify_express verify_free
```

## Bundle and deploy

```sh
isk build-service showcase/shipping shipping-bundle
./shipping-bundle/isk serve-built shipping-bundle --bind 127.0.0.1:8090
```

The output directory must be new. Copy the entire directory to a compatible
machine (same OS, CPU architecture and runtime libraries). It contains
the host CLI, a native worker and their generated `contract.json`. Treat
them as one trusted executable artifact; rebuild rather than editing
the contract. The bundle format and worker protocol are internal: keep
the bundled `isk` with its matching worker when upgrading. No source,
compiler, package download or external server
is needed at runtime.

For a **Linux bundle compatible with Ubuntu 24.04**, build from the repository
root using the bundle as the Docker context:

```sh
docker build -f deploy/Dockerfile -t isk-shipping shipping-bundle
docker run --rm --read-only --cap-drop=ALL -p 127.0.0.1:8090:8080 isk-shipping
```

The container listens on its internal network interface and runs as an
unprivileged user. The example publishes only to the loopback interface.

## Runtime contract

`GET /health` checks host liveness, not application correctness.
`GET /openapi.json` describes the exposed POST operations. For rejected
requests the host returns JSON with `error`: malformed or duplicate fields
400, unknown operation 404, wrong method 405, slow body 408, body above
16 KiB 413, wrong media type 415, missing/extra fields or invalid values 422.

The host compiles once and starts a fresh worker per accepted request.
Up to 16 workers run concurrently; excess requests return 503. A failed
worker returns 500 and a two-second execution timeout returns 504. The
five-second body deadline starts after the headers. These limits are not
a sandbox or a memory quota. Use trusted projects. The host supplies no
TLS, authentication, durable storage or tenant isolation. Keep it on
loopback or behind a gateway with appropriate access and resource controls.

See the [design decision](adr/0005-http-services.md) and
[shared acceptance checks](../benchmarks/http/README.md).
