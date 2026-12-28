//! `finn-scanner-helper`: the process that loads TWAIN, so a crashing or
//! hanging driver cannot take FINN down.
//!
//! It reads one JSON request from stdin, carries it out on the main thread
//! (which the macOS run loop and the Windows message pump need), writes one
//! JSON line to stdout and exits with code 0, whether the request succeeded or
//! not. Logs go to stderr; stdout carries nothing but the response.

use std::io::{self, Write};

use finn_scanner::{Request, Response};

fn main() {
    tracing_subscriber::fmt()
        .with_writer(io::stderr)
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let response = match Request::read(io::stdin().lock()) {
        Ok(request) => finn_scanner::handle(&request),
        Err(code) => {
            tracing::warn!("the request is not one the helper knows");
            Response::Error(code)
        }
    };
    let mut stdout = io::stdout().lock();
    if let Err(error) = stdout
        .write_all(response.to_line().as_bytes())
        .and_then(|()| stdout.flush())
    {
        tracing::error!(%error, "could not write the response");
    }
}
