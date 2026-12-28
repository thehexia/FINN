//! Running one helper process for one request.

use std::{path::Path, process::Stdio};

use async_trait::async_trait;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    process::Command,
};

use crate::wire::{Request, Response};

/// The most bytes of output FINN reads from a helper. A scanned page as a
/// base64 PNG is far smaller.
const MAX_OUTPUT_BYTES: u64 = 512 * 1024 * 1024;

/// Why a helper gave no usable response.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HelperError {
    /// The helper file does not exist.
    NotInstalled,
    /// The helper exists but could not be started.
    NotStarted,
    /// The helper exited by a signal or with a non-zero status, or wrote no
    /// response.
    Stopped,
    /// The helper's response is not one FINN understands.
    Garbage,
    /// The helper did not finish in time and was killed.
    TimedOut,
}

/// Runs a helper. A trait so unit tests can replace the process with a fake.
#[async_trait]
pub(crate) trait Runner: Send + Sync + std::fmt::Debug {
    /// Runs the helper at `path` with `request`. Dropping the future must stop
    /// the helper.
    async fn run(&self, path: &Path, request: &Request) -> Result<Response, HelperError>;
}

/// Runs the real helper binary as a child process.
#[derive(Debug)]
pub(crate) struct ProcessRunner;

#[async_trait]
impl Runner for ProcessRunner {
    async fn run(&self, path: &Path, request: &Request) -> Result<Response, HelperError> {
        let mut child = Command::new(path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .kill_on_drop(true)
            .spawn()
            .map_err(|error| {
                tracing::warn!(%error, "could not start the scanner helper");
                if error.kind() == std::io::ErrorKind::NotFound {
                    HelperError::NotInstalled
                } else {
                    HelperError::NotStarted
                }
            })?;

        let line = serde_json::to_string(request).map_err(|_| HelperError::Garbage)? + "\n";
        if let Some(mut stdin) = child.stdin.take() {
            // A helper that died early shows up below as having stopped.
            if let Err(error) = stdin.write_all(line.as_bytes()).await {
                tracing::warn!(%error, "could not send the request to the scanner helper");
            }
        }

        let mut output = Vec::new();
        if let Some(stdout) = child.stdout.take() {
            stdout
                .take(MAX_OUTPUT_BYTES + 1)
                .read_to_end(&mut output)
                .await
                .map_err(|_| HelperError::Stopped)?;
        }
        if u64::try_from(output.len()).unwrap_or(u64::MAX) > MAX_OUTPUT_BYTES {
            tracing::warn!("the scanner helper wrote too much output");
            return Err(HelperError::Garbage);
        }
        let status = child.wait().await.map_err(|_| HelperError::Stopped)?;
        if !status.success() {
            tracing::warn!(%status, "the scanner helper stopped unexpectedly");
        }
        parse_output(status.success(), &output)
    }
}

/// Reads the helper's response: the last non-empty line of its stdout. A
/// driver may print to stdout too, but the helper always writes its response
/// last.
pub(crate) fn parse_output(exited_cleanly: bool, stdout: &[u8]) -> Result<Response, HelperError> {
    if !exited_cleanly {
        return Err(HelperError::Stopped);
    }
    let line = stdout
        .split(|&byte| byte == b'\n')
        .rfind(|line| !line.trim_ascii().is_empty())
        .ok_or(HelperError::Stopped)?;
    serde_json::from_slice(line).map_err(|_| {
        tracing::warn!("the scanner helper sent an invalid response");
        HelperError::Garbage
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::{ErrorCode, ScannedImage};

    #[test]
    fn the_last_line_is_the_response() {
        let output = b"driver chatter\n{\"sources\":[\"A\"]}\n\n";
        assert_eq!(
            parse_output(true, output),
            Ok(Response::Sources(vec!["A".to_owned()]))
        );
        assert_eq!(
            parse_output(
                true,
                b"{\"image\":{\"png\":\"iVBO\",\"width\":1,\"height\":2}}"
            ),
            Ok(Response::Image(ScannedImage {
                png: "iVBO".to_owned(),
                width: 1,
                height: 2
            }))
        );
        assert_eq!(
            parse_output(true, b"{\"error\":\"cancelled\"}\n"),
            Ok(Response::Error(ErrorCode::Cancelled))
        );
    }

    #[test]
    fn an_unclean_exit_or_no_output_means_the_helper_stopped() {
        assert_eq!(
            parse_output(false, b"{\"sources\":[]}\n"),
            Err(HelperError::Stopped)
        );
        assert_eq!(parse_output(true, b""), Err(HelperError::Stopped));
        assert_eq!(parse_output(true, b"\n  \n"), Err(HelperError::Stopped));
    }

    #[test]
    fn garbage_output_is_rejected() {
        for output in [
            &b"hello"[..],
            b"{\"sources\":[1]}",
            b"{\"error\":\"crashed\"}",
            b"{\"image\":{\"png\":\"x\",\"width\":-1,\"height\":2}}",
            b"[\"sources\"]",
            b"\xff\xfe",
            b"{\"sources\":[]}\ntrailing",
        ] {
            assert_eq!(parse_output(true, output), Err(HelperError::Garbage));
        }
    }
}
