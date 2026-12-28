"""Runs subprocesses: headless Claude Code sessions and shell checks."""

import json
import os
import signal
import subprocess
import threading
import time
from dataclasses import dataclass, field
from pathlib import Path

from .journal import activity

RETRY_DELAYS = [30, 120, 600, 1800, 3600]  # rides out rate limits and outages
READ_ONLY_TOOLS = "Read,Grep,Glob"


class Stop(Exception):
    """Ends the loop. The run stays on disk and can be resumed."""

    def __init__(self, status: str, reason: str):
        super().__init__(reason)
        self.status = status


@dataclass
class Result:
    text: str = ""
    data: dict | None = None
    cost: float = 0.0
    denials: list[str] = field(default_factory=list)
    timed_out: bool = False


def run_process(argv, *, cwd, timeout, stdout, stdin_text="", env=None) -> int | None:
    """Return the exit code, or None on timeout. Never leaves children behind."""
    proc = subprocess.Popen(
        argv, cwd=cwd, env=env, stdin=subprocess.PIPE, stdout=stdout,
        stderr=subprocess.STDOUT, text=True, start_new_session=True,
    )
    try:
        proc.communicate(stdin_text, timeout=timeout)
        return proc.returncode
    except subprocess.TimeoutExpired:
        return None
    finally:
        # Also catches dev servers and the like that outlive their parent.
        try:
            os.killpg(proc.pid, signal.SIGKILL)
        except (ProcessLookupError, PermissionError):
            pass
        proc.wait()


class LiveView:
    """Prints what a session is doing by following its transcript."""

    def __init__(self, log: Path):
        self.log = log
        self.finished = threading.Event()
        self.thread = threading.Thread(target=self.follow, daemon=True)

    def __enter__(self):
        self.thread.start()

    def __exit__(self, *_):
        self.finished.set()
        self.thread.join()

    def follow(self):
        partial = ""
        with self.log.open(errors="replace") as f:
            while True:
                last_pass = self.finished.wait(0.3)
                *lines, partial = (partial + f.read()).split("\n")
                for line in lines:
                    for shown in activity(line):
                        print(f"           · {shown}", flush=True)
                if last_pass:
                    return


def _final_event(log: Path) -> dict | None:
    for line in reversed(log.read_text(errors="replace").splitlines()):
        try:
            event = json.loads(line)
        except ValueError:
            continue
        if isinstance(event, dict) and event.get("type") == "result":
            return event
    return None


def call_claude(prompt: str, *, cwd: Path, log: Path, model: str, budget: float,
                on_cost, on_retry, schema: dict | None = None, write: bool = False,
                permission_mode: str = "auto", timeout: int = 3600) -> Result:
    """Run one fresh session, retrying when the service (not the work) fails.

    on_cost is called with the cost of every session, including failed ones, and
    on_retry with the reason each time a session has to be repeated.
    """
    argv = [
        os.environ.get("HOTNREADY_CLAUDE", "claude"), "-p",
        "--output-format", "stream-json", "--verbose",
        "--model", model,
        # Skip the user's personal allow-rules, hooks and MCP servers: they were
        # granted for supervised use, not for an unattended loop.
        "--setting-sources", "project", "--strict-mcp-config",
        "--permission-prompts", "none",
    ]
    if write:
        argv += ["--permission-mode", permission_mode]
    else:
        # Not --restricted: that also hides the project's CLAUDE.md, and a reviewer that
        # can't see the project's rules can't enforce them.
        argv += ["--permission-mode", "dontAsk", "--tools", READ_ONLY_TOOLS]
    if schema:
        argv += ["--json-schema", json.dumps(schema)]
    env = {k: v for k, v in os.environ.items() if k != "CLAUDECODE"}
    env["HOTNREADY_ACTIVE"] = "1"  # the CLI refuses to start a factory inside a session

    spent = 0.0
    error = "unknown error"
    for attempt in range(len(RETRY_DELAYS) + 1):
        attempt_log = log.with_name(f"{log.name}.{attempt}.jsonl")
        limit = ["--max-budget-usd", f"{max(budget - spent, 0.01):.2f}"]
        with attempt_log.open("w") as out, LiveView(attempt_log):
            code = run_process(argv + limit, cwd=cwd, timeout=timeout, stdout=out,
                               stdin_text=prompt, env=env)
        event = _final_event(attempt_log)
        if event:
            cost = event.get("total_cost_usd") or 0.0
            spent += cost
            on_cost(cost)
        if code is None:
            if write:  # partial work is on disk; let the checks judge it
                return Result(timed_out=True)
            error = "session timed out"
        elif event is None:
            error = f"claude exited {code} without a result"
        elif event.get("subtype") == "error_max_budget_usd":
            raise Stop("budget", "the budget ran out")
        elif event.get("is_error"):
            error = str(event.get("result") or event.get("errors") or event.get("subtype"))
            if event.get("api_error_status") in (401, 403):
                raise Stop("paused", f"Claude Code is not authenticated: {error}")
        elif schema and not write and not isinstance(event.get("structured_output"), dict):
            error = "no structured output"
        else:
            denials = [json.dumps(d.get("tool_input", {}))[:300]
                       for d in event.get("permission_denials") or []]
            return Result(event.get("result") or "", event.get("structured_output"),
                          spent, denials)
        if spent >= budget:
            raise Stop("budget", "the budget ran out")
        if attempt < len(RETRY_DELAYS):
            delay = RETRY_DELAYS[attempt]
            on_retry(f"session failed ({error[:300]}); retrying in {delay}s")
            time.sleep(delay)
    raise Stop("paused", f"sessions keep failing: {error[:500]} (see {attempt_log})")


def run_checks(commands: list[str], *, cwd: Path, log: Path, timeout: int = 900) -> str:
    """Run every command. Return a report of the failures; empty means all passed."""
    failures = []
    with log.open("w") as out:
        for command in commands:
            out.write(f"$ {command}\n")
            out.flush()
            start = out.tell()
            code = run_process(["bash", "-c", command], cwd=cwd, timeout=timeout,
                               stdout=out, env={**os.environ, "CI": "1"})
            out.seek(0, os.SEEK_END)
            if code != 0:
                with log.open(errors="replace") as f:
                    f.seek(start)
                    tail = f.read()[-6000:]
                why = f"timed out after {timeout}s" if code is None else f"exited {code}"
                failures.append(f"$ {command}\n[{why}]\n{tail}")
    return "\n\n".join(failures)
