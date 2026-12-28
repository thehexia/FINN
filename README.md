# FINN

A desktop app that websites can talk to over a local WebSocket, once the user allows it.

## Run it

```sh
cargo run --bin finn                                    # the desktop app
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
    scanner/            scanner.list, scanner.scan and their helper process
      src/module/       ScannerModule: runs the helpers, never loads TWAIN
      src/main.rs       finn-scanner-helper: the only process that loads drivers
      src/session/      TWAIN session logic, tested against a fake TWAIN
      src/convert/      raw image to PNG
      src/wire.rs       requests and responses between FINN and the helper
    system/             example feature: system.ping, system.info
examples/browser/       test page for system.* and scanner.*
testing/
  virtual-scanner/      virtual TWAIN driver for scan checks (C++/Qt, not part of FINN)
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

### Building the helpers

FINN looks for the helpers **in the directory of its own executable** (`finn` or
`finn.exe`) and nowhere else:

| Platform | Helper files                                                          |
| -------- | --------------------------------------------------------------------- |
| macOS    | `finn-scanner-helper` (64-bit; Apple's TWAIN.framework is 64-bit only) |
| Windows  | `finn-scanner-helper-64.exe` and `finn-scanner-helper-32.exe`          |
| Linux    | none: `scanner.list` and `scanner.scan` return "scanning is not supported on this system" |

macOS: `cargo build` already puts `finn-scanner-helper` next to `finn` in
`target/debug` (or `target/release`):

```sh
cargo build --release --bin finn --bin finn-scanner-helper
```

Windows: build the helper once per bitness, then copy it next to `finn.exe` under the name
FINN expects. A 64-bit helper reaches 64-bit drivers and a 32-bit helper reaches 32-bit
ones, so one running FINN can use both.

```sh
cargo build --release --bin finn
cargo build --release --target x86_64-pc-windows-msvc --bin finn-scanner-helper
cargo build --release --target i686-pc-windows-msvc --bin finn-scanner-helper
copy target\x86_64-pc-windows-msvc\release\finn-scanner-helper.exe target\release\finn-scanner-helper-64.exe
copy target\i686-pc-windows-msvc\release\finn-scanner-helper.exe target\release\finn-scanner-helper-32.exe
```

A missing helper is skipped while the other one is there; with neither, both methods
return "the scanner helper is not installed". To try a helper by hand (this loads the
installed drivers): `echo '{"op":"list"}' | target/release/finn-scanner-helper`.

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

## Checking that scanning works

`./scripts/check-scan.sh` (macOS) lists and scans with the real app, helper and TWAIN, using
FINN's virtual TWAIN driver, which must be installed. Nobody has to click: the test approves
its own made-up site, and `FINN_SCAN_HIDE_WINDOW=1` hides the driver's window. That setting
exists only in debug builds. No real scanner is used.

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

### Methods

| Method          | Params                | Result                           |
| --------------- | --------------------- | -------------------------------- |
| `system.ping`   | none                  | `"pong"`                         |
| `system.info`   | none                  | `{"os", "arch", "version"}`      |
| `scanner.list`  | none (ignored)        | `[{"id", "name", "bits"}]`       |
| `scanner.scan`  | `{"source": "<id>"}`  | `{"png", "width", "height"}`     |

#### `scanner.list`

Returns the installed TWAIN sources. On Windows the 64-bit and 32-bit helpers are both
asked and their answers merged.

```
> {"id": 1, "method": "scanner.list", "params": null}
< {"id": 1, "result": [{"id": "64:Scanner A", "name": "Scanner A", "bits": 64},
                       {"id": "32:Old Scanner", "name": "Old Scanner", "bits": 32}]}
```

`id` is `<bits>:<name>`, `name` is the driver's product name and `bits` is 32 or 64.
With no scanners installed the result is an empty list, `[]`, not an error.

#### `scanner.scan`

Scans one image from a source `scanner.list` returned.

```
> {"id": 2, "method": "scanner.scan", "params": {"source": "64:Scanner A"}}
< {"id": 2, "result": {"png": "iVBORw0KGgo...", "width": 2550, "height": 3300}}
```

- The driver's own scan window always opens, so the person at the computer chooses what
  is scanned or cancels. There is no silent scan. The call waits up to 5 minutes.
- Only the first page is returned, even if the driver offers more.
- `png` is a base64 PNG (standard alphabet, padded); `width` and `height` are in pixels.
- The `source` is checked against a fresh list and must match an `id` exactly. Only the
  product name reaches the helper, as JSON on its stdin; the site's value is never a
  path, an argument or a command.
- One scan runs at a time. A second scan, from any site, fails at once.

A missing or non-string `source` is `invalid_params`. Every other failure is `failed`
with one of these fixed messages, which never contain paths, OS errors or driver text:

| Message                                           | When                                         |
| ------------------------------------------------- | -------------------------------------------- |
| `scanning is not supported on this system`        | Linux, or the helper has no TWAIN            |
| `the scanner helper is not installed`             | no helper file next to FINN                  |
| `the scanner helper could not be started`         | the helper exists but would not start        |
| `TWAIN is not installed on this computer`         | no TWAIN data source manager                 |
| `no scanners found`                               | `scanner.scan` with no sources installed     |
| `unknown scanner`                                 | `source` is not an `id` from `scanner.list`  |
| `a scan is already in progress`                   | another scan is running                      |
| `the scan was cancelled`                          | the user closed or cancelled the scan window |
| `the scanner could not show its window`           | the driver refused to show its window        |
| `the scanner produced an image FINN cannot read`  | an image format FINN cannot convert          |
| `the scanner driver reported an error`            | the driver or TWAIN failed                   |
| `the scanner driver stopped unexpectedly`         | the helper crashed or exited without answering |
| `the scanner helper sent an invalid response`     | the helper's output was not understood       |
| `the scanner did not respond in time`             | over 30 s for a list or 5 min for a scan; the helper is killed |

FINN keeps running in every case: drivers only ever run in a helper process.

### Manual scanner tests

Tests never load a driver or open a scan window, so check scanning by hand after
changing the scanner. Run FINN and the example page as in [Run it](#run-it), with the
helpers built as in [Building the helpers](#building-the-helpers), and allow the site when
FINN asks.

macOS, with a TWAIN driver installed under `/Library/Image Capture/TWAIN Data Sources`:

1. `cargo build --bin finn --bin finn-scanner-helper`, then `cargo run --bin finn`.
2. Click **scanner.list**: the driver appears as `64:<name>` with `bits` 64. With no
   driver installed the result is `[]` and the picker says "no scanners found".
3. Pick the source and click **scanner.scan**. The driver's window opens. Scan a page:
   the image and its size appear on the page.
4. Scan again and cancel in the driver's window: the page shows "the scan was cancelled".
5. Start a scan and, while its window is open, open the example page in a second tab and
   click **scanner.list**, pick the source and click **scanner.scan**: it fails at once
   with "a scan is already in progress". Finish the first scan; it still succeeds.

Windows, with a 64-bit and a 32-bit TWAIN source installed (for example a vendor's
drivers, or the TWAIN Working Group's sample sources):

1. Build `finn.exe` and both helpers and copy them as above, then run
   `target\release\finn.exe`.
2. Click **scanner.list**: both sources appear, one with `bits` 64 and one with `bits` 32,
   from the same running FINN.
3. Scan from the 64-bit source, then from the 32-bit one: each opens its own window and
   the image appears.
4. Repeat steps 4 and 5 of the macOS test: cancel, and a second scan from another tab.
5. Rename `finn-scanner-helper-32.exe` away: **scanner.list** shows only the 64-bit
   source. Rename both away: it fails with "the scanner helper is not installed".

## Permissions

Each module is its own capability, named in the consent dialog with what a site will be
able to do:

| Capability | The user is told                                          |
| ---------- | --------------------------------------------------------- |
| `system`   | See your operating system and the FINN version            |
| `scanner`  | Scan documents with scanners connected to this computer   |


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
