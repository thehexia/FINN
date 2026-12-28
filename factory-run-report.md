# Factory run review: "complete" did not mean "works"

A review of one hotnready run, with proposed changes to the factory. It rests on a single run,
so treat the recommendations as hypotheses to test.

## Summary

The factory turned a feature request into reviewed, tested, committed code with nobody
watching. It reported `complete` although the feature had never been run. Its definition of
done is "tasks accepted, checks pass, audit finds no gap". Nothing in the loop requires the
product to do what was asked.

## The run

The request: add an endpoint that scans one image through installed TWAIN scanner drivers,
32-bit and 64-bit, in a Rust desktop app. TWAIN is a native driver interface, so the outcome
depends on third-party code and hardware.

Settings: model `opus`, budget $20, four checks (format, lint, tests, a Windows
cross-compile lint).

| Measure | Result |
| --- | --- |
| Plan approval to `complete` | 47 minutes |
| Cost | $17.19: build $10.62, review $3.27, audit $2.05, plan $1.25 |
| Tasks | 4 planned, 1 added by the audit |
| Build attempts | 8, of which review rejected 3 |
| Follow-up rounds | 1 of 5 |
| Rescues | 0 |

## What worked

- **Review found real defects**, such as a documented example with the wrong call order, and
  a thread check that ran after the native library had already loaded.
- **The audit found something no check covered:** a probable Linux build failure, which it
  queued and fixed. No check builds Linux, so the fix is still unverified.
- **The plan surfaced its assumptions**, and revising it before approval worked.

## What did not

### 1. Nothing ran the product

Tests used a fake driver, as the project's rules required. The Windows check only compiles.
The audit reads code with `Read,Grep,Glob`. The planner considered an end-to-end scanning
test, rejected it because tests must not load drivers, and listed manual steps instead. The
run still ended as `complete`, with no marker that the main behaviour was unverified.

### 2. The final instructions were wrong

The summary said to open the example page as a file. The app rejects `file://` origins. No
role executes the instructions it writes.

### 3. Two attempts went on a claim the reviewer could not check

The first task changed a dialog's default button. The reviewer rejected it twice, because
safety depended on how a third-party library handles a closed dialog. The first rejection
was argued from memory; the second asked for the library's source to be quoted. A later
independent reading of that source showed the builder's behaviour was correct. The reviewer
was right not to accept an unproven safety claim. The loop needs a cheaper way to prove one.

## After the run

A check was then written by hand that lists and scans through the running app, against a
virtual scanner driver, unattended. Its first run failed: the driver could not be opened.
The fault was in the virtual driver (ported by hand for this check), not in the factory's
code. With the driver fixed, the check passed: the factory's scanning code works against the
virtual driver. Scanning from real hardware, and on Windows or Linux, is **still unverified**.

The narrower point stands: a check that runs the product exposes failures that compiling,
faked tests and code reading cannot, and such a check could be built for this feature.

## Why it does not feel persistent

The loop persists against its checks, not against the goal.

| Behaviour | Effect |
| --- | --- |
| Done means checks pass and a reading audit finds no gap | Weak checks end the run early |
| The audit cannot execute anything | "Delivered" means code exists and looks connected |
| Each build is a fresh session given only the latest rejection and any rescue guidance | Earlier lessons can be lost |
| Checks are fixed at plan approval | A missing check stays missing |
| Budget, attempts and rounds are capped | Intended, but they bound persistence |

The checks were supplied by the operator, so a weak set is partly an operator error. The
factory did not point it out.

## Recommendations

In order of expected value. All are generic: project specifics stay in the project, as
commands the factory runs.

1. **Require a verification map in the plan.** For each requirement in the proposal, name the
   command that exercises it. Show the requirements with none at approval, and ask for a
   check or an explicit waiver.
2. **Do not report plain `complete` for unverified work.** Add a status such as
   `complete-unverified` that lists what was never run.
3. **Add a verifier role after the audit** that can run commands but not edit files. It
   builds the product, uses it as a user would, follows the written instructions, and turns
   failures into tasks.
4. **Carry rejection history forward.** Give builders a short digest of every earlier
   rejection of the task, not only the last.
5. **Let reviewers settle claims with evidence.** Allow reading installed dependency sources,
   or require the builder to quote them when correctness depends on them.
6. **Ask for outcome checks at planning time.** When a feature depends on hardware or a
   service, the planner should propose a fake at the system boundary (here, a virtual
   driver) and a task to build it.

## How to measure improvement

Run the same proposal from the same commit under each setup, including any alternative such
as OpenSpec, and compare:

- whether an outcome check, hidden from the builders, passes
- time, cost and number of human interventions
- defects found afterwards, and whether the final report was accurate about them

No OpenSpec run was made for this review, so it draws no comparison.

## Limits of this review

One run, one feature, one model. The feature was unusually hard to verify. The author of this
review also chose the run's checks and wrote the follow-up check.
