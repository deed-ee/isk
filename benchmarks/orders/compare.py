"""Paired order policy edits. Only --model enables IONOS requests."""

import argparse
import hashlib
import http.client
import json
import os
from pathlib import Path
import random
import re
import subprocess
import sys
import time

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "shipping"))
from run import RATES, request, environment
from verify import ISK, isolated

APP = HERE.parents[1] / "showcase/orders"
TASKS = {
    "stock::within_limit": ("allowed.rules.json", "eligible",
                            [(7, True), (9, False), (25, True), (1000000, False)]),
    "discount_rate": ("discount.rules.json", "percent",
                      [(3, 0), (9, 5), (15, 10), (19, 12), (25, 10)]),
}
SYSTEM = """Edit only the named ISK function to match its updated decision table.
Return its entire replacement declaration as plain ISK, including pub if present.
No Markdown or commentary. Preserve name, signature and behavior outside the table domain.
The table overrides stale code. Conditions are inclusive. ISK has immutable let x = expr;
and nested if condition { expr } else { expr }. The final expression returns.
Operators include <, <=, ==, +, -, *, /. No >=, >, &&, || or return.
On retry submit the complete replacement against the original."""
LIMIT = 4096
TURNS = 3


def fixture(target):
    files = {path.name: path.read_text() for path in
             [*sorted((APP / "src").glob("*.isk")), APP / "service.toml", *sorted(APP.glob("*.json"))]}
    files["isk.toml"] = '[package]\nname="shop"\nversion="0.1.0"\nentry="main.isk"\n'
    name, field, bands = TASKS[target]
    table = json.loads(files[name])
    table["rules"] = [{"when": {"quantity": [lo+1, hi]}, "expect": {field: value}}
                      for (lo, _), (hi, value) in zip([(0, None)] + bands, bands)]
    files[name] = json.dumps(table)
    return files


def checked(files, *args):
    code, text = isolated(files, ["/isk", args[0], "/src", *args[1:]])
    report = json.loads(text)
    if report["ok"] != (code == 0):
        raise RuntimeError("evaluator status mismatch")
    return report


def evaluate(files, definition, answer):
    path = Path(definition["path"]).name
    before = files[path].encode()
    start, end = definition["start"], definition["end"]
    original = before[start:end].decode()
    if (answer.partition("{")[0].strip() != original.partition("{")[0].strip()
            or len(re.findall(r"\bfn\b", answer)) != 1
            or re.search(r"\b(print|module|use)\b", answer)):
        return "Submit one complete function with its original signature.", False
    edited = (before[:start] + answer.encode() + before[end:]).decode()
    candidate = {**files, path: edited}
    probes = ([(0, "false"), (4, "true"), (15, "true"), (1000001, "false")]
              if path == "stock.isk" else [(0, "0"), (6, "5"), (17, "12"), (26, "10")])
    target = "stock::within_limit" if path == "stock.isk" else "discount_rate"
    candidate["main.isk"] += "".join(
        f"\nfn verify_probe_{i}() -> bool {{ {target}({n}) == {value} }}\n"
        for i, (n, value) in enumerate(probes))
    report = checked(candidate, "verify")
    if not report["ok"]:
        if "error" in report:
            return json.dumps(report["error"])[:400], True
        failures = [r for f in report["fixtures"].values() for r in f["failures"]]
        tests = [t["symbol"]["name"] for t in report["tests"] if t["status"] != "passed"]
        return json.dumps({"failed_tests": tests, "examples": failures[:2]}), True
    return "pass", True


def trial(model, target, arm, rep, revision):
    files = fixture(target)
    start = time.monotonic()
    # Both arms use the checked span for applying the answer. Only the
    # context arm receives the compiler's selection rather than every file.
    context = checked(files, "context", target)
    data = files if arm == "full" else context
    prompt = f"Target: {target}\n" + json.dumps(data, separators=(",", ":"))
    messages = [{"role": "system", "content": SYSTEM}, {"role": "user", "content": prompt}]
    logs = []
    elapsed = 0
    completed = True
    for _ in range(TURNS):
        item = {}
        logs.append(item)
        try:
            response = request(model, messages, LIMIT)
            item["usage"] = response["usage"]
            answer = (response["choices"][0]["message"]["content"] or "").strip()
            item["answer"] = answer
            then = time.monotonic()
            result, tested = evaluate(files, context["definition"], answer)
            item.update(result=result, tested=tested)
            elapsed += time.monotonic() - then
            if result == "pass":
                break
            messages.extend([{"role": "assistant", "content": answer},
                             {"role": "user", "content": result}])
        except (OSError, RuntimeError, KeyError, ValueError, http.client.HTTPException,
                subprocess.TimeoutExpired) as exc:
            item["result"] = type(exc).__name__
            completed = False
            break
    total = time.monotonic() - start

    def tokens(key):
        return sum(r["usage"][key] for r in logs) if all("usage" in r for r in logs) else None

    return {
        "schema_version": 2,
        "benchmark": {"name": "order-context", "version": "1", "revision": revision},
        "task": {"id": target, "suite": "orders", "language": "isk", "toolchain": "isk + rustc"},
        "candidate": arm, "trial": rep, "environment": environment(),
        "model": {"name": model, "version": "hosted alias", "tokenizer": "IONOS usage",
                  "configuration": {"temperature": 0, "max_tokens": LIMIT}},
        "measurements": {"input_tokens": tokens("prompt_tokens"),
                         "output_tokens": tokens("completion_tokens"), "tool_calls": 0,
                         "failed_builds": None, "correction_iterations": len(logs)-1,
                         "wall_time_ms": round(total*1000), "runtime_ns": None,
                         "peak_memory_bytes": None, "binary_size_bytes": None},
        "authoring": {"prompt": SYSTEM + "\n" + prompt, "tools": [],
                      "budget": {"turns": TURNS}, "iterations": len(logs),
                      "failed_tests": None, "context_tokens": None, "cost_usd": None,
                      "test_cycles": sum(bool(r.get("tested")) for r in logs),
                      "test_time_ms": round(elapsed*1000),
                      "first_attempt_correct": logs[0]["result"] == "pass"},
        "outcome": {"completed": completed, "tests_passed": logs[-1]["result"] == "pass",
                    "notes": [json.dumps(item) for item in logs]},
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--model", choices=RATES)
    model = parser.parse_args().model
    digest = hashlib.sha256()
    for path in (Path(__file__), Path(ISK), HERE.parent/"shipping/run.py", HERE.parent/"shipping/verify.py"):
        digest.update(path.read_bytes())
    for target in TASKS:
        files = fixture(target)
        digest.update(json.dumps(files).encode())
        definition = checked(files, "context", target)["definition"]
        broken = checked(files, "verify")
        if broken["ok"] or broken["fixtures"][TASKS[target][0]]["ok"]:
            raise RuntimeError("missing seeded failure")
        print(target, definition["path"], "seed detected", file=sys.stderr)
    if not model:
        return
    if not os.getenv("IONOS_API_TOKEN"):
        parser.error("missing token")
    jobs = [(target, arm, rep) for target in TASKS for arm in ("full", "context") for rep in (1, 2)]
    random.Random(1712).shuffle(jobs)
    for job in jobs:
        row = trial(model, *job, digest.hexdigest())
        print(json.dumps(row), flush=True)
        if not row["outcome"]["completed"]:
            return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
