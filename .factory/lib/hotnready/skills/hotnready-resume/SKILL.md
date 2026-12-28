---
name: hotnready-resume
description: Continue a software factory (hotnready) run that stopped, is stuck, ran out of budget or is waiting for plan approval. Use when the user asks to resume, unstick, approve or continue a factory run.
argument-hint: "[run name] [advice]"
---

# Continue a stopped factory run

Request: $ARGUMENTS

Run from the repository root. Find the run with `.factory/hotnready list` (without a name, this
repository's newest unfinished run), then read why it stopped with
`.factory/hotnready log <run> --kind stop`.

| Status | What to do |
|---|---|
| `awaiting-approval` | Show the plan again with `.factory/hotnready resume <run> < /dev/null`. Add `--yes` only after the user approves it, or `--revise "<their words>"` to change it. |
| `paused` | Fix the cause if there is one, such as signing in, then resume. |
| `budget` | Say what was spent and ask for a new total. Use `--budget <usd>`. |
| `stuck` | Look into it first, as below. |
| `running` | It may still be active. Resuming is safe: it refuses if so, and continues if it was killed. |

For `stuck`, read the rejections and the diagnosis (`--kind reject`, `--kind rescue`) and the code
in the run's worktree. Tell the user the cause and what you recommend, then use the one they pick:

- `--hint "<advice>"` when the agents need a decision or information.
- `--drop-check "<text in the command>"` when a check itself is wrong. This lowers the bar, so
  name the exact command and use it only if the user agrees.

Unless you are only showing or revising a plan, start `.factory/hotnready resume <run> ...` as a
background task. Don't poll it: you are told when it ends. Then report the result, and don't merge
or push unless asked.
