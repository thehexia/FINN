---
name: hotnready-status
description: Show how software factory (hotnready) runs are going, what they decided and why. Use when the user asks about factory progress, or why the factory chose, rejected or got stuck on something.
argument-hint: "[run name or question]"
---

# Show what the factory is doing and why

Request: $ARGUMENTS

This only reads. Don't start, resume or stop anything. Run from the repository root.

1. Find the run with `.factory/hotnready list`. It covers every repository on this machine, newest
   last, so match on the repository path. Without a name, use this repository's newest run.

2. Read what the question needs:

   ```sh
   .factory/hotnready log <run>                 # every decision, in order
   .factory/hotnready log <run> --task <n>      # one task
   .factory/hotnready log <run> --kind reject   # also: plan, build, check, review, rescue, audit
   .factory/hotnready log <run> --session <n>   # what one session did: the number in [brackets]
   ```

3. Answer in a few sentences: the status, tasks done, money spent, what it is working on, and any
   rejections with their reasons. A run listed as `running` whose last entry is old may have been
   killed; say so rather than guess.

Checks, commits and stops are facts recorded by the factory. Reasons and evidence are what a model
said. If the user doubts one, compare it with that session or with the code.
