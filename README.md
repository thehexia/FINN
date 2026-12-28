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

One binary, split into crates so the compiler enforces module boundaries.

```
crates/
  app/                  binary: wires modules together, shows dialogs
  kernel/               shared contracts: Module, Authorizer, Origin
  modules/
    gateway/            WebSocket server, protocol and routing
    permissions/        consent decisions and their storage
    system/             example feature: system.ping, system.info
```

Modules depend on `kernel` and never on each other; `crates/app/tests/architecture.rs`
fails if one does. They meet only in `crates/app/src/main.rs`.

### Add a feature module

1. Copy `crates/modules/system`, rename the package, and implement `Module`.
2. Add it to `[workspace.dependencies]` and to `crates/app/Cargo.toml`.
3. Register it in `crates/app/src/main.rs`.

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
