//! [`ScannerModule`]: the FINN side of scanning. It runs helper processes and
//! never loads TWAIN itself.

mod runner;
#[cfg(test)]
mod tests;

use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use async_trait::async_trait;
use finn_kernel::{CallError, Capability, Module};
use serde_json::{Value, json};
use tokio::sync::Mutex;

use self::runner::{HelperError, ProcessRunner, Runner};
use crate::wire::{ErrorCode, Request, Response};

const LIST_TIMEOUT: Duration = Duration::from_secs(30);
const SCAN_TIMEOUT: Duration = Duration::from_secs(5 * 60);

// Every message a website can see. They are fixed so they never carry paths,
// operating system errors or driver text.
const NOT_SUPPORTED: &str = "scanning is not supported on this system";
const NOT_INSTALLED: &str = "the scanner helper is not installed";
const NOT_STARTED: &str = "the scanner helper could not be started";
const STOPPED: &str = "the scanner driver stopped unexpectedly";
const GARBAGE: &str = "the scanner helper sent an invalid response";
const TIMED_OUT: &str = "the scanner did not respond in time";
const IN_PROGRESS: &str = "a scan is already in progress";
const TWAIN_MISSING: &str = "TWAIN is not installed on this computer";
const NO_SCANNERS: &str = "no scanners found";
const UNKNOWN_SCANNER: &str = "unknown scanner";
const CANCELLED: &str = "the scan was cancelled";
const UI_REFUSED: &str = "the scanner could not show its window";
const UNSUPPORTED_IMAGE: &str = "the scanner produced an image FINN cannot read";
const DRIVER_ERROR: &str = "the scanner driver reported an error";

/// The helper binaries for this platform, by bitness and file name.
#[cfg(target_os = "macos")]
const HELPERS: &[(u8, &str)] = &[(64, "finn-scanner-helper")];
#[cfg(windows)]
const HELPERS: &[(u8, &str)] = &[
    (64, "finn-scanner-helper-64.exe"),
    (32, "finn-scanner-helper-32.exe"),
];
#[cfg(not(any(windows, target_os = "macos")))]
const HELPERS: &[(u8, &str)] = &[];

/// One helper binary. `path` is `None` when FINN does not know where its
/// helpers are.
#[derive(Debug, Clone)]
struct Helper {
    bits: u8,
    path: Option<PathBuf>,
}

/// A source as `scanner.list` returns it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Source {
    bits: u8,
    name: String,
}

impl Source {
    fn id(&self) -> String {
        format!("{}:{}", self.bits, self.name)
    }

    fn to_json(&self) -> Value {
        json!({ "id": self.id(), "name": self.name, "bits": self.bits })
    }
}

/// Lets websites scan one image through the TWAIN sources on this computer.
#[derive(Debug)]
pub struct ScannerModule {
    helpers: Vec<Helper>,
    runner: Arc<dyn Runner>,
    /// Held for the whole of a scan, so only one runs at a time.
    scanning: Mutex<()>,
}

impl ScannerModule {
    /// Looks for the helper binaries in `helper_dir`: `finn-scanner-helper`
    /// on macOS, `finn-scanner-helper-64.exe` and `finn-scanner-helper-32.exe`
    /// on Windows. A directory that is not absolute (for example an empty
    /// one, when FINN cannot find its own) is never searched, so the helpers
    /// count as not installed.
    pub fn new(helper_dir: impl AsRef<Path>) -> Self {
        let dir = helper_dir.as_ref();
        let helpers = HELPERS
            .iter()
            .map(|&(bits, file)| Helper {
                bits,
                path: dir.is_absolute().then(|| dir.join(file)),
            })
            .collect();
        Self::with_runner(helpers, Arc::new(ProcessRunner))
    }

    fn with_runner(helpers: Vec<Helper>, runner: Arc<dyn Runner>) -> Self {
        Self {
            helpers,
            runner,
            scanning: Mutex::new(()),
        }
    }

    async fn run(
        &self,
        helper: &Helper,
        request: &Request,
        limit: Duration,
    ) -> Result<Response, HelperError> {
        let Some(path) = &helper.path else {
            return Err(HelperError::NotInstalled);
        };
        // Dropping the runner's future on timeout kills the helper.
        tokio::time::timeout(limit, self.runner.run(path, request))
            .await
            .unwrap_or(Err(HelperError::TimedOut))
    }

    /// Asks every helper for its sources. Helpers that are not installed, or
    /// whose bitness has no TWAIN, are skipped as long as one other answers.
    async fn sources(&self) -> Result<Vec<Source>, CallError> {
        if self.helpers.is_empty() {
            return Err(failed(NOT_SUPPORTED));
        }
        let mut sources = Vec::new();
        let mut answered = false;
        let mut twain_missing = false;
        for helper in &self.helpers {
            match self.run(helper, &Request::List, LIST_TIMEOUT).await {
                Ok(Response::Sources(names)) => {
                    answered = true;
                    sources.extend(names.into_iter().map(|name| Source {
                        bits: helper.bits,
                        name,
                    }));
                }
                Ok(Response::Error(ErrorCode::TwainMissing)) => twain_missing = true,
                Ok(Response::Error(code)) => return Err(code_error(code)),
                Ok(Response::Image(_)) => return Err(failed(GARBAGE)),
                Err(HelperError::NotInstalled) => {}
                Err(error) => return Err(helper_error(error)),
            }
        }
        match (answered, twain_missing) {
            (true, _) => Ok(sources),
            (false, true) => Err(failed(TWAIN_MISSING)),
            (false, false) => Err(failed(NOT_INSTALLED)),
        }
    }

    async fn list(&self) -> Result<Value, CallError> {
        let sources = self.sources().await?;
        Ok(Value::Array(sources.iter().map(Source::to_json).collect()))
    }

    async fn scan(&self, params: &Value) -> Result<Value, CallError> {
        let id = params
            .get("source")
            .and_then(Value::as_str)
            .ok_or_else(|| CallError::InvalidParams("`source` must be a string".to_owned()))?;
        if self.helpers.is_empty() {
            return Err(failed(NOT_SUPPORTED));
        }
        let Ok(_scanning) = self.scanning.try_lock() else {
            return Err(failed(IN_PROGRESS));
        };

        // Only a source a fresh list returns is scanned, and only its name
        // reaches the helper, as JSON on stdin.
        let sources = self.sources().await?;
        if sources.is_empty() {
            return Err(failed(NO_SCANNERS));
        }
        let source = sources
            .into_iter()
            .find(|source| source.id() == id)
            .ok_or_else(|| failed(UNKNOWN_SCANNER))?;
        let helper = self
            .helpers
            .iter()
            .find(|helper| helper.bits == source.bits)
            .ok_or_else(|| failed(UNKNOWN_SCANNER))?;

        let request = Request::Scan {
            source: source.name,
        };
        match self.run(helper, &request, SCAN_TIMEOUT).await {
            Ok(Response::Image(image)) => Ok(json!({
                "png": image.png,
                "width": image.width,
                "height": image.height,
            })),
            Ok(Response::Error(code)) => Err(code_error(code)),
            Ok(Response::Sources(_)) => Err(failed(GARBAGE)),
            Err(error) => Err(helper_error(error)),
        }
    }
}

#[async_trait]
impl Module for ScannerModule {
    fn capability(&self) -> Capability {
        Capability {
            name: "scanner",
            description: "Scan documents with scanners connected to this computer",
        }
    }

    async fn handle(&self, method: &str, params: Value) -> Result<Value, CallError> {
        match method {
            "list" => self.list().await,
            "scan" => self.scan(&params).await,
            _ => Err(CallError::UnknownMethod),
        }
    }
}

fn failed(message: &str) -> CallError {
    CallError::Failed(message.to_owned())
}

fn helper_error(error: HelperError) -> CallError {
    failed(match error {
        HelperError::NotInstalled => NOT_INSTALLED,
        HelperError::NotStarted => NOT_STARTED,
        HelperError::Stopped => STOPPED,
        HelperError::Garbage => GARBAGE,
        HelperError::TimedOut => TIMED_OUT,
    })
}

fn code_error(code: ErrorCode) -> CallError {
    failed(match code {
        ErrorCode::NotSupported => NOT_SUPPORTED,
        ErrorCode::TwainMissing => TWAIN_MISSING,
        ErrorCode::NoSources => NO_SCANNERS,
        ErrorCode::UnknownSource => UNKNOWN_SCANNER,
        ErrorCode::Cancelled => CANCELLED,
        ErrorCode::UiRefused => UI_REFUSED,
        ErrorCode::UnsupportedImage => UNSUPPORTED_IMAGE,
        ErrorCode::DriverError => DRIVER_ERROR,
    })
}
