use std::sync::Arc;

use serde_json::{Value, json};

use super::{Answer, DIR, FakeRunner, error, failure, fake, module, path, sources};
use crate::{
    module::{
        CANCELLED, DRIVER_ERROR, GARBAGE, IN_PROGRESS, NO_SCANNERS, NOT_INSTALLED, NOT_STARTED,
        NOT_SUPPORTED, SCAN_TIMEOUT, STOPPED, ScannerModule, TIMED_OUT, TWAIN_MISSING, UI_REFUSED,
        UNKNOWN_SCANNER, UNSUPPORTED_IMAGE, runner::HelperError,
    },
    wire::{ErrorCode, Request, Response, ScannedImage},
};
use finn_kernel::{CallError, Module};

async fn scan(module: &ScannerModule, id: &str) -> Result<Value, CallError> {
    module.handle("scan", json!({ "source": id })).await
}

fn image() -> Answer {
    Answer::Respond(Response::Image(ScannedImage {
        png: "iVBORw0KGgo=".to_owned(),
        width: 850,
        height: 1100,
    }))
}

/// A runner with "Scanner A" on both bitnesses, answering scans with `answer`.
fn with_scanner(answer: Answer) -> Arc<FakeRunner> {
    let runner = fake();
    runner
        .answer(64, "list", sources(&["Scanner A"]))
        .answer(32, "list", sources(&["Scanner A"]))
        .answer(64, "scan", answer.clone())
        .answer(32, "scan", answer);
    runner
}

#[tokio::test]
async fn a_listed_source_is_scanned_by_the_helper_of_its_bitness() {
    let runner = with_scanner(image());
    let result = scan(&module(&runner), "32:Scanner A").await.unwrap();
    assert_eq!(
        result,
        json!({"png": "iVBORw0KGgo=", "width": 850, "height": 1100})
    );
    let calls = runner.calls();
    let last = calls.last().unwrap();
    assert_eq!(last.0, path(32));
    assert_eq!(
        last.1,
        Request::Scan {
            source: "Scanner A".to_owned()
        }
    );
    assert_eq!(runner.scans(), 1);
}

#[tokio::test]
async fn missing_or_non_string_source_is_invalid_params() {
    let runner = with_scanner(image());
    let module = module(&runner);
    for params in [
        Value::Null,
        json!({}),
        json!({"source": 64}),
        json!({"source": null}),
        json!(["64:Scanner A"]),
    ] {
        let result = module.handle("scan", params).await;
        assert!(
            matches!(result, Err(CallError::InvalidParams(_))),
            "{result:?}"
        );
    }
    assert!(runner.calls().is_empty());
}

#[tokio::test]
async fn scanning_with_no_sources_installed_fails_clearly() {
    let runner = fake();
    runner
        .answer(64, "list", sources(&[]))
        .answer(32, "list", sources(&[]));
    assert_eq!(failure(scan(&module(&runner), "64:A").await), NO_SCANNERS);
    assert_eq!(runner.scans(), 0);
}

#[tokio::test]
async fn an_identifier_not_in_a_fresh_list_is_rejected_without_scanning() {
    let runner = fake();
    runner
        .answer(32, "list", sources(&["Scanner A"]))
        .answer(32, "scan", image())
        .answer(64, "scan", image());
    let module = module(&runner);
    for id in [
        "64:Scanner A",
        "Scanner A",
        "32:Scanner",
        "32:scanner a",
        "32:Scanner A ",
        "32:/bin/sh",
        "../../etc/passwd",
        "",
    ] {
        assert_eq!(failure(scan(&module, id).await), UNKNOWN_SCANNER, "{id:?}");
    }
    assert_eq!(runner.scans(), 0);
}

#[tokio::test]
async fn a_failing_list_stops_the_scan() {
    let runner = with_scanner(image());
    runner.answer(32, "list", Answer::Fail(HelperError::Stopped));
    assert_eq!(
        failure(scan(&module(&runner), "64:Scanner A").await),
        STOPPED
    );
    assert_eq!(runner.scans(), 0);
}

#[tokio::test]
async fn helper_error_codes_become_fixed_messages() {
    for (code, message) in [
        (ErrorCode::NotSupported, NOT_SUPPORTED),
        (ErrorCode::TwainMissing, TWAIN_MISSING),
        (ErrorCode::NoSources, NO_SCANNERS),
        (ErrorCode::UnknownSource, UNKNOWN_SCANNER),
        (ErrorCode::Cancelled, CANCELLED),
        (ErrorCode::UiRefused, UI_REFUSED),
        (ErrorCode::UnsupportedImage, UNSUPPORTED_IMAGE),
        (ErrorCode::DriverError, DRIVER_ERROR),
    ] {
        let runner = with_scanner(error(code));
        assert_eq!(
            failure(scan(&module(&runner), "64:Scanner A").await),
            message
        );
    }
}

#[tokio::test]
async fn a_cancelled_scan_fails_clearly() {
    let runner = with_scanner(error(ErrorCode::Cancelled));
    assert_eq!(
        failure(scan(&module(&runner), "64:Scanner A").await),
        CANCELLED
    );
}

#[tokio::test]
async fn helper_failures_during_a_scan_become_fixed_messages() {
    for (answer, message) in [
        (Answer::Fail(HelperError::NotInstalled), NOT_INSTALLED),
        (Answer::Fail(HelperError::NotStarted), NOT_STARTED),
        (Answer::Fail(HelperError::Stopped), STOPPED),
        (Answer::Fail(HelperError::Garbage), GARBAGE),
        (sources(&["Scanner A"]), GARBAGE),
    ] {
        let runner = with_scanner(answer);
        assert_eq!(
            failure(scan(&module(&runner), "64:Scanner A").await),
            message
        );
    }
}

#[tokio::test]
async fn scanning_without_any_helper_reports_it_missing() {
    let runner = fake();
    assert_eq!(
        failure(scan(&module(&runner), "64:Scanner A").await),
        NOT_INSTALLED
    );
}

#[tokio::test(start_paused = true)]
async fn a_hanging_scan_times_out_and_the_helper_is_killed() {
    let runner = with_scanner(Answer::Hang);
    let module = module(&runner);
    let started = tokio::time::Instant::now();
    assert_eq!(failure(scan(&module, "64:Scanner A").await), TIMED_OUT);
    assert_eq!(started.elapsed(), SCAN_TIMEOUT);
    assert!(runner.killed());

    // The next scan is not blocked by the one that timed out.
    runner.answer(64, "scan", image());
    assert!(scan(&module, "64:Scanner A").await.is_ok());
}

#[tokio::test(start_paused = true)]
async fn a_second_scan_while_one_runs_fails_at_once() {
    let runner = with_scanner(Answer::Hang);
    let module = Arc::new(module(&runner));
    let first = tokio::spawn({
        let module = Arc::clone(&module);
        async move { scan(&module, "64:Scanner A").await }
    });
    while runner.scans() == 0 {
        tokio::task::yield_now().await;
    }

    let calls_before = runner.calls().len();
    assert_eq!(failure(scan(&module, "32:Scanner A").await), IN_PROGRESS);
    assert_eq!(
        runner.calls().len(),
        calls_before,
        "nothing new was started"
    );

    // Listing still works during a scan.
    assert!(module.handle("list", Value::Null).await.is_ok());
    first.abort();
}

#[tokio::test(start_paused = true)]
async fn error_messages_never_contain_a_path() {
    let mut messages = Vec::new();
    let answers = [
        Answer::Fail(HelperError::NotInstalled),
        Answer::Fail(HelperError::NotStarted),
        Answer::Fail(HelperError::Stopped),
        Answer::Fail(HelperError::Garbage),
        Answer::Hang,
        error(ErrorCode::Cancelled),
        error(ErrorCode::DriverError),
    ];
    for answer in answers {
        let runner = with_scanner(answer.clone());
        messages.push(failure(scan(&module(&runner), "64:Scanner A").await));
        let runner = fake();
        runner.answer(64, "list", answer);
        messages.push(failure(super::list(&module(&runner)).await));
    }
    messages.push(failure(scan(&module(&fake()), "64:/secret/x").await));
    for message in messages {
        assert!(!message.contains(DIR), "{message}");
        assert!(!message.contains("helper-"), "{message}");
        assert!(
            !message.contains('/') && !message.contains('\\'),
            "{message}"
        );
    }
}
