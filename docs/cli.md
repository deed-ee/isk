# Bootstrap CLI reference

For `new <dir> --service`, `serve`, `service-spec`, `service-test`, `build-service` and
`serve-built`, see [HTTP services](services.md). These commands take
directories. The server defaults to `127.0.0.1:8080`.

`isk new <directory>` creates a starter application at `src/main.isk` and
prints its path. The destination must not already exist and its parent
must exist. Run the generated source with `isk run <path-to-main.isk>`.
See the [project model](projects.md) for the minimal manifest format.

Every `<file.isk>` below can also be an explicit project
directory, using the entry declared in `isk.toml` or defaulting to
`src/main.isk`. The manifest is optional. `check` supports the same
source diagnostic flags as with a file; project-loading errors are plain text.

## Short feedback loops

`isk context [project-dir] <function>` returns a checked definition with
file-local UTF-8 byte range, direct callers and dependencies, transitive
`verify_` roots, affected HTTP operations and the relevant examples and rule
tables. It does not execute the application or infer external callers.
Omit the directory inside a project. Try `isk context showcase/orders
stock::within_limit`.

`isk verify [project-dir] [--changed]` discovers entry functions named
`verify_*` (required signature `() -> bool`), root `cases.json` and
`*.rules.json` files. Fixture names are reserved for regular service test
files and require `service.toml`. Empty suites and invalid declarations
fail. The JSON report groups source tests and fixture failures. Setup errors
are JSON on stderr. A full pass runs every check and refreshes evidence.
Changed mode compares checked dependencies, compiler/toolchain, service
contract and fixture content against local successful evidence, not Git.
Reuse is per source root and per fixture file. It is advisory; run full
verification in CI and integration tests separately. Database state, HTTP
adapters and non-ISK code are outside this command.

`isk plan-rules showcase/orders allowed.rules.json` returns a proposed
function-body replacement and a `snapshot`. Use the **file name**, relative
to the project root. Add `--apply <snapshot>` to recheck the project,
run full offline verification on the candidate and atomically replace the
target file only on success. Run on a trusted local project without
concurrent writers. A stale snapshot or failing test leaves source intact.
This follows public pass-through calls, so inspect `target` for shared
policies. Only complete single-u64-axis decisions returning bool or u64
are supported. Existing code must use literals or parameter/constant
comparisons and conditional expressions. The tool preserves out-of-range
behavior and does not change call signatures. [Design limits](adr/0009-order-workflow.md).

`isk diagnose <file.isk>` prints JSON on stdout (exit 1 for invalid source).
After parsing and declaration checks succeed it reports the first error per
function. `validated_edits` is one optional joint proposal for unambiguous
nearby identifiers. The complete candidate passed type checking, not behavior
tests. Nothing is written. Check `snapshot` against the same source revision
(SHA-256 of entry bytes followed by a newline and each imported file in
import order). Apply all edits in reverse byte order per path; `end` is
exclusive. Recheck and run tests after editing.

`isk interface showcase/shipping pricing` lists only exported signatures.
`isk inspect showcase/shipping pricing::quote --json` includes file-local
declaration and call spans. Plain text offsets refer to the joined snapshot.
Rename supports entry functions only and fingerprints the entire snapshot.

`isk test showcase/shipping verify_checkout verify_free --incremental` checks
the whole program, then skips roots with matching successful local evidence.
`tests` contains fresh executions; `reused` lists skipped names. The key
includes the compiler, rustc version, path, interfaces and reachable bodies.
Missing or unreadable evidence leads to a run. Use only in a trusted working
directory; remove `.isk-build/test-evidence` to reset. Omit the flag for
full verification, including CI. No native binary is reused.

## Build and check

`isk check <file.isk>` validates source without invoking `rustc` or writing
build artifacts. `isk build <file.isk>` writes generated Rust and the native
executable under `.isk-build/` and prints the executable's path. Each canonical
input path gets its own build directory, so building `a/main.isk` and
`b/main.isk` from the same working directory keeps both executables. `isk run
<file.isk>` builds and executes the program.

Build output stays in `.isk-build/` relative to the current working directory.

The bootstrap supports `u64`, `bool`, experimental `text`, functions, local
`let`/`mut` bindings, arithmetic, comparisons, `if` expressions, calls and
`print` for scalar values. Integer overflow and division by zero panic explicitly rather than
inheriting Rust profile-dependent overflow behavior. See the
[bootstrap ADR](adr/0001-mvp-language-subset.md) for language limits.

`text` is immutable UTF-8. Literals are double-quoted and use JSON escaping.
`==` compares exact contents, without normalization or case folding. Text
can flow through arguments, bindings, branches and return values. Arithmetic,
ordering, indexing and implicit conversions are unavailable. `text` remains
a valid identifier outside type positions. See [ADR 0006](adr/0006-service-feedback.md).

## Structured diagnostics

`isk check <file.isk> --diagnostics=tsv` emits one tab-separated record to
stderr on a source error and exits with status 1:
`error <code> <line> <column> <path> <message>`. Line and Unicode scalar
column are one-based. Path and message escape backslashes and control
characters using Rust character escapes; paths that are not Unicode are
rendered lossily. Successful checks are silent in this mode. Usage and
file-read errors remain plain text.

## JSON output

Use `isk check <file.isk> --json` or `isk inspect <file.isk> <function> --json`.
On success, stdout contains one object with `schema_version: 1` and `ok: true`;
inspect adds `function` (signature and declaration range) and `calls` (byte
ranges and enclosing caller IDs/names, in source order). JSON inspection
includes caller details without `--callers`.

On source or symbol lookup errors, exit status is `1`, stdout is empty, and
stderr contains one JSON object with `schema_version`, `ok: false`, and
`error` with `code`, `message`, and `path`. Source errors also include
one-based `line` and Unicode scalar `column`. Usage and file-read errors
remain plain text; existing default and TSV output is unchanged.

## Function inspection

`isk inspect <file.isk> <function>` checks the file and emits a tab-separated
`function <id> <start> <end> <signature>` record, then zero or more
`call <start> <end>` records in source order. Function bodies and unrelated
symbols are omitted. The start and exclusive end are zero-based UTF-8 byte
offsets of the name in the input. The ID is a zero-based declaration index,
not a persistent project-wide identifier. Calls to the builtin `print` do
not count as references to a declared function.

`--callers` appends `<caller-id>` and `<caller-name>` as two tab-separated
fields on each `call` record. These are direct callers, including recursion.
A function appears more than once if it contains multiple calls.

## Rename previews

`isk rename <file.isk> <old-name> <new-name>` changes the function declaration
and its resolved calls, validates the result, and prints it. The preview
does not edit the original. To save the preview, redirect to a **different**
path. The entry point `main`, the builtin `print`, and names already used by
another function are not valid rename targets.

## Plan and apply

From the repository root, work on a temporary copy of the factorial example
so the checked-in source stays unchanged:

```sh
work_dir=$(mktemp -d)
work="$work_dir/factorial.isk"
cp examples/factorial.isk "$work"
cargo run --locked -- run "$work"
cargo run --locked -- inspect "$work" factorial --callers
plan=$(cargo run --locked -- rename "$work" factorial fact --plan)
printf '%s\n' "$plan"
```

The first run prints `3628800`. The inspection lists `factorial` (the
recursive call) and `main` as direct callers. The plan starts with a
`snapshot` record, followed by three tab-separated
`replace <start> <end> <new-name>` records in source order: one for the
declaration and one for each call.

After reviewing the plan, apply it to the same copy and verify the result:

```sh
snapshot=$(printf '%s\n' "$plan" | awk -F '\t' 'NR == 1 && $1 == "snapshot" { print $2 }')
cargo run --locked -- rename "$work" factorial fact --apply "$snapshot"
cargo run --locked -- check "$work" --diagnostics=tsv
cargo run --locked -- run "$work"
```

The check succeeds without printing a diagnostic, and the run still prints
`3628800`. Apply rebuilds and revalidates the requested rename,
rejects a mismatched snapshot, and atomically replaces a regular file. It
rejects symlinks and does not coordinate with concurrent external writers;
use it on a file you are not editing elsewhere. Run the full project test
suite when there is no reliable mapping from changed symbols to tests.

## Suggest affected tests (experimental)

`isk affected-tests <file.isk> <changed-function> [<test-root> ...] [--json]`
accepts one known body-only change and a caller-supplied inventory of test
entry functions in the checked file. The command does not compute a diff or
discover tests. For a rename, removed symbol, cross-file change, incomplete
inventory, or other uncertain impact, run the full suite instead.

On stdout, `scope\tfocused` is followed by `test\t<root>` records (one per
selected root in declaration order). Or the command emits
`scope\tfull\t<reason>` alone. Here `\t` denotes a tab. Reasons include
`no-roots`, `unknown-change`, `unknown-root`, `invalid-root`, and
`no-reachable-root`. Every supplied root must have signature `fn name() -> bool`,
even if unrelated to the change. For `unknown-root` or `invalid-root`, correct
the inventory before running the full suite.

With a trailing `--json`, the command writes one object to stdout with
`schema_version: 1`, `ok: true`, and either `scope: "focused"` with a `tests`
array (in declaration order), or `scope: "full"` with a `reason` string.
Both scopes are successful recommendations. Invalid source exits with status
1 and, in JSON mode, writes the same structured source error as `check --json`
to stderr, with no selection on stdout. Usage and file-read errors remain
plain text.

The command never runs tests. A focused result is a suggestion for early
feedback, not a guarantee of correctness.

## Run explicit tests (experimental)

`isk test <file.isk> <test-root> ...` runs one or more explicitly named
`fn name() -> bool` functions. The source must still contain a valid `main`,
but the runner does not invoke it as the entry point. Names are validated
before building; repeated roots run once, in declaration order. The runner
compiles one temporary harness and starts a fresh process for each root.

Stdout contains one JSON report with `schema_version: 1`, `ok`, and `tests`.
Each test contains `symbol` (snapshot-local `id`, `name`, and half-open UTF-8
`declaration` range), `status` (`passed`, `returned_false`, or `runtime_error`),
`exit_code` (null if unavailable), and captured `stdout` and `stderr`. A
failure does not skip later roots. Exit status is 0 only when all tests pass.
Invalid source uses the same stderr JSON as `check --json`; usage, invalid
roots, and backend errors go to stderr without a test report.

This command does not discover tests or interpret selector fallbacks. Run the
full suite when the affected roots are uncertain. There is no timeout or
sandbox; run only trusted source and stop a nonterminating run yourself.
