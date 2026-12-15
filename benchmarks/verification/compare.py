"""Reference comparison of explicit controller test workflows, not agent trials."""

import json
from pathlib import Path
import subprocess
import tempfile
from time import perf_counter_ns


HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
# Deliberately different from declaration order.
ROOTS = ["blocked_ready", "clear_reset", "normal_start", "blocked_reset"]


def build_cli():
    output = subprocess.check_output(
        ["cargo", "build", "--locked", "--bin", "isk", "--message-format=json"],
        cwd=ROOT, text=True,
    )
    return next(row["executable"] for row in map(json.loads, output.splitlines())
                if row.get("executable") and row["target"]["name"] == "isk")


def run_tests(cli, path, roots):
    start = perf_counter_ns()
    result = subprocess.run([cli, "test", path, *roots], capture_output=True, text=True)
    elapsed = perf_counter_ns() - start
    if not result.stdout:
        raise RuntimeError(result.stderr)
    report = json.loads(result.stdout)
    tests = report["tests"]
    names = [test["symbol"]["name"] for test in tests]
    failures = {test["symbol"]["name"]: test["status"]
                for test in tests if test["status"] != "passed"}
    if (sorted(names) != sorted(roots) or result.returncode != int(bool(failures))
            or report["ok"] != (not failures)):
        raise RuntimeError(f"Inconsistent test report: {report}")
    return {"roots": names, "failures": failures, "test_ns": elapsed}


def workflow(cli, path, seed, repaired, focused):
    path.write_text(seed)
    selection = {"scope": "full", "reason": "baseline"}
    start = perf_counter_ns()
    if focused:
        selection = json.loads(subprocess.check_output(
            [cli, "affected-tests", path, "transition", *ROOTS, "--json"]
        ))
    selected = selection["tests"] if selection["scope"] == "focused" else ROOTS
    first = run_tests(cli, path, selected)
    feedback = perf_counter_ns() - start
    # Apply the same predetermined repair regardless of the initial test result.
    path.write_text(repaired)
    final = run_tests(cli, path, ROOTS)
    return {
        "selection": selection, "first": first, "final": final,
        "first_feedback_ns": feedback,
        "tests_run": len(first["roots"]) + len(final["roots"]),
        "total_test_ns": first["test_ns"] + final["test_ns"],
    }


def compare(cli, path, name, clean, expected_failure):
    guard = "if interlock_clear { 4 } else { 3 }"
    if clean.count(guard) != 1:
        raise RuntimeError("Reset guard changed; review the controller seeds")
    seed = clean.replace(guard, "4" if name == "body" else "3")
    focused = workflow(cli, path, seed, clean, True)
    full = workflow(cli, path, seed, clean, False)
    missed = sorted(full["first"]["failures"].keys() - focused["first"]["failures"].keys())
    print(json.dumps({"case": name, "focused_first": focused, "full_first": full,
                      "missed_failures": missed, "missed_count": len(missed)}), flush=True)

    choice = focused["selection"]
    if name == "body":
        if choice["scope"] != "focused" or choice["tests"] != ["blocked_reset", "clear_reset"]:
            raise RuntimeError("Expected both transitive reset checks in declaration order")
    elif choice["scope"] != "full" or choice["reason"] != "unknown-change":
        raise RuntimeError("Removed symbol did not trigger full verification")
    for arm in (focused, full):
        if (arm["first"]["failures"] != {expected_failure: "returned_false"}
                or arm["final"]["failures"] or arm["final"]["roots"] != full["first"]["roots"]):
            raise RuntimeError(f"Unexpected verification outcome for {name}")


if __name__ == "__main__":
    cli = build_cli()
    source = (ROOT / "showcase/controller/src/main.isk").read_text()
    source += "\n" + (HERE / "roots.isk").read_text()
    with tempfile.TemporaryDirectory() as work:
        path = Path(work) / "controller.isk"
        compare(cli, path, "body", source, "blocked_reset")
        # A stale change name after a rename must never lead to a narrow run.
        compare(cli, path, "removed", source.replace("transition(", "next_state("), "clear_reset")
