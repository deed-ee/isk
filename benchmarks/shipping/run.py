"""Bounded IONOS maintenance pilot. No API requests without --model."""

import argparse
import hashlib
import http.client
import json
import os
import random
import subprocess
import sys
import time
from pathlib import Path

from verify import APP, EXT, HERE, ISK, starter, verify

sys.path.insert(0, str(HERE.parent))
from pilot import environment

RATES = {"Qwen/Qwen3.8-27B": (0.40, 2.70), "Qwen/Qwen3-Coder-Next": (0.15, 0.80)}
TASKS = {
    "weight": "Standard free shipping now requires BOTH subtotal >= 5000 and grams <= 5000. "
              "Express never qualifies. Add grams as FIRST parameter of BOTH free_shipping "
              "functions. Update every caller and change verify_free's 30000 to 5000.",
    "premium": "Express premium is now 750 cents above 5000 grams, otherwise 500. "
               "Standard premium is zero. Extract a public pricing module function "
               "premium(grams, express) returning the amount. Use it in pricing.quote "
               "and checkout. Add premium_cents to Receipt; total includes premium only once.",
}
SYSTEM = """Maintain the given two-module application. Reply ONLY with a JSON array of
["main" or "pricing", "exact old substring", "replacement"] edits applied in order.
Each old string must occur exactly once in its file. Use short unique anchors.
No markdown. Preserve unrelated behavior, existing function names and test functions.
No dependencies, I/O, unsafe code or test bypasses. Keep the existing code style.
On retry submit all edits against the ORIGINAL source."""
GUIDE = ("ISK: u64, bool, text; immutable let x = expr; final expression returns. "
         "Use nested if cond { expr } else { expr }, <= and ==. No &&, >=, >, ! or return. "
         "In pricing use pub fn for exports and unqualified local calls. "
         "In main use pricing::name(...). Records require every field.")
MAX_OUTPUT = 1536
CONTRACTS = {
    "weight": """Target signature in main and pricing: free_shipping(grams, subtotal_cents, express).
main.free_shipping delegates to pricing.free_shipping. pricing.quote calls its local free_shipping.
Decision table in priority order: express -> false; grams over 5000 -> false;
otherwise true exactly when subtotal is at least 5000. Keep prices unchanged.""",
    "premium": """Replace the old surcharge entirely. Decision table for premium(grams, express):
standard any weight -> 0; express 1..5000 -> 500; express 5001..30000 -> 750.
pricing.quote = 0 if free, else base_price + premium. checkout.shipping_cents = quote.
checkout.premium_cents = pricing premium. checkout.total_cents = subtotal + quote.
All existing checks remain valid; do not modify them.""",
}
MAX_BYTES = 16000
TURNS = 3


def compact(task, files):
    # Blocks in this fixture are separated by blank lines. Follow checked
    # callers of the changed declaration; retain the affected example test.
    target = "pricing::free_shipping" if task == "weight" else "pricing::quote"
    def inspect(name):
        return json.loads(subprocess.check_output([ISK, "inspect", APP.parent, name, "--json"]))

    names = {target}
    names.update(c["caller_name"] for c in inspect(target)["calls"])
    affected = "verify_free" if task == "weight" else "checkout"
    names.update(c["caller_name"] for c in inspect("quote")["calls"]
                 if c["caller_name"] == affected)
    selected = {}
    for file, text in files.items():
        blocks = text.split("\n\n")
        selected[file] = "\n\n".join(
            block for block in blocks if block.startswith(("use ", "module "))
            or (task == "premium" and block.startswith("record "))
            or any(f"fn {name.split('::')[-1]}(" in block and
                   (file == "pricing") == ("::" in name) for name in names))
    return selected


def submit(files, answer):
    candidate = files.copy()
    edits = json.loads(answer)
    if not isinstance(edits, list) or not edits:
        raise ValueError("expected nonempty JSON array")
    for edit in edits:
        if not isinstance(edit, list) or len(edit) != 3 or not all(isinstance(v, str) for v in edit):
            raise ValueError("each edit must be three strings")
        name, old, new = edit
        if name not in files or not old or candidate[name].count(old) != 1:
            raise ValueError(f"anchor missing or not unique in {name}: {old[:90]}")
        candidate[name] = candidate[name].replace(old, new)
    return candidate


def request(model, messages, limit):
    body = json.dumps(dict(model=model, messages=messages, temperature=0,
                           max_tokens=limit)).encode()
    if len(body) > MAX_BYTES:
        raise RuntimeError("request byte limit")
    conn = http.client.HTTPSConnection("openai.inference.de-txl.ionos.com", timeout=90)
    try:
        conn.request("POST", "/v1/chat/completions", body,
                     {"Authorization": "Bearer " + os.environ["IONOS_API_TOKEN"],
                      "Content-Type": "application/json"})
        response = conn.getresponse()
        if response.status != 200:
            raise RuntimeError(f"HTTP {response.status}")
        return json.load(response)
    finally:
        conn.close()


def trial(model, task, arm, rep, revision, version, limit):
    lang = "isk" if arm == "compact" else arm
    files = starter(lang)
    start = time.monotonic()
    view = compact(task, files) if arm == "compact" else files
    prompt = f"{lang}: {TASKS[task]}\n"
    if version == "2":
        prompt += CONTRACTS[task] + "\n"
    if lang == "isk":
        prompt += GUIDE + "\n"
    if arm == "compact":
        prompt += "Selected blocks only. Unshown helpers remain unchanged.\n"
    prompt += "\n".join(f"--- {name}\n{text}" for name, text in view.items())
    messages = [{"role": "system", "content": SYSTEM}, {"role": "user", "content": prompt}]
    logs = []
    elapsed = 0
    fatal = False
    for _ in range(TURNS):
        log = {}
        logs.append(log)
        try:
            response = request(model, messages, limit)
            log["usage"] = response["usage"]
            answer = response["choices"][0]["message"]["content"] or ""
            log["answer"] = answer
        except (RuntimeError, OSError, KeyError, ValueError, http.client.HTTPException) as exc:
            log["result"] = str(exc) if isinstance(exc, RuntimeError) else type(exc).__name__
            fatal = True
            break
        try:
            candidate = submit(files, answer)
        except ValueError as exc:
            result = str(exc)
        else:
            then = time.monotonic()
            result = verify(lang, task, candidate)
            log["tested"] = True
            elapsed += time.monotonic() - then
        log["result"] = result
        if result == "pass":
            break
        messages.extend([{"role": "assistant", "content": answer},
                         {"role": "user", "content": result + ". Retry against original."}])
    total = time.monotonic() - start
    passed = logs[-1]["result"] == "pass"
    def tokens(key):
        return None if fatal else sum(r["usage"][key] for r in logs)
    tool = {"isk": "isk 4ff8112 + rustc", "rust": "rustc", "python": "python3"}[lang]
    return {
        "schema_version": 2,
        "benchmark": {"name": "shipping-maintenance", "version": version,
                      "revision": revision},
        "task": {"id": task, "suite": "shipping", "language": lang, "toolchain": tool},
        "candidate": arm, "trial": rep, "environment": environment(),
        "model": {"name": model, "version": "IONOS hosted alias, snapshot undisclosed",
                  "configuration": {"temperature": 0, "max_tokens": limit},
                  "tokenizer": "IONOS usage"},
        "measurements": {"input_tokens": tokens("prompt_tokens"),
                         "output_tokens": tokens("completion_tokens"),
                         "tool_calls": 0, "failed_builds": None,
                         "correction_iterations": len(logs)-1, "wall_time_ms": round(total*1000),
                         "runtime_ns": None, "peak_memory_bytes": None, "binary_size_bytes": None},
        "authoring": {"prompt": SYSTEM + "\n" + prompt, "tools": [],
                      "budget": {"turns": TURNS, "request_bytes": MAX_BYTES},
                      "iterations": len(logs), "context_tokens": None, "cost_usd": None,
                      "failed_tests": sum(r["result"].startswith("output mismatch") for r in logs),
                      "test_cycles": sum(bool(r.get("tested")) for r in logs),
                      "test_time_ms": round(elapsed*1000),
                      "first_attempt_correct": logs[0]["result"] == "pass"},
        "outcome": {"completed": not fatal, "tests_passed": passed,
                    "notes": [json.dumps(r, ensure_ascii=False) for r in logs]},
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--model", choices=RATES)
    group = parser.add_mutually_exclusive_group()
    group.add_argument("--structured", action="store_true", help="decision tables and 4096 output tokens")
    group.add_argument("--control", action="store_true", help="original task and 4096 output tokens")
    args = parser.parse_args()
    paths = [Path(__file__), HERE / "verify.py", HERE.parent / "pilot.py", Path(ISK)]
    digest = hashlib.sha256()
    for path in paths:
        digest.update(path.read_bytes())
    for lang in EXT:
        files = starter(lang)
        digest.update(json.dumps(files).encode())
        if verify(lang, "baseline", files) != "pass":
            raise RuntimeError("broken baseline: " + lang)
    if not args.model:
        return
    if not os.getenv("IONOS_API_TOKEN"):
        parser.error("missing IONOS_API_TOKEN")
    jobs = [(task, arm, rep) for task in TASKS for arm in [*EXT, "compact"] for rep in (1, 2)]
    random.Random(1412).shuffle(jobs)
    price_in, price_out = RATES[args.model]
    # Reserve extra input tokens for chat framing. No retries on transport failures.
    version = "2" if args.structured else "3" if args.control else "1"
    limit = MAX_OUTPUT if version == "1" else 4096
    ceiling = len(jobs)*TURNS*((MAX_BYTES+1024)*price_in + limit*price_out)/1e6
    if ceiling > 0.90:
        parser.error("per-batch price limit")
    for job in jobs:
        row = trial(args.model, *job, digest.hexdigest(), version, limit)
        print(json.dumps(row, ensure_ascii=False), flush=True)
        if not row["outcome"]["completed"]:
            return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
