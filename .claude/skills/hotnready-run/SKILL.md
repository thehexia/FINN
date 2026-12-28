---
name: hotnready-run
description: Hand a proposal or feature idea to the software factory, which plans, builds, checks and reviews it unattended until it is done. Use when the user asks to run the factory or hotnready, or to have a proposal built by it.
argument-hint: "[proposal file, or what to build]"
---

# Start a factory run

Request: $ARGUMENTS

Run every command from the repository root. The user approves twice: the proposal if you wrote it,
and always the plan. Never approve either for them, and never pass `--yes` before they have
approved the plan.

1. **Get the proposal.** If the request names a file, use it as it is. Otherwise draft one: what
   must be true when it is done, as specific, testable statements, plus what is out of scope. Ask
   about anything that would change the result. Show the draft, and once the user agrees, save it
   to a temporary file with a short descriptive name. The run keeps its own copy.

2. **Find the checks.** Look for the project's own definition of done in its CLAUDE.md, AGENTS.md
   and the files they point to, then in its CI config and package scripts. Run each command once.
   If one already fails, stop and tell the user, because the factory would blame its own work.

3. **Check for uncommitted changes** with `git status --short`. The factory starts from the last
   commit, so tell the user if there are changes it won't see, and let them decide.

4. **Plan.** Run this in the foreground with a 10 minute timeout, with one `--check` per command,
   and `--budget <usd>` if the user gave a limit (the default is 20):

   ```sh
   .factory/hotnready run <proposal> --check "<command>" < /dev/null
   ```

   It prints the plan and stops as `awaiting-approval`; the exit code 1 is expected. Note the run
   name on the first line.

5. **Ask for approval.** Show the user the tasks, every assumption, every command marked `$`, and
   the budget. Say that those commands will run on their machine without asking again. Point out
   any check that looks wrong, because agents can't change it later.
   - To change the plan: `.factory/hotnready resume <run> --revise "<their words>" < /dev/null`,
     then show the new plan and ask again.

6. **Build.** Once they approve, start this as a background task:

   ```sh
   .factory/hotnready resume <run> --yes
   ```

   Tell the user it is running and that `/hotnready-status` shows progress. Don't poll it: you are
   told when it ends. If this session closes first, `/hotnready-resume` picks it up again.

7. **Report when it stops.** `complete` means the factory ran every final check and they passed
   (`.factory/hotnready log <run> --kind check`). If it is `complete`, say what was built, what it cost, what was
   rejected along the way (`.factory/hotnready log <run> --kind reject`) and what only a person
   can test. Give them the review command it printed. Don't merge or push unless they ask. For any
   other status, follow the hotnready-resume skill.
