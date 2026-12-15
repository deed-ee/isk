"""Paired ISK feedback pilot. No network unless --model is supplied."""

import argparse
from http.client import HTTPSConnection
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import time


ROOT = Path(__file__).resolve().parents[2]
HOST = "openai.inference.de-txl.ionos.com"
BROKEN = """record Refund { cents: u64 }
fn refund(amount: u64) -> Refund { Refund { cents: amuont } }
fn balance(item: Refund) -> u64 { item.cetns }
fn verify() -> bool { balance(refnud(125)) == 125 }
fn main() { print(verify()) }
"""
CORRECTIONS = {"amuont": "amount", "cetns": "cents", "refnud": "refund"}
PROMPT = (
    "Repair spelling errors in this ISK program. All declarations are correct. "
    "Respond with only a JSON object mapping incorrect identifiers to corrected "
    "identifiers. Fix as many as possible at once. No prose or Markdown."
)
ROUNDS = 3


def repair(source, edits):
    if not isinstance(edits, dict) or not all(
        key in CORRECTIONS and isinstance(value, str) and re.fullmatch(r"[a-z_]{1,32}", value)
        for key, value in edits.items()
    ):
        raise ValueError("invalid edit map")
    return re.sub(r"\b[a-z_]+\b", lambda m: edits.get(m[0], m[0]), source)


def completion(model, messages):
    connection = HTTPSConnection(HOST, timeout=60)
    try:
        body = json.dumps({"model": model, "messages": messages, "temperature": 0,
                           "max_tokens": 256}).encode()
        connection.request("POST", "/v1/chat/completions", body, {
            "Authorization": "Bearer " + os.environ["IONOS_API_TOKEN"],
            "Content-Type": "application/json",
        })
        response = connection.getresponse()
        if response.status != 200:
            raise RuntimeError(f"IONOS HTTP {response.status}")
        return json.loads(response.read())
    finally:
        connection.close()


def feedback(cli, arm, cwd):
    args = ["check", "input.isk", "--json"] if arm == "first" else ["diagnose", "input.isk"]
    result = subprocess.run([cli, *args], cwd=cwd, capture_output=True, timeout=10)
    return json.loads(result.stdout or result.stderr)


def trial(cli, arm, model, pair, cwd):
    path = cwd / "input.isk"
    source = BROKEN
    expected = repair(BROKEN, CORRECTIONS)
    messages = [{"role": "system", "content": PROMPT}]
    record = {"arm": arm, "pair": pair, "model": model, "kind": "model" if model else "scripted",
              "rounds": [], "verified": False}
    start = time.perf_counter()
    try:
        for turn in range(ROUNDS + 1):
            path.write_text(source)
            report = feedback(cli, arm, cwd)
            if report["ok"]:
                # Never compile or execute arbitrary model output.
                if source == expected:
                    check = subprocess.run([cli, "test", "input.isk", "verify"], cwd=cwd,
                                           capture_output=True, timeout=30)
                    record["verified"] = check.returncode == 0 and json.loads(check.stdout)["ok"]
                break
            if turn == ROUNDS:
                break
            item = {"feedback": report}
            record["rounds"].append(item)
            if model:
                messages.append({"role": "user", "content": source + "\n" + json.dumps(report)})
                response = completion(model, messages)
                item["usage"] = response.get("usage")
                answer = response["choices"][0]["message"]["content"]
                if not isinstance(answer, str):
                    raise ValueError("missing text completion")
                messages.append({"role": "assistant", "content": answer})
                changes = json.loads(answer)
            else:
                # Reference policy: one known correction per reported error.
                errors = report.get("diagnostics", [report.get("error")])
                changes = {name: replacement for name, replacement in CORRECTIONS.items()
                           if any(f"`{name}`" in e["message"] for e in errors)}
            source = repair(source, changes)
            item["edits"] = changes
    except RuntimeError as error:
        record["failure"] = str(error)
    except (OSError, ValueError, KeyError, TypeError, IndexError, subprocess.TimeoutExpired) as error:
        record["failure"] = type(error).__name__
    record["elapsed_ms"] = round((time.perf_counter() - start) * 1000, 2)
    record["attempts"] = len(record["rounds"])
    return record


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--model", help="explicit IONOS model ID; enables billed API requests")
    parser.add_argument("--pairs", type=int, choices=range(1, 6), default=1)
    args = parser.parse_args()
    if args.model and not os.getenv("IONOS_API_TOKEN"):
        parser.error("set IONOS_API_TOKEN in the environment")
    build = subprocess.check_output(
        ["cargo", "build", "--locked", "--bin", "isk", "--message-format=json"], cwd=ROOT, text=True)
    cli = next(row["executable"] for row in map(json.loads, build.splitlines())
               if row.get("executable") and row["target"]["name"] == "isk")
    passed = True
    for pair in range(args.pairs):
        order = ["first", "batch"] if pair % 2 == 0 else ["batch", "first"]
        for arm in order:
            with tempfile.TemporaryDirectory() as work:
                result = trial(cli, arm, args.model, pair + 1, Path(work))
            print(json.dumps(result), flush=True)
            passed &= result["verified"]
            if not args.model:
                passed &= result["attempts"] == (3 if arm == "first" else 1)
            if result.get("failure", "").startswith("IONOS HTTP"):
                return 1
    return 0 if passed else 1


if __name__ == "__main__":
    raise SystemExit(main())
