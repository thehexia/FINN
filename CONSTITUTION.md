# FINN Constitution

Rules for everyone who changes this repository, human or agent. **MUST** and
**MUST NOT** are binding. **SHOULD** may be broken with a stated reason.

If a task cannot be done within these rules, stop and explain the conflict. Do
not work around a rule, weaken a check, or edit this file to make a change pass.

## 1. Module boundaries

FINN is one binary made of isolated modules.

- A module MUST be its own crate under `crates/modules/`.
- A module MUST NOT depend on another module, including in dev-dependencies.
  Among workspace crates it may depend only on `finn-kernel`.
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

## 4. Security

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

## 5. Code

- `unsafe` is forbidden. Every crate MUST inherit the workspace lints.
- Dependency versions MUST be declared in `[workspace.dependencies]`.
- The code MUST build with the `rust-version` in `Cargo.toml`.
- Input from outside the process MUST NOT be able to cause a panic.
- Errors SHOULD be typed (`thiserror`) where callers act on them, and `anyhow`
  where they are only reported.
- Blocking work MUST NOT run on async worker threads.
- Prefer the simplest code that works. Do not add abstractions or options for
  needs that do not exist yet.

## 6. Testing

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

## 7. Definition of done

All of these MUST pass:

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

`README.md` MUST be updated when behavior, the protocol or the layout changes.

## Changing this file

Only change the constitution when the user asks for that change.
