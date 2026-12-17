"""Time a built order policy on loopback; exclude SQLite and agent work."""

import json
import statistics
import sys
from time import perf_counter_ns

from acceptance import BIND, request, server


def compare(url, rows):
    samples = {"scalar": [], "batch": []}
    for trial in range(22):
        outputs = {}
        for mode in reversed(samples) if trial % 2 else samples:
            start = perf_counter_ns()
            outputs[mode] = (request(url, "/batch/reserve_line", rows) if mode == "batch"
                             else [request(url, "/reserve_line", row) for row in rows])
            if trial >= 2:
                samples[mode].append(perf_counter_ns() - start)
        if outputs["scalar"] != outputs["batch"]:
            raise AssertionError(outputs)
    return {mode: {"median_ns": statistics.median(times), "samples_ns": times}
            for mode, times in samples.items()}


if __name__ == "__main__":
    with server(["isk", "serve-built", sys.argv[1], *BIND]) as url:
        rows = [dict(known=True, quantity=i+1, unit_cents=299, available=25) for i in range(32)]
        for size in (2, 8, 32):
            print(json.dumps({"lines": size, **compare(url, rows[:size])}))
