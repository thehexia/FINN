"""A software factory: hand it a proposal and it loops until the work is done."""

import argparse
import json
import os
import sys
from pathlib import Path

from .agent import Stop
from .factory import Factory, git, home, say
from .journal import activity, render
from .prompts import bullets
from .vendor import FOLDER, SKILLS, vendor


def show_plan(plan):
    say(f"\n{plan['summary']}\n\nWhy this plan: {plan['rationale']}\n\nAssumptions:\n{bullets(plan['assumptions'])}\n")
    for i, t in enumerate(plan["tasks"], 1):
        say(f"{i}. {t['title']}")
        for c in t["criteria"]:
            say(f"     - {c}")
        for c in t["checks"]:
            say(f"     $ {c}")
    say("\nChecks for the finished project:")
    for c in plan["final_checks"]:
        say(f"  $ {c}")


def ask(plan):
    show_plan(plan)
    if not sys.stdin.isatty():
        return "quit"
    say("\nThe commands marked $ will run on this machine without asking again.")
    while True:
        try:
            answer = input("Start? [y]es, [q]uit, or type what to change: ").strip()
        except EOFError:
            return "quit"
        if answer.lower() in ("y", "yes"):
            return "yes"
        if answer.lower() in ("q", "quit", "n", "no"):
            return "quit"
        if answer:
            return answer


def auto_approve(plan):
    show_plan(plan)
    return "yes"


def revise_then_ask(change):
    changes = [change]
    return lambda plan: changes.pop() if changes else ask(plan)


def drive(factory, yes, revise=""):
    s = factory.state
    say(f"Run {s['id']}\n  worktree {factory.tree}\n  logs     {factory.dir / 'logs'}")
    status = factory.run(
        revise_then_ask(revise) if revise else auto_approve if yes else ask)
    if status == "active":
        return 1
    say(f"\n{status.upper()}: ${s['cost']:.2f} spent, "
        f"{sum(t['done'] for t in s['tasks'])}/{len(s['tasks'])} tasks done")
    if status == "complete":
        say(f"\nWhy:    {sys.argv[0]} log {s['id']}\nReview: git -C {s['repo']} log -p HEAD..{s['branch']}")
        return 0
    say(f"\nContinue: {sys.argv[0]} resume {s['id']}"
        + (" --budget <usd>" if status == "budget" else "")
        + (' --hint "..."' if status == "stuck" else ""))
    return 1


def find_run(run_id):
    path = home() / run_id
    if Path(run_id).name != run_id or not (path / "state.json").exists():
        raise Stop("invalid", f"no run called {run_id} (see: hotnready list)")
    return Factory(path)


def show_log(factory, a):
    if a.session:
        logs = sorted((factory.dir / "logs").glob(f"{a.session:03d}-*"))
        if not logs:
            raise Stop("invalid", f"no session {a.session} in this run")
        for path in logs:
            say(f"== {path}")
            if path.suffix == ".log":  # output of the checks
                say(path.read_text(errors="replace"))
                continue
            for line in path.read_text(errors="replace").splitlines():
                for shown in activity(line):
                    say(f"  · {shown}")
        return
    events = factory.journal.events()
    if not events:
        say("No decisions recorded (runs made before the journal existed have none).")
    for event in events:
        if a.task in (None, event["task"]) and (not a.kind or event["kind"] in a.kind):
            say(render(event))


def positive(kind):
    def parse(value):
        number = kind(value)
        if not number > 0:
            raise argparse.ArgumentTypeError("must be more than 0")
        return number
    return parse


def main(argv=None):
    p = argparse.ArgumentParser(prog="hotnready", description=__doc__)
    sub = p.add_subparsers(dest="command", required=True)

    r = sub.add_parser("run", help="implement a proposal")
    r.add_argument("proposal", type=Path)
    r.add_argument("--repo", type=Path, default=Path("."))
    r.add_argument("--init", action="store_true", help="create --repo as a new git repository")
    r.add_argument("--check", action="append", default=[], metavar="CMD",
                   help="command that must pass after every task (repeatable)")
    r.add_argument("--budget", type=positive(float), default=20.0, metavar="USD")
    r.add_argument("--model", default="opus")
    r.add_argument("--max-attempts", type=positive(int), default=4,
                   help="tries per task before a change of approach")
    r.add_argument("--max-rounds", type=positive(int), default=5,
                   help="follow-up rounds after the final audit")
    r.add_argument("--permission-mode", default="auto",
                   choices=["auto", "acceptEdits", "dontAsk", "bypassPermissions"])
    r.add_argument("--yes", action="store_true", help="start without showing the plan for approval")

    c = sub.add_parser("resume", help="continue a stopped run")
    c.add_argument("run")
    c.add_argument("--budget", type=positive(float), metavar="USD", help="new total budget")
    c.add_argument("--hint", default="", help="advice for the task it is stuck on")
    c.add_argument("--drop-check", metavar="TEXT",
                   help="remove the checks containing TEXT, for when a check itself is wrong")
    c.add_argument("--revise", default="", metavar="TEXT",
                   help="change the plan, then show it again for approval")
    c.add_argument("--yes", action="store_true", help="approve the plan as last shown")

    sub.add_parser("list", help="show all runs")

    g = sub.add_parser("log", help="show what a run decided and why")
    g.add_argument("run")
    g.add_argument("--task", type=positive(int), metavar="N", help="only this task")
    g.add_argument("--kind", action="append", metavar="KIND",
                   help="only this kind, such as reject, review or audit (repeatable)")
    g.add_argument("--session", type=positive(int), metavar="N",
                   help="replay one session or check run: the number in [brackets]")

    v = sub.add_parser("vendor", help=f"copy the factory into a repository's {FOLDER} folder")
    v.add_argument("repo", type=Path)
    a = p.parse_args(argv)

    try:
        if a.command in ("run", "resume") and os.environ.get("HOTNREADY_ACTIVE"):
            raise Stop("invalid", "a factory session can't start or resume a factory run")
        if a.command == "list":
            for path in sorted(home().glob("*/state.json"), key=lambda f: f.stat().st_mtime):
                s = json.loads(path.read_text())
                say(f"{s['id']:<44} {s['status']:<18} "
                    f"{sum(t['done'] for t in s['tasks'])}/{len(s['tasks'])} tasks  "
                    f"${s['cost']:.2f}  {s['repo']}")
            return 0
        if a.command == "vendor":
            root = git(a.repo, "rev-parse", "--show-toplevel", check=False) if a.repo.is_dir() else None
            if not root or root.returncode:
                raise Stop("invalid", f"{a.repo} is not a git repository")
            repo = Path(root.stdout.strip())
            try:
                vendor(repo)
            except ValueError as e:
                raise Stop("invalid", str(e))
            say(f"Copied to {repo / FOLDER}\n\nCommit it:  git -C {repo} add {FOLDER} {SKILLS} && "
                f"git -C {repo} commit -m \"Add the software factory\"\n"
                f"Use it:     /hotnready-run in Claude Code, or {FOLDER}/hotnready run proposal.md")
            return 0
        if a.command == "log":
            show_log(find_run(a.run), a)
            return 0
        if a.command == "resume":
            factory = find_run(a.run)
            if a.revise and (a.yes or factory.state["approved"]):
                raise Stop("invalid", "--revise is for a plan that isn't approved yet")
            if a.budget:
                factory.state["config"]["budget"] = a.budget
            if a.drop_check:
                factory.drop_check(a.drop_check)
            factory.unstick(a.hint)
            return drive(factory, a.yes, a.revise)

        repo = a.repo.resolve()
        if not a.proposal.is_file():
            raise Stop("invalid", f"{a.proposal} is not a file")
        if a.init:
            if repo.exists() and any(repo.iterdir()):
                raise Stop("invalid", f"--init needs a new or empty directory: {repo}")
            repo.mkdir(parents=True, exist_ok=True)
            git(repo, "init", "-b", "main")
            git(repo, "commit", "--allow-empty", "-m", "Initial commit")
        factory = Factory.create(
            a.proposal, repo, checks=a.check, budget=a.budget, model=a.model,
            max_attempts=a.max_attempts, max_rounds=a.max_rounds,
            permission_mode=a.permission_mode)
        if git(repo, "status", "--porcelain").stdout.strip():
            say("Note: the run starts from HEAD and won't see your uncommitted changes.")
        return drive(factory, a.yes)
    except Stop as stop:
        say(f"error: {stop}")
        return 2


if __name__ == "__main__":
    sys.exit(main())
