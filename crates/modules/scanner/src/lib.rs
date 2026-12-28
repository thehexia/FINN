//! The `scanner` module: scanning through TWAIN.
//!
//! TWAIN drivers are third-party code that can crash or hang, so FINN never
//! loads them. The `finn-scanner-helper` binary does, one request per process:
//! it reads a [`Request`] on stdin and writes one [`Response`] line to stdout
//! (see [`wire`]). Logs go to stderr. [`ScannerModule`] is FINN's side: it
//! runs the helpers and answers `scanner.list` and `scanner.scan`.

// Only `session` uses `convert`. It needs no `expect(dead_code)` of its own:
// rustc counts what an item under `expect(dead_code)` uses as live, so the
// attribute on `session` covers it, and another one here would be unfulfilled.
mod convert;
mod module;
#[cfg(any(windows, target_os = "macos"))]
mod real;
#[cfg_attr(
    not(any(windows, target_os = "macos", test)),
    expect(dead_code, reason = "only Windows and macOS have TWAIN")
)]
mod session;
pub mod wire;

pub use module::ScannerModule;
pub use wire::{ErrorCode, Request, Response, ScannedImage};

/// Carries out `request` with the installed TWAIN. This loads drivers, so
/// only the helper process may call it, on its main thread.
pub fn handle(request: &Request) -> Response {
    #[cfg(any(windows, target_os = "macos"))]
    match request {
        Request::List => session::list(&mut real::RealTwain),
        Request::Scan { source } => session::scan(&mut real::RealTwain, source),
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let (Request::List | Request::Scan { .. }) = request;
        Response::Error(ErrorCode::NotSupported)
    }
}

#[cfg(test)]
mod tests {
    #[cfg(not(any(windows, target_os = "macos")))]
    #[test]
    fn other_platforms_are_not_supported() {
        use super::*;
        for request in [
            Request::List,
            Request::Scan {
                source: "Scanner".to_owned(),
            },
        ] {
            assert_eq!(handle(&request), Response::Error(ErrorCode::NotSupported));
        }
    }
}
