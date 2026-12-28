# FINN Constitution

Rules for everyone who changes this repository, human or agent. **MUST** and
**MUST NOT** are binding. **SHOULD** may be broken with a stated reason.

If a task cannot be done within these rules, stop and explain the conflict. Do
not work around a rule, weaken a check, or edit this file to make a change pass.

## 1. Module boundaries

FINN is one binary made of isolated modules.

- A module MUST be its own crate under `crates/modules/`.
- A module MUST NOT depend on another module, including in dev-dependencies.
  Among workspace crates it may depend only on `finn-kernel`. The one exception:
  the `scanner` module may also depend on `finn-twain-sys`.
- When one module needs something from another, it MUST ask through a trait:
  define the trait in the kernel (or in the consuming module, if only the app
  implements it) and connect the two in `crates/app`.
- A module MUST NOT read or write another module's files or stored data.
- A module SHOULD keep its internals private and export only what the app needs
  to construct it.

## 2. Kernel

- The kernel holds shared contracts: traits and the types in their signatures.
- It MUST NOT contain feature logic or depend on any module.
- Code SHOULD stay in its module until a second crate needs the contract.
- There MUST NOT be a catch-all `common` or `utils` crate.

## 3. App

- `crates/app` is the composition root: it builds modules, connects them and
  starts them. It is the only crate that may depend on modules.
- It also holds platform adapters, such as dialogs. It MUST NOT hold feature
  logic or make permission decisions.

## 4. Native code

`unsafe` is confined to one crate, `crates/twain-sys` (`finn-twain-sys`).

- It holds the bindings to TWAIN and offers a safe interface. It MUST NOT hold
  feature logic or depend on another workspace crate.
- Only the `scanner` module may depend on it.
- Every `unsafe` block MUST have a `// SAFETY:` comment saying why it is sound.
- Its lints MUST match the workspace lints except `unsafe_code`.
- Third-party drivers can crash or hang, so they MUST be loaded in a separate
  helper process, never in the FINN app itself. The helper is a binary of the
  `scanner` module.

## 5. Security

Any website can try to reach FINN, so treat all of its input as hostile.

- The server MUST listen on loopback only.
- The `Origin` and `Host` checks MUST NOT be removed or loosened.
- Every call from a website MUST be authorized before module code runs.
- Consent MUST come from the user. Anything unclear (closed dialog, error,
  timeout) is a denial, and allowing MUST NOT be the default button.
  Known gap: the dialog on Windows and Linux does not yet default to "No".
- A new module MUST describe its capability in plain words that tell the user
  what a site will be able to do.
- A capability SHOULD be narrow. Something noticeably more dangerous than what a
  module already does belongs in a new module, so it is consented to separately.
- Error messages sent to websites MUST NOT reveal paths or other private details.

## 6. Code

- `unsafe` is forbidden outside `crates/twain-sys` (section 4). Every other
  crate MUST inherit the workspace lints.
- Dependency versions MUST be declared in `[workspace.dependencies]`.
- The code MUST build with the `rust-version` in `Cargo.toml`.
- Input from outside the process MUST NOT be able to cause a panic.
- Errors SHOULD be typed (`thiserror`) where callers act on them, and `anyhow`
  where they are only reported.
- Blocking work MUST NOT run on async worker threads.
- Prefer the simplest code that works. Do not add abstractions or options for
  needs that do not exist yet.

## 7. Testing

Tests MUST form a pyramid: mostly unit tests, fewer integration tests, fewest
end-to-end tests.

| Level       | Covers                                  | Lives in                       |
| ----------- | --------------------------------------- | ------------------------------ |
| Unit        | Logic inside one crate, no network      | `#[cfg(test)]` under `src/`    |
| Integration | One crate through its public interface  | that crate's `tests/`          |
| End-to-end  | The assembled app, as a website uses it | `crates/app/tests/`            |

- Across the workspace, unit tests MUST outnumber integration tests, and
  integration tests MUST outnumber end-to-end tests.
- A behavior MUST be tested at the lowest level that can show it. A higher-level
  test is only for what the lower levels cannot show, such as wiring or the wire
  protocol.
- End-to-end tests SHOULD cover only critical journeys, such as a site being
  allowed or denied.
- Higher-level tests SHOULD NOT repeat cases that unit tests already cover.
- New behavior and bug fixes MUST come with tests.
- Module tests MUST replace other modules with fakes of the kernel traits.
- Tests MUST NOT open real dialogs or touch the user's data directory.
  Temporary directories and loopback sockets are fine.
- Tests MUST NOT drive real hardware or load installed drivers. Use a fake.
  The only exception is scan verification, below.

### Scan verification

Fakes cannot show that scanning works, so `./scripts/check-scan.sh` lists and
scans through the real app, helper and TWAIN, with the virtual driver in
`testing/virtual-scanner`. It is the one exception to the rule on drivers above.

- It MUST run unattended. The test approves its own made-up site in a temporary
  data directory; no dialog opens.
- It MUST NOT scan from a real scanner.
- It MUST fail, never skip, when the driver is missing or out of date or no
  correct image comes back.
- The scan test MUST run only through this script, never through `cargo test`.
- Hiding the driver's window MUST NOT be possible in a release build.

## 8. Definition of done

All of these MUST pass:

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
./scripts/check-windows.sh
./scripts/check-scan.sh
```

`check-scan.sh` applies to any branch that has the `scanner` module. It MUST
also pass at the end of every factory run, through the `verify-scan` skill,
before the run is reported complete.

`README.md` MUST be updated when behavior, the protocol or the layout changes.

## Changing this file

Only change the constitution when the user asks for that change.
