"""The decision journal: what the loop decided, why, and on what evidence."""

import json
import time
from pathlib import Path


def mark(ok):
    return "✓" if ok else "✗"


class Journal:
    """Append-only events.jsonl. Everything recorded is also printed as it happens."""

    def __init__(self, path: Path):
        self.path = path

    def record(self, kind: str, message: str, *, task=None, attempt=None, cost=0.0,
               log=None, details=()):
        event = {"time": time.strftime("%Y-%m-%dT%H:%M:%S"), "kind": kind, "message": message,
                 "task": task, "attempt": attempt, "cost": round(cost, 4), "log": log,
                 "details": list(details)}
        with self.path.open("a") as f:
            f.write(json.dumps(event) + "\n")
        print(render(event), flush=True)

    def events(self) -> list[dict]:
        if not self.path.exists():
            return []
        return [json.loads(line) for line in self.path.read_text().splitlines()]


def render(event) -> str:
    where = f"task {event['task']}" if event["task"] else ""
    if event["attempt"]:
        where += f" try {event['attempt']}"
    session = f"  [{event['log']}]" if event["log"] else ""
    head = f"{event['time'][11:]} {event['kind'].upper():<9} {where:<14} "
    lines = [head + event["message"].strip().replace("\n", "\n    ") + session]
    lines += ["    " + d.strip().replace("\n", "\n      ") for d in event["details"]]
    return "\n".join(lines)


def activity(line: str) -> list[str]:
    """Turn one transcript line into readable lines: what the agent said and did."""
    try:
        event = json.loads(line)
    except ValueError:
        return []
    if not isinstance(event, dict) or event.get("type") not in ("assistant", "user"):
        return []
    content = event.get("message", {}).get("content")
    shown = []
    for block in content if isinstance(content, list) else []:
        if block.get("type") == "text" and block["text"].strip():
            shown.append("“" + _short(block["text"], 300) + "”")
        elif block.get("type") == "tool_use" and block["name"] != "StructuredOutput":
            args = block["input"]
            what = next((args[k] for k in ("description", "command", "file_path", "pattern", "path")
                         if args.get(k)), json.dumps(args))
            shown.append(f"{block['name']}: {_short(str(what), 160)}")
        elif block.get("type") == "tool_result" and block.get("is_error"):
            shown.append("failed: " + _short(str(block.get("content")), 200))
    return shown


def _short(text, limit):
    text = " ".join(text.split())
    return text if len(text) <= limit else text[:limit - 1] + "…"
