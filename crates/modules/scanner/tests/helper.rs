//! The helper process over its stdin and stdout. Only requests that never
//! reach TWAIN are sent, so no driver is loaded.

use std::{
    io::Write,
    process::{Command, Stdio},
};

#[test]
fn a_malformed_request_gets_one_error_line_and_exit_code_zero() {
    let mut helper = Command::new(env!("CARGO_BIN_EXE_finn-scanner-helper"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    helper
        .stdin
        .take()
        .unwrap()
        .write_all(b"{\"op\":\"run\",\"command\":\"/bin/sh\"}\n")
        .unwrap();
    let output = helper.wait_with_output().unwrap();

    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert_eq!(stdout, "{\"error\":\"not_supported\"}\n");
}
