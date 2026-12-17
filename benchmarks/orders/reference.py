"""Replay the two order tasks via checked policy edits without any model."""

import json
from pathlib import Path
from compare import TASKS, checked, evaluate, fixture


for target, (filename, _, _) in TASKS.items():
    files = fixture(target)
    definition = checked(files, "context", target)["definition"]
    plan = checked(files, "plan-rules", filename)
    if plan["target"] != target or plan["edit"]["path"] != definition["path"]:
        raise RuntimeError("incorrect edit target")
    edit = plan["edit"]
    text = files[Path(edit["path"]).name].encode()
    answer = (text[definition["start"]:edit["start"]].decode() + edit["replacement"]
              + text[edit["end"]:definition["end"]].decode())
    result, tested = evaluate(files, definition, answer)
    print(json.dumps({"target": target, "result": result, "candidate": answer}))
    if not tested or result != "pass":
        raise SystemExit(1)
