"""Summarize complete batches, counting the cost of unsuccessful attempts."""

import collections
import json
import statistics
import sys
from pathlib import Path

from run import RATES


def report(path):
    rows = [json.loads(line) for line in Path(path).read_text().splitlines()]
    model, = {r["model"]["name"] for r in rows}
    print(model)
    buckets = collections.defaultdict(list)
    for row in rows:
        buckets[row["candidate"]].append(row)
    print("arm first final corrections input output median_ms min_ms max_ms EUR EUR/success")
    for arm, trials in sorted(buckets.items()):
        measurements = [r["measurements"] for r in trials]
        initial = sum(r["authoring"]["first_attempt_correct"] for r in trials)
        passed = sum(r["outcome"]["tests_passed"] for r in trials)
        times = [m["wall_time_ms"] for m in measurements]
        corrections = sum(m["correction_iterations"] for m in measurements)
        if any(m["input_tokens"] is None or m["output_tokens"] is None for m in measurements):
            print(arm, "incomplete usage; cost unknown")
            continue
        inp = sum(m["input_tokens"] for m in measurements)
        out = sum(m["output_tokens"] for m in measurements)
        a, b = RATES[model]
        cost = (a * inp + b * out) / 1e6
        print(arm, f"{initial}/{len(trials)}", f"{passed}/{len(trials)}", corrections,
              inp, out, statistics.median(times), min(times), max(times),
              f"{cost:.7f}", f"{cost/passed:.7f}" if passed else "n/a")


if __name__ == "__main__":
    for filename in sys.argv[1:]:
        report(filename)
