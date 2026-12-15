# Stateless HTTP services

Use stable Rust on the build machine. From the repository root, install
the CLI once, or substitute `cargo run --locked --` for `isk` below.

```sh
cargo install --locked --path .
isk new shop --service
isk test shop verify_total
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
`service.toml` file. Only functions listed here become POST routes.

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
function. Use JSON booleans for `bool`, integer literals for `u64`. Results
must be `bool` or `u64`. The bootstrap still requires `fn main()`, but the
host invokes the exported function directly. Handler `print` output is
discarded rather than mixed into the response.

`isk service-spec <project>` checks the application and configuration and
emits OpenAPI 3.1 JSON without invoking rustc or opening a socket. Compare
the spec before and after changes: a parameter rename changes a JSON key,
and an exported function rename requires updating `service.toml`. Source
commands such as `check` and `rename` operate on the entry file only.

## Examples

| Start | Request | Result |
|---|---|---|
| `isk serve showcase/controller` | `POST /transition` with `{"state":1,"event":1,"interlock_clear":true}` | `{"next_state":2}` |
| `isk serve showcase/shipping` | `POST /quote` with `{"grams":1001,"subtotal_cents":5000,"express":true}` | `{"shipping_cents":1095}` |
| Same shipping service | `POST /free_shipping` with `{"subtotal_cents":5000,"express":false}` | `{"eligible":true}` |

The [controller](../showcase/README.md) is a simulation. The client supplies
the current state and retains the returned value. The HTTP boundary rejects
unknown IDs; direct ISK calls retain the original fallback behavior.
The [shipping policy](../showcase/shipping/src/main.isk) has two public
operations and a private helper. Run its tests with:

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
the contract. No source, compiler, package download or external server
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
