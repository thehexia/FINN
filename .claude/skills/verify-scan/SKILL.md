---
name: verify-scan
description: Verify that scanner.list and scanner.scan work end to end against the virtual TWAIN driver, unattended. MUST be run after every factory (hotnready) run finishes and before reporting it complete, and whenever asked to verify or test scanning.
---

# Verify scanning end to end

Run the check in the tree the work is in: after a factory run, the run's worktree
(`~/.hotnready/runs/<id>/worktree`); otherwise the repository root.

```sh
./scripts/check-scan.sh
```

If that tree has no `crates/modules/scanner`, say this check does not apply, and why. If it
has the module but not the script, that is a FAIL.

- **Exit code 0 is PASS.** The output must show `a_site_lists_and_scans_the_virtual_driver ... ok`.
- **Anything else is FAIL.** Report the failing assertion and the last warnings. After a
  factory run, a FAIL means the run is not done.
- If the driver is missing or out of date, ask the user to run
  `./scripts/build-virtual-scanner.sh install` in a terminal (it needs their password), then
  run the check again. That is still a FAIL until it passes.

Do not edit the test, the script or the driver to make the check pass without telling the user.
It covers the virtual driver only: not real scanners, the consent dialog or the driver's window.
