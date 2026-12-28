//! `ScannerModule` against a fake helper runner. No process is started.

mod scan;

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex as StdMutex,
        atomic::{AtomicBool, Ordering},
    },
};

use async_trait::async_trait;
use serde_json::{Value, json};

use super::{
    GARBAGE, Helper, NOT_INSTALLED, NOT_SUPPORTED, STOPPED, ScannerModule, TIMED_OUT,
    TWAIN_MISSING,
    runner::{HelperError, Runner},
};
use crate::wire::{ErrorCode, Request, Response};
use finn_kernel::{CallError, Module};

const DIR: &str = "/secret/helpers";

fn path(bits: u8) -> PathBuf {
    PathBuf::from(format!("{DIR}/helper-{bits}"))
}

/// What the fake helper does for one request.
#[derive(Debug, Clone)]
enum Answer {
    Respond(Response),
    Fail(HelperError),
    /// Never answers, like a hung driver.
    Hang,
}

fn sources(names: &[&str]) -> Answer {
    Answer::Respond(Response::Sources(
        names.iter().map(|&name| name.to_owned()).collect(),
    ))
}

fn error(code: ErrorCode) -> Answer {
    Answer::Respond(Response::Error(code))
}

/// Sets `killed` when a hanging helper's future is dropped, which is when
/// `kill_on_drop` stops the real process.
#[derive(Debug)]
struct KillOnDrop(Arc<AtomicBool>);

impl Drop for KillOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

#[derive(Debug, Default)]
struct FakeRunner {
    /// By helper path and op. Anything missing is a helper that is not installed.
    answers: StdMutex<HashMap<(PathBuf, &'static str), Answer>>,
    calls: StdMutex<Vec<(PathBuf, Request)>>,
    killed: Arc<AtomicBool>,
}

impl FakeRunner {
    fn answer(&self, bits: u8, op: &'static str, answer: Answer) -> &Self {
        self.answers
            .lock()
            .unwrap()
            .insert((path(bits), op), answer);
        self
    }

    fn calls(&self) -> Vec<(PathBuf, Request)> {
        self.calls.lock().unwrap().clone()
    }

    fn scans(&self) -> usize {
        self.calls()
            .iter()
            .filter(|(_, request)| matches!(request, Request::Scan { .. }))
            .count()
    }

    fn killed(&self) -> bool {
        self.killed.load(Ordering::SeqCst)
    }
}

#[async_trait]
impl Runner for FakeRunner {
    async fn run(&self, path: &Path, request: &Request) -> Result<Response, HelperError> {
        self.calls
            .lock()
            .unwrap()
            .push((path.to_path_buf(), request.clone()));
        let op = match request {
            Request::List => "list",
            Request::Scan { .. } => "scan",
        };
        let answer = self
            .answers
            .lock()
            .unwrap()
            .get(&(path.to_path_buf(), op))
            .cloned();
        match answer {
            Some(Answer::Respond(response)) => Ok(response),
            Some(Answer::Fail(error)) => Err(error),
            Some(Answer::Hang) => {
                let _guard = KillOnDrop(Arc::clone(&self.killed));
                std::future::pending::<()>().await;
                Err(HelperError::Stopped)
            }
            None => Err(HelperError::NotInstalled),
        }
    }
}

/// A module with a 64-bit and a 32-bit helper, as on Windows.
fn module(runner: &Arc<FakeRunner>) -> ScannerModule {
    let helpers = [64, 32]
        .into_iter()
        .map(|bits| Helper {
            bits,
            path: Some(path(bits)),
        })
        .collect();
    ScannerModule::with_runner(helpers, Arc::<FakeRunner>::clone(runner))
}

fn fake() -> Arc<FakeRunner> {
    Arc::new(FakeRunner::default())
}

async fn list(module: &ScannerModule) -> Result<Value, CallError> {
    module.handle("list", Value::Null).await
}

fn failure(result: Result<Value, CallError>) -> String {
    match result {
        Err(CallError::Failed(message)) => message,
        other => panic!("expected a failure, got {other:?}"),
    }
}

#[test]
fn the_capability_tells_the_user_a_site_can_scan_documents() {
    let capability = ScannerModule::new(DIR).capability();
    assert_eq!(capability.name, "scanner");
    assert!(capability.description.contains("Scan documents"));
}

#[test]
fn helpers_live_in_the_helper_directory() {
    let dir = std::env::temp_dir();
    let module = ScannerModule::new(&dir);
    #[cfg(not(any(windows, target_os = "macos")))]
    assert!(module.helpers.is_empty());
    for helper in &module.helpers {
        let file = helper.path.as_ref().unwrap();
        assert_eq!(file.parent(), Some(dir.as_path()));
        assert!(
            file.file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .starts_with("finn-scanner-helper")
        );
    }
    #[cfg(target_os = "macos")]
    assert_eq!(
        module.helpers.iter().map(|h| h.bits).collect::<Vec<_>>(),
        [64]
    );
    #[cfg(windows)]
    assert_eq!(
        module.helpers.iter().map(|h| h.bits).collect::<Vec<_>>(),
        [64, 32]
    );
}

#[tokio::test]
async fn an_unknown_helper_directory_means_the_helper_is_missing() {
    let module = ScannerModule::new("");
    assert!(module.helpers.iter().all(|helper| helper.path.is_none()));
    #[cfg(any(windows, target_os = "macos"))]
    assert_eq!(failure(list(&module).await), NOT_INSTALLED);
}

#[tokio::test]
async fn without_helpers_scanning_is_not_supported_and_nothing_runs() {
    let runner = fake();
    let module = ScannerModule::with_runner(Vec::new(), Arc::<FakeRunner>::clone(&runner));
    assert_eq!(failure(list(&module).await), NOT_SUPPORTED);
    let scan = module.handle("scan", json!({"source": "64:A"})).await;
    assert_eq!(failure(scan), NOT_SUPPORTED);
    assert!(runner.calls().is_empty());
}

#[tokio::test]
async fn unknown_methods_are_rejected() {
    let result = module(&fake()).handle("delete", Value::Null).await;
    assert!(matches!(result, Err(CallError::UnknownMethod)));
}

#[tokio::test]
async fn list_merges_both_helpers_with_bitness_in_the_id() {
    let runner = fake();
    runner
        .answer(64, "list", sources(&["Scanner A", "Scanner B"]))
        .answer(32, "list", sources(&["Scanner A"]));
    let result = list(&module(&runner)).await.unwrap();
    assert_eq!(
        result,
        json!([
            {"id": "64:Scanner A", "name": "Scanner A", "bits": 64},
            {"id": "64:Scanner B", "name": "Scanner B", "bits": 64},
            {"id": "32:Scanner A", "name": "Scanner A", "bits": 32},
        ])
    );
    let requests: Vec<_> = runner.calls().into_iter().map(|(_, r)| r).collect();
    assert_eq!(requests, [Request::List, Request::List]);
}

#[tokio::test]
async fn list_with_no_sources_is_an_empty_list() {
    let runner = fake();
    runner
        .answer(64, "list", sources(&[]))
        .answer(32, "list", sources(&[]));
    assert_eq!(list(&module(&runner)).await.unwrap(), json!([]));
}

#[tokio::test]
async fn a_missing_helper_is_skipped_while_another_answers() {
    let runner = fake();
    runner.answer(32, "list", sources(&["Old Scanner"]));
    let result = list(&module(&runner)).await.unwrap();
    assert_eq!(
        result,
        json!([{"id": "32:Old Scanner", "name": "Old Scanner", "bits": 32}])
    );
}

#[tokio::test]
async fn list_fails_when_no_helper_is_installed() {
    assert_eq!(failure(list(&module(&fake())).await), NOT_INSTALLED);
}

#[tokio::test]
async fn a_bitness_without_twain_is_skipped() {
    let runner = fake();
    runner
        .answer(64, "list", error(ErrorCode::TwainMissing))
        .answer(32, "list", sources(&["A"]));
    assert_eq!(
        list(&module(&runner))
            .await
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        1
    );

    let runner = fake();
    runner
        .answer(64, "list", error(ErrorCode::TwainMissing))
        .answer(32, "list", error(ErrorCode::TwainMissing));
    assert_eq!(failure(list(&module(&runner)).await), TWAIN_MISSING);
}

#[tokio::test]
async fn a_failing_helper_fails_the_list() {
    for (answer, message) in [
        (Answer::Fail(HelperError::Stopped), STOPPED),
        (Answer::Fail(HelperError::Garbage), GARBAGE),
        (
            Answer::Respond(Response::Image(crate::wire::ScannedImage {
                png: String::new(),
                width: 1,
                height: 1,
            })),
            GARBAGE,
        ),
    ] {
        let runner = fake();
        runner
            .answer(64, "list", sources(&["A"]))
            .answer(32, "list", answer);
        assert_eq!(failure(list(&module(&runner)).await), message);
    }
}

#[tokio::test(start_paused = true)]
async fn a_hanging_list_times_out_and_the_helper_is_killed() {
    let runner = fake();
    runner.answer(64, "list", Answer::Hang);
    let started = tokio::time::Instant::now();
    assert_eq!(failure(list(&module(&runner)).await), TIMED_OUT);
    assert_eq!(started.elapsed(), super::LIST_TIMEOUT);
    assert!(runner.killed());
}
