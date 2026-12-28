# FINN

A desktop app that websites can talk to over a local WebSocket, once the user allows it.

## Run it

```sh
cargo run                                               # the desktop app
python3 -m http.server 8000 -b 127.0.0.1 -d examples/browser   # a test page
```

Open <http://localhost:8000> and click a button. FINN shows a native dialog asking
whether to allow the site.

| Variable        | Default                    | Purpose                         |
| --------------- | -------------------------- | ------------------------------- |
| `FINN_PORT`     | `7346`                     | Port to listen on               |
| `FINN_DATA_DIR` | `FINN` in the OS data dir  | Where `permissions.json` lives  |
| `RUST_LOG`      | `info`                     | Log filter                      |

## Structure

The rules for changing this code are in [CONSTITUTION.md](CONSTITUTION.md).

One binary, split into crates so the compiler enforces module boundaries.

```
.factory/               software factory: builds a proposal unattended
crates/
  app/                  binary: wires modules together, shows dialogs
  kernel/               shared contracts: Module, Authorizer, Origin
  lint/                 architecture checks run on every build
  twain-sys/            (planned) TWAIN bindings, the only place `unsafe` is allowed
  modules/
    gateway/            WebSocket server, protocol and routing
    permissions/        consent decisions and their storage
    system/             example feature: system.ping, system.info
testing/
  virtual-scanner/      virtual TWAIN driver for scan checks (C++/Qt, not part of FINN)
```

Modules depend on `kernel` and never on each other. They meet only in
`crates/app/src/main.rs`.

## Lint rules

`cargo build` and `cargo run` fail if a rule is broken.

| Rules                                                        | Defined in                                  |
| ------------------------------------------------------------ | ------------------------------------------- |
| Compiler and Clippy lints                                    | `Cargo.toml` (`[workspace.lints]`)          |
| Banned functions, size and complexity limits                 | `clippy.toml`                               |
| Module boundaries, manifests, loopback only, 400-line files  | `crates/lint`, run by `crates/kernel/build.rs` |
| Formatting                                                   | `rustfmt.toml`, checked by the same script  |

`.cargo/config.toml` makes every build run Clippy, so the `clippy` and `rustfmt`
components must be installed. Test code is only linted by
`cargo clippy --all-targets`. To silence a lint, use
`#[expect(lint, reason = "...")]`; `#[allow]` is itself an error.

### Add a feature module

1. Copy `crates/modules/system`, rename the package, and implement `Module`.
2. Add it to `[workspace.dependencies]` and to `crates/app/Cargo.toml`.
3. Register it in `crates/app/src/main.rs`.

## Checking the Windows builds

`./scripts/check-windows.sh` lints the 32-bit and 64-bit Windows builds from any OS. It
compiles nothing runnable. It needs rustup:

```sh
brew install rustup   # macOS; see https://rustup.rs elsewhere
rustup toolchain install 1.88.0 --profile minimal -c clippy -c rustfmt \
  -t x86_64-pc-windows-msvc -t i686-pc-windows-msvc
```

Homebrew does not put `rustup` on `PATH`; the script finds it anyway, but to run the install
command use `$(brew --prefix rustup)/bin/rustup`.

## Virtual scanner

`testing/virtual-scanner` is a TWAIN driver that "scans" a fixed test page, so scanning
can be checked without a scanner. It is a test tool and is not shipped with FINN. It
comes from the TWAIN Working Group's
[sample data source](https://github.com/twain/twain-samples) (commit `18352fe`, BSD
license), trimmed and ported to macOS with Qt 6 in place of FreeImage.

It needs Xcode and Qt (`brew install qt`):

```sh
./scripts/build-virtual-scanner.sh           # build into target/virtual-scanner
./scripts/build-virtual-scanner.sh install   # also install it; asks for your password
```

Installed, it appears as "FINN Virtual Scanner" in every app that uses TWAIN. To remove
it, delete `/Library/Image Capture/TWAIN Data Sources/FinnVirtualScanner.ds`. The
Windows and Linux builds of the sample were not carried over.

## Software factory

The factory takes a written proposal and loops over building, checking and reviewing until it is
done. It needs Python 3.11+ and a signed-in Claude Code. In Claude Code, use:

| Skill                           | Purpose                                                   |
| ------------------------------- | --------------------------------------------------------- |
| `/hotnready-run <file or idea>` | Plan the work, ask you to approve the plan, then build it |
| `/hotnready-status`             | Show progress, and what was decided and why               |
| `/hotnready-resume`             | Approve, unstick or continue a run                        |

They call `.factory/hotnready`, which also works on its own (see `--help`).

It starts from the last commit and works on its own `factory/<run>` branch, which you review and
merge. It is not a sandbox: it runs commands as you. Do not edit `.factory/` or the
`hotnready-*` skills by hand; they are copies from the hotnready project.

## Protocol

JSON text frames on `ws://127.0.0.1:7346/ws`:

```
> {"id": 1, "method": "system.ping", "params": null}
< {"id": 1, "result": "pong"}
< {"id": 1, "error": {"code": "permission_denied", "message": "..."}}
```

Error codes: `invalid_request`, `unknown_method`, `invalid_params`, `permission_denied`, `failed`.

## Permissions

- Consent is per site and per module, asked on the first call. Sites can connect
  without consent, but no module code runs until the user allows it.
- Approvals are saved. Denials last until FINN restarts. To revoke an approval,
  quit FINN and edit or delete `permissions.json`.
- Only `https` sites and `http` on localhost can connect.
- The site's identity comes from the `Origin` header, which web pages cannot forge
  but other programs on the same computer can. This protects against websites, not
  local malware.
