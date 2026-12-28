//! `ScannerModule` through its public interface, with an empty helper
//! directory so no helper or driver can run.

use finn_kernel::{CallError, Module};
use finn_scanner::ScannerModule;
use serde_json::{Value, json};

#[tokio::test]
async fn an_empty_helper_directory_reports_the_helper_missing_without_a_path() {
    let dir = tempfile::tempdir().unwrap();
    let module = ScannerModule::new(dir.path());
    let expected = if cfg!(any(windows, target_os = "macos")) {
        "the scanner helper is not installed"
    } else {
        "scanning is not supported on this system"
    };

    for (method, params) in [
        ("list", Value::Null),
        ("scan", json!({"source": "64:Scanner"})),
    ] {
        match module.handle(method, params).await {
            Err(CallError::Failed(message)) => assert_eq!(message, expected),
            other => panic!("{method}: expected a failure, got {other:?}"),
        }
    }
}
