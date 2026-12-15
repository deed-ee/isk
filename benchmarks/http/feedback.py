"""Replay deterministic field repairs against a running shipping service."""

import json
import re
import sys
from urllib.parse import urlsplit

from acceptance import expect, request


def replay(url):
    correct = {"grams": 1001, "subtotal_cents": 5000, "express": True}
    payload = {"grams": 0, "express": "true", "extra": 1}
    rounds = []
    while payload != correct:
        detail = request(url, "/quote", payload, 422)
        if "issues" in detail:
            fields = [issue["field"] for issue in detail["issues"]]
        else:
            # The pre-batch host named the first offending field in backticks.
            fields = re.findall(r"`([^`]+)`", detail["error"])
        previous = payload.copy()
        for field in fields:
            if field in correct:
                payload[field] = correct[field]
            else:
                payload.pop(field, None)
        if payload == previous:
            raise AssertionError(detail)
        rounds.append(fields)
    expect(request(url, "/quote", payload), {"shipping_cents": 1095})
    print(json.dumps({"repair_rounds": rounds, "requests_including_success": len(rounds) + 1}))


if __name__ == "__main__":
    replay(urlsplit(sys.argv[1]))
