# ISK application projects

An ISK project should tell an agent where to make a change and how to verify
it without requiring it to read the entire source tree. The project model
belongs to ISK, not Cargo, an IDE, or an AI platform.

## Working today

The [shipping app](../showcase/shipping/src/main.isk) starts with
`use pricing;`. This loads only its sibling `pricing.isk`, which must start
with `module pricing;`. Call `pub fn` exports as `pricing::quote(...)`.
Helpers stay private. Libraries call local functions by unqualified name
and cannot import other modules or declare `main`. No directory scan or
package installation occurs. Module files must be regular files, not symlinks.

After imports and before functions, declare named, immutable records:

```isk
record Receipt { order_id: text, total: u64 }
fn amount(receipt: Receipt) -> u64 { receipt.total }
fn main() { print(amount(Receipt { order_id: "A", total: 25 })) }
```

Fields must be scalar, each supplied exactly once. Field order is immaterial.
Records with different names are distinct even with identical fields.
The prototype shares entry record declarations across the checked snapshot.

`isk new <directory>` creates a new directory with a runnable `src/main.isk`.
The parent must already exist; the command refuses existing destinations.
It does not create a manifest, lockfile, cache, or agent-specific prompt file.
`check`, `build`, `run`, `inspect`, `rename`, `affected-tests` and `test` accept an explicit project directory
or source file:

```sh
cargo run -- new my-application
cargo run -- check my-application --json
cargo run -- run my-application
```

The [controller](../showcase/controller/src/main.isk) uses the same layout
with an `isk.toml` manifest. The CLI regression suite runs both the controller
and a generated starter.

Without `isk.toml`, the loader resolves only `src/main.isk`. There is no
ancestor or sibling search. Test roots are still named explicitly.
See [ADR 0003](adr/0003-project-root.md).

`isk new <directory> --service` adds a service example and an explicit
`service.toml` export list plus `cases.json` for offline verification.
[Service commands](services.md) reuse the
same single entry; normal source commands do not load host configuration.

## Optional manifest

```text
my-application/
├── isk.toml
├── src/
│   └── main.isk
└── README.md
```

If `isk.toml` exists, it must be a regular file, not a symlink. The CLI
recognizes only:

```toml
[package]
name = "my-application"
version = "0.1.0"
entry = "src/main.isk"
```

`name` identifies the package locally, `version` is a declared semantic
version (not a resolver constraint), and `entry` is an optional relative
`.isk` path without `..`, defaulting to `src/main.isk`. With or without a manifest,
the entry must resolve to a regular file inside the canonical project root.
An invalid manifest is an error even if the default entry exists. Unknown
keys and invalid values are reported as plain-text `ISK-PROJECT-001` errors
on stderr, even when requesting structured source diagnostics.
A README is recommended, and `AGENTS.md` is never a build requirement.

Add application/library kinds once libraries can omit `main`; add explicit
local dependencies and members once module visibility and graph resolution
exist. Separate tests under `tests/`, an
`isk.lock` for resolved dependencies, and a disposable `.isk/cache/` should
arrive only with their consumers. Targets, build configuration, capability
requirements, and verification policies should not become manifest fields
until the toolchain uses them. Follow the [package trust model](packages.md):
declared capabilities are not enforced permissions, and project discovery
must not run project or dependency code.

## Semantic API and CLI evolution

Separate project loading (project root, manifest, and source inputs) from
compiler analysis. Start with an explicitly supplied root, one entry, and a
checked snapshot. Extend it to a graph once module identities, public/private
visibility, library checking without `main`, and cross-module resolution are
available. Derive interfaces, types, call edges, and diagnostics from checked
source instead of duplicating them in a manifest. Keep symbol IDs snapshot
scoped until their stability across edits is defined.

Start project discovery with a compact summary: declared project identity,
available entry points, and validation commands. Add targeted queries for
dependencies, effects, contracts, test relationships, and change impact as the
compiler can substantiate them. Never report unknown information as absent.
Keep the core view independent of CLI, MCP, and the Rust backend.

Keep the explicit file commands alongside project-directory mode. Add `init`
only when there is meaningful metadata to initialize, `add`/`remove` only
with validated dependency edits, and `impact` and `verify` only when their
underlying operations work. Today, `test` takes an explicit source file
and named test roots. Build on it with deterministic discovery and
structured diagnostics; a future `verify --affected` must
fall back to broader coverage when impact is uncertain. CI still runs full
regressions. Caches must not change results.

## Evaluation

Use the [benchmark protocol](../benchmarks/README.md) to compare equivalent
project creation, unfamiliar-project navigation, feature changes, debugging,
interface refactoring, dependency integration and updates, and verification
in ISK, Rust, and Python. Within ISK, compare semantic summaries against
normal file and documentation lookup on the same project revision. Record
total tokens, tool calls, time, corrections, and verified outcomes; report
failures. Do not infer a productivity gain from a working scaffold alone.
