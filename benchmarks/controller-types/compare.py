"""Reproduce the controller domain experiment with Python 3 and stable Rust."""

import itertools
from pathlib import Path
import re
import subprocess
import tempfile


ROOT = Path(__file__).resolve().parents[2]
STATES = "Idle Starting Running Fault Stopped".split()
EVENTS = "Start Ready Stop Trip Reset".split()

# Rows: current state. Columns: event. First blocked, then clear.
TABLE = (
    ("00030", "11431", "22432", "33333", "44434"),
    ("10030", "12431", "22432", "33334", "14434"),
)
IDS = [0, 1, 2, 3, 4, 5, 99]
CASES = list(itertools.product(IDS, IDS, (False, True)))


def oracle(state, event, clear):
    if state >= 5:
        return 3
    return state if event >= 5 else int(TABLE[clear][state][event])


EXPECTED = [oracle(*case) for case in CASES]
# Start, blocked Ready, Ready, Trip, Stop, blocked Reset, clear Reset.
TRACE = [(0, True), (1, False), (1, True), (3, False), (2, True), (4, False), (4, True)]
EXPECTED += [1, 1, 2, 3, 3, 3, 4]


def harness(isk):
    lines = ["fn main() {"]
    for i, (state, event, clear) in enumerate(CASES + TRACE_INPUTS):
        prefix = f"    let result{i} = transition({state}, {event}, {str(clear).lower()});"
        output = f'println!("{{}}", result{i});'
        if isk:
            output = f"let output{i} = print(result{i});" if i < len(EXPECTED)-1 else f"print(result{i})"
        lines.append(f"{prefix}\n    {output}")
    return "\n".join(lines + ["}"])


TRACE_INPUTS = [(0 if i == 0 else f"result{len(CASES)+i-1}", event, clear)
                for i, (event, clear) in enumerate(TRACE)]

# Both arms share the same guards, case bodies and raw u64 boundary.
BODY = """
fn step(state: State, event: Event, clear: bool) -> State {
    match event {
        Start => if clear && (state == Idle || state == Stopped) { Starting } else { state },
        Ready => if clear && state == Starting { Running } else { state },
        Stop => if state == Starting || state == Running { Stopped } else { state },
        Trip => Fault,
        Reset => if clear && state == Fault { Stopped } else { state },
        FALLBACK
    }
}
"""


def domain(name, labels, typed):
    if typed:
        return (f"#[derive(PartialEq, Copy, Clone)] enum {name} {{ {', '.join(labels)} }}\n"
                f"use {name}::*;\n")
    return f"type {name} = u64;\n" + "".join(
        f"const {label}: {name} = {i};\n" for i, label in enumerate(labels))


def decode(name, labels, fallback):
    arms = " ".join(f"{i} => {label}," for i, label in enumerate(labels))
    return f"let {name} = match {name} {{ {arms} _ => return {fallback} }};"


def candidate(typed, seed):
    body = BODY.replace("FALLBACK", "" if typed else "_ => state,")
    if seed == "omission":
        body = re.sub(r"^ +Trip => Fault,\n", "", body, flags=re.M)
    if seed == "wrong":
        body = body.replace("Trip => Fault", "Trip => Stopped")
    args = "event, state" if seed == "swap" else "state, event"
    return (
        "#![allow(non_upper_case_globals)]\n"
        + domain("State", STATES, typed) + domain("Event", EVENTS, typed) + body
        + "\nfn transition(state: u64, event: u64, clear: bool) -> u64 {\n"
        + decode("state", STATES, "3") + "\n"
        + decode("event", EVENTS, "state as u64") + "\n"
        + f"step({args}, clear) as u64\n}}\n" + harness(False)
    )


def lint(source):
    # Fixture-specific rule: named roles at the call and one arm per event.
    cases = re.findall(r"^ +(\w+) =>", source, re.M)
    return "step(state, event, clear)" in source and sorted(c for c in cases if c != "_") == sorted(EVENTS)


def matches(command, cwd):
    output = subprocess.check_output(command, cwd=cwd, text=True)
    return list(map(int, output.splitlines())) == EXPECTED


def compare(work):
    original = (ROOT / "showcase/controller/src/main.isk").read_text()
    (work / "reference.isk").write_text(original.split("fn main()")[0] + harness(True))
    if not matches(["cargo", "run", "--quiet", "--locked", "--manifest-path",
                    ROOT / "Cargo.toml", "--", "run", "reference.isk"], work):
        raise SystemExit("ISK reference disagrees with the independent oracle")
    print(f"ISK reference: {len(CASES)} combinations + {len(TRACE)} trace steps passed")
    print("seed      numeric lint   numeric behavior   typed build   typed behavior")
    for seed, error in [("clean", None), ("swap", "E0308"), ("omission", "E0004"), ("wrong", None)]:
        numeric = candidate(False, seed)
        lint_ok = lint(numeric)
        results = []
        for typed in (False, True):
            (work / "model.rs").write_text(candidate(True, seed) if typed else numeric)
            build = subprocess.run(["rustc", "-O", "model.rs"], cwd=work, text=True, capture_output=True)
            if typed and error:
                if build.returncode == 0 or f"error[{error}]" not in build.stderr:
                    raise SystemExit(f"{seed}: expected {error}, got {build.stderr}")
                results.append(None)
            else:
                if build.returncode:
                    raise SystemExit(build.stderr)
                results.append(matches([work / "model"], work))
        status = {True: "pass", False: "fail", None: "n/a"}
        print(f"{seed:9} {status[lint_ok]:14} {status[results[0]]:18} {error or 'pass':13} {status[results[1]]}")
        if lint_ok != (error is None) or results != [seed == "clean", None if error else seed == "clean"]:
            raise SystemExit(f"Unexpected result: {seed}")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        compare(Path(directory))
