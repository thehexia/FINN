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
  twain-sys/            TWAIN bindings, the only crate where `unsafe` is allowed
  modules/
    gateway/            WebSocket server, protocol and routing
    permissions/        consent decisions and their storage
    scanner/            TWAIN scanning and its helper process, finn-scanner-helper
    system/             example feature: system.ping, system.info
```

Modules depend on `kernel` and never on each other. They meet only in
`crates/app/src/main.rs`.

`twain-sys` wraps the TWAIN calls a scan needs behind a safe interface and decides
nothing itself. It loads the TWAIN manager at run time (`TWAINDSM.dll`, or
`twain_32.dll` on 32-bit Windows; Apple's `TWAIN.framework` on macOS), so nothing links
against TWAIN at build time; on Linux every call returns an "unsupported" error. Only
the `scanner` module may depend on it, and loading drivers must happen in a helper
process. Its tests check the struct layouts against twain.h (Windows) and Apple's
`TWAIN.h` (macOS) at compile time, so `./scripts/check-windows.sh` verifies the Windows
layouts too; they never load TWAIN or a driver.

### Scanner helper

TWAIN drivers can crash or hang, so FINN never loads them itself. The `scanner` crate
builds a second binary, `finn-scanner-helper`, that handles one request per process on
its main thread: it reads one JSON request from stdin, writes exactly one JSON line to
stdout and exits with code 0, whether the request succeeded or not. Logs go to stderr.

```text
{"op":"list"}                      -> {"sources":["Scanner A","Scanner B"]}
{"op":"scan","source":"Scanner A"} -> {"image":{"png":"<base64>","width":850,"height":1100}}
anything that fails                -> {"error":"<code>"}
```

`list` returns the product names of the installed sources, without duplicates; no
sources is an empty list. `scan` takes a name exactly as `list` returned it, opens the
driver's own scan window every time and returns the first page as a PNG. Black and
white, 8 and 16-bit gray, and 24 and 48-bit RGB images are converted; other formats are
refused. The helper waits as long as the scan window is open; the caller decides when to
give up and stop it.

Error codes form a closed set and never carry driver text, OS errors or paths:
`not_supported` (no TWAIN on this platform, always the answer on Linux, or a malformed
request), `twain_missing`, `no_sources`, `unknown_source`, `cancelled`, `ui_refused`
(the driver would not show its window; FINN never scans without it),
`unsupported_image` and `driver_error`.

Build the helper for each platform and bitness:

```sh
cargo build --release --bin finn-scanner-helper                                  # macOS (64-bit)
cargo build --release --bin finn-scanner-helper --target x86_64-pc-windows-msvc  # Windows 64-bit
cargo build --release --bin finn-scanner-helper --target i686-pc-windows-msvc    # Windows 32-bit
```

A 32-bit helper reaches 32-bit Windows drivers and a 64-bit helper reaches 64-bit ones.
To try a helper by hand (this loads the installed drivers):
`echo '{"op":"list"}' | target/release/finn-scanner-helper`.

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
- On macOS and Windows the dialog defaults to "Don't Allow", so pressing Return
  denies. Only clicking "Allow" grants access; closing the dialog is a denial.
  Linux still shows a Yes/No dialog. On Windows the custom buttons need Common
  Controls v6, which `crates/app/build.rs` enables by embedding an application
  manifest in `finn.exe`. The tests cannot open a real dialog, so after
  changing the dialog or updating `rfd`, check it by hand on Windows: run the
  example (`examples/`) and, with a fresh `permissions.json`, confirm that
  pressing Return, pressing Escape and clicking the close box each deny, and
  that only clicking "Allow" grants access.
- Approvals are saved. Denials last until FINN restarts. To revoke an approval,
  quit FINN and edit or delete `permissions.json`.
- Only `https` sites and `http` on localhost can connect.
- The site's identity comes from the `Origin` header, which web pages cannot forge
  but other programs on the same computer can. This protects against websites, not
  local malware.
