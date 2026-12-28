"""The loop: plan -> (build -> check -> review -> commit)* -> audit -> repeat."""

import fcntl
import json
import os
import re
import subprocess
import time
from pathlib import Path

from . import prompts
from .agent import Stop, call_claude, run_checks
from .journal import Journal, mark
from .vendor import PROTECTED

MAX_DIFF = 200_000


def home() -> Path:
    return Path(os.environ.get("HOTNREADY_HOME", Path.home() / ".hotnready")) / "runs"


def git(cwd, *args, check=True) -> subprocess.CompletedProcess:
    p = subprocess.run(["git", *args], cwd=cwd, capture_output=True, text=True, errors="replace")
    if check and p.returncode:
        raise Stop("paused", f"git {' '.join(args)} failed: {p.stderr.strip() or p.stdout.strip()}")
    return p


def say(message=""):
    print(message, flush=True)


class Factory:
    def __init__(self, run_dir: Path):
        self.dir = run_dir
        self.tree = run_dir / "worktree"
        self.state = json.loads((run_dir / "state.json").read_text())
        self.proposal = (run_dir / "proposal.md").read_text()
        self.journal = Journal(run_dir / "events.jsonl")
        self.task = None
        self.last_log = None

    @classmethod
    def create(cls, proposal: Path, repo: Path, **config) -> "Factory":
        text = proposal.read_text()
        if not text.strip():
            raise Stop("invalid", f"{proposal} is empty")
        if git(repo, "rev-parse", "--verify", "HEAD", check=False).returncode:
            raise Stop("invalid", f"{repo} is not a git repository with a commit "
                                  "(use --init to start a new one)")
        slug = re.sub(r"[^a-z0-9]+", "-", proposal.stem.lower()).strip("-")[:30] or "run"
        run_id = f"{slug}-{time.strftime('%m%d-%H%M%S')}"
        run_dir = home() / run_id
        (run_dir / "logs").mkdir(parents=True)
        (run_dir / "proposal.md").write_text(text)
        branch = f"factory/{run_id}"
        git(repo, "worktree", "add", "-b", branch, str(run_dir / "worktree"), "HEAD")
        state = {"id": run_id, "repo": str(repo), "branch": branch, "status": "new",
                 "reason": "", "approved": False, "cost": 0.0, "calls": 0, "rounds": 0,
                 "plan": None, "tasks": [], "summary": "", "config": config}
        (run_dir / "state.json").write_text(json.dumps(state, indent=2))
        return cls(run_dir)

    # --- plumbing

    def save(self):
        tmp = self.dir / "state.json.tmp"
        tmp.write_text(json.dumps(self.state, indent=2))
        tmp.replace(self.dir / "state.json")

    def record(self, kind, message, details=(), log=False):
        """Journal a decision. log=True links the session or check run it came from."""
        task = self.task
        self.journal.record(
            kind, message, details=details, cost=self.state["cost"],
            task=self.state["tasks"].index(task) + 1 if task else None,
            attempt=len(task["feedback"]) + 1 if task else None,
            log=self.last_log if log else None)

    def log_path(self, role) -> Path:
        self.state["calls"] += 1
        self.save()
        self.last_log = f"{self.state['calls']:03d}-{role}"
        return self.dir / "logs" / self.last_log

    def add_cost(self, cost):
        self.state["cost"] += cost
        self.save()

    def claude(self, role, prompt, **kwargs):
        cfg = self.state["config"]
        left = cfg["budget"] - self.state["cost"]
        if left <= 0:
            raise Stop("budget", f"the ${cfg['budget']:.2f} budget is spent")
        return call_claude(prompt, cwd=self.tree, log=self.log_path(role), model=cfg["model"],
                           budget=left, on_cost=self.add_cost,
                           on_retry=lambda why: self.record("retry", why, log=True),
                           permission_mode=cfg["permission_mode"], **kwargs)

    def final_checks(self):
        return list(dict.fromkeys(self.state["config"]["checks"]
                                  + self.state["plan"]["final_checks"]))

    # --- the loop

    def run(self, approve) -> str:
        """Drive to completion. approve(plan) returns "yes", "quit", or feedback."""
        lock = (self.dir / "lock").open("w")
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            say("This run is already active in another process.")
            return "active"
        s = self.state
        s.update(status="running", reason="")
        self.save()
        try:
            self.plan(approve)
            while True:
                while task := next((t for t in s["tasks"] if not t["done"]), None):
                    self.work(task)
                if self.audit():
                    s["status"] = "complete"
                    break
        except Stop as stop:
            s.update(status=stop.status, reason=str(stop))
        except KeyboardInterrupt:
            s.update(status="paused", reason="interrupted")
        except BaseException as e:
            s.update(status="paused", reason=f"internal error: {e!r}")
            raise
        finally:
            self.save()
            self.record("stop", f"{s['status']}: {s['reason'] or s['summary']}")
            lock.close()
        return s["status"]

    def plan(self, approve):
        s = self.state
        feedback = ""
        while not s["approved"]:
            if not s["plan"] or feedback:
                self.record("plan", f"revising: {feedback}" if feedback else "reading the proposal")
                previous = json.dumps(s["plan"], indent=2) if s["plan"] else ""
                s["plan"] = self.claude(
                    "plan", prompts.plan(
                        self.proposal, s["config"]["checks"], previous, feedback),
                    schema=prompts.PLAN_SCHEMA).data
                self.save()
                self.record("plan", f"{len(s['plan']['tasks'])} task(s): {s['plan']['rationale']}",
                            [f"assumed: {a}" for a in s["plan"]["assumptions"]], log=True)
            if not self.final_checks():
                feedback = "final_checks was empty. Give at least one command."
                continue
            answer = approve({**s["plan"], "final_checks": self.final_checks()})
            if answer == "quit":
                raise Stop("awaiting-approval", "the plan has not been approved")
            if answer != "yes":
                feedback = answer
                continue
            s["tasks"] = [self.new_task(**t) for t in s["plan"]["tasks"]]
            s["approved"] = True
            self.save()
            self.record("approve", "plan approved")

    @staticmethod
    def new_task(title, detail, criteria, checks, **_):
        return {"title": title, "detail": detail, "criteria": criteria, "checks": checks,
                "done": False, "attempts": 0, "rescued": False, "base": "", "guidance": "",
                "feedback": [], "report": ""}

    def work(self, task):
        s, cfg = self.state, self.state["config"]
        self.task = task
        say()
        self.record("task", f"{task['title']} ({s['tasks'].index(task) + 1} of {len(s['tasks'])})")
        if not task["base"]:
            task["base"] = git(self.tree, "rev-parse", "HEAD").stdout.strip()
        checks = list(dict.fromkeys(cfg["checks"] + task["checks"]))
        while not task["done"]:
            if task["attempts"] >= cfg["max_attempts"]:
                self.rescue(task)
            task["attempts"] += 1
            self.record("build", f"started (${s['cost']:.2f} spent)")
            feedback = task["feedback"][-1] if task["feedback"] else ""
            result = self.claude("build", prompts.build(
                self.proposal, task, checks, feedback, task["guidance"]),
                schema=prompts.BUILD_SCHEMA, write=True)
            output = result.data or {"report": result.text, "decisions": []}
            task["report"] = output["report"]
            decisions = [f"{d['decision']} Why: {d['why']}" for d in output["decisions"]]
            self.record("build", output["report"] or "ended without a report", [
                f"chose: {d['decision']}\nwhy: {d['why']}\nrejected: {d['rejected']}"
                for d in output["decisions"]], log=True)
            if problem := self.judge(task, checks, decisions):
                if result.timed_out:
                    problem = "The session ran out of time.\n\n" + problem
                if result.denials:
                    problem += ("\n\nThese tool calls were denied by permissions; find another "
                                "way:\n" + prompts.bullets(result.denials))
                self.record("reject", "sent back to the builder", [problem[:1500]], log=True)
                task["feedback"].append(problem)
            else:
                task["done"] = True
            self.save()
        self.task = None

    def judge(self, task, checks, decisions) -> str:
        """Return why the work is rejected, or commit it and return an empty string."""
        branch = git(self.tree, "branch", "--show-current").stdout.strip()
        if branch != self.state["branch"]:
            return f"You left the branch. Bring your work back to {self.state['branch']}."
        # Builders sometimes commit despite being told not to. Undo the commits but keep the
        # work, so only accepted work is ever committed.
        git(self.tree, "reset", "--soft", task["base"])
        if failures := self.check(checks):
            return "Checks failed:\n" + failures
        git(self.tree, "add", "-A")
        changed = git(self.tree, "diff", "--cached", "--name-only", task["base"], "--",
                      *PROTECTED).stdout
        if changed:  # a loop that can edit its own judge has no judge
            return ("These files belong to the factory running this task and must not change. "
                    f"Restore them from commit {task['base']}:\n{changed}")
        diff = git(self.tree, "diff", "--cached", task["base"]).stdout
        if len(diff) > MAX_DIFF:
            stat = git(self.tree, "diff", "--cached", "--stat", task["base"]).stdout[-20_000:]
            diff = (f"{stat}\n\n{diff[:MAX_DIFF]}\n[diff cut here: read the remaining files "
                    "in the repository]")
        review = self.claude(
            "review", prompts.review(
                self.proposal, task, diff or "(no changes)", checks, decisions),
            schema=prompts.REVIEW_SCHEMA).data
        verdicts = review["verdicts"]
        # A reviewer can't wave through a criterion it marked as unmet.
        problems = review["problems"] or [
            f"Not met: {v['criterion']} ({v['evidence']})" for v in verdicts if not v["met"]]
        self.record("review", f"{len(problems)} problem(s)" if problems else "accepted", [
            f"{mark(v['met'])} {v['criterion']}\n{v['evidence']}" for v in verdicts], log=True)
        if problems:
            return "The reviewer found problems:\n" + prompts.bullets(problems)
        if git(self.tree, "diff", "--cached", "--quiet", check=False).returncode:
            commit = git(self.tree, "commit", "-m", task["title"], check=False)
            if commit.returncode:  # usually a pre-commit hook, which the builder can satisfy
                return "git commit failed:\n" + (commit.stdout + commit.stderr)[-6000:]
            self.record("commit", git(self.tree, "log", "-1", "--format=%h %s").stdout)
        else:
            self.record("commit", "nothing to commit: the repository already satisfied this task")
        return ""

    def check(self, commands) -> str:
        failures = run_checks(commands, cwd=self.tree,
                              log=self.log_path("checks").with_suffix(".log"))
        self.record("check", "failed" if failures else "passed",
                    [f"$ {c}" for c in commands], log=True)
        return failures

    def rescue(self, task):
        """After repeated failure, get one fresh diagnosis, then hand over to a person."""
        if task["rescued"]:
            raise Stop("stuck", f"\"{task['title']}\" still fails after a change of approach. "
                                f"Last rejection:\n{task['feedback'][-1][:3000]}")
        self.record("rescue", f"{task['attempts']} failed tries: asking for a diagnosis")
        history = "\n\n---\n\n".join(f[-5000:] for f in task["feedback"][-5:])
        advice = self.claude("rescue", prompts.rescue(
            self.proposal, task, history, task["report"][-5000:]),
            schema=prompts.RESCUE_SCHEMA).data
        self.record("rescue", advice["diagnosis"], [
            "needs you" if advice["needs_human"] else f"new approach: {advice['guidance']}"], log=True)
        if advice["needs_human"]:
            raise Stop("stuck", f"\"{task['title']}\" needs you: {advice['diagnosis']}")
        task.update(rescued=True, attempts=0,
                    guidance=f"{task['guidance']}\n\n{advice['guidance']}".strip())
        self.save()

    def audit(self) -> bool:
        """True when finished. Otherwise queues tasks for whatever is missing."""
        s = self.state
        checks = self.final_checks()
        say()
        if failures := self.check(checks):
            gaps = [{"title": "Fix failing project checks",
                     "detail": f"These commands must pass:\n{failures}",
                     "criteria": ["Every project check passes, fixed at the root cause"]}]
        else:
            report = self.claude("audit", prompts.audit(
                self.proposal, [t["title"] for t in s["tasks"]], s["plan"]["assumptions"],
                checks), schema=prompts.AUDIT_SCHEMA).data
            s["summary"], gaps = report["summary"], report["gaps"]
            if not gaps:  # nor can an auditor finish with a requirement it marked undelivered
                gaps = [{"title": f"Deliver: {r['requirement'][:60]}",
                         "detail": f"{r['requirement']}\n\nThe audit found: {r['evidence']}",
                         "criteria": [r["requirement"]]}
                        for r in report["requirements"] if not r["delivered"]]
            self.record("audit", f"{len(gaps)} gap(s)" if gaps else "proposal delivered", [
                f"{mark(r['delivered'])} {r['requirement']}\n{r['evidence']}"
                for r in report["requirements"]], log=True)
            if not gaps:
                return True
        if s["rounds"] >= s["config"]["max_rounds"]:
            raise Stop("stuck", f"gaps remain after {s['rounds']} follow-up rounds:\n"
                                + prompts.bullets(g["title"] for g in gaps))
        s["rounds"] += 1
        self.record("round", f"follow-up round {s['rounds']} of {s['config']['max_rounds']}",
                    [f"new task: {g['title']}" for g in gaps])
        # Follow-ups reuse the approved checks, so no unapproved command is ever run here.
        s["tasks"] += [self.new_task(**g, checks=checks) for g in gaps]
        self.save()
        return False

    def drop_check(self, text):
        """Remove the checks containing text, on the owner's say-so."""
        s = self.state
        if not s["approved"]:
            raise Stop("invalid", "the plan isn't approved yet: ask for the change there")
        lists = [s["config"]["checks"], s["plan"]["final_checks"],
                 *(t["checks"] for t in s["tasks"] if not t["done"])]
        dropped = list(dict.fromkeys(c for checks in lists for c in checks if text in c))
        if not dropped:
            raise Stop("invalid", f"no check contains: {text}")
        if all(c in dropped for c in self.final_checks()):
            raise Stop("invalid", "that would leave no checks for the finished project")
        for checks in lists:
            checks[:] = [c for c in checks if c not in dropped]
        self.save()
        self.record("resume", "you dropped checks", [f"$ {c}" for c in dropped])

    def unstick(self, hint=""):
        """Give a stuck run another go, optionally with advice from the owner."""
        if self.state["status"] != "stuck" and not hint:
            return
        self.record("resume", f"another go, with your hint: {hint}" if hint else "another go")
        self.state["rounds"] = 0
        if task := next((t for t in self.state["tasks"] if not t["done"]), None):
            task.update(attempts=0, rescued=False)
            if hint:
                task["guidance"] = f"{task['guidance']}\n\nFrom the owner: {hint}".strip()
        elif hint:
            say("No task is open, so --hint was not used.")
