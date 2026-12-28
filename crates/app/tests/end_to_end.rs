//! Runs the real `finn` binary and talks to it as a website would.

use std::{process::Stdio, time::Duration};

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::Command,
    time::timeout,
};
use tokio_tungstenite::{
    connect_async,
    tungstenite::{Message, client::IntoClientRequest},
};

#[tokio::test]
async fn approved_site_can_call_the_running_app() {
    // Approving the site up front means no dialog opens.
    let data = tempfile::tempdir().unwrap();
    std::fs::write(
        data.path().join("permissions.json"),
        r#"{"https://approved.example":["system"]}"#,
    )
    .unwrap();

    let mut app = Command::new(env!("CARGO_BIN_EXE_finn"))
        .env("FINN_DATA_DIR", data.path())
        .env("FINN_PORT", "0")
        .env("RUST_LOG", "info")
        .env("NO_COLOR", "1")
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut log = BufReader::new(app.stdout.take().unwrap()).lines();

    // The timeout also covers an unexpected dialog, which would never be answered.
    let reply = timeout(Duration::from_secs(20), async {
        let url = loop {
            let line = log.next_line().await.unwrap().expect("finn exited early");
            if let Some((_, url)) = line.split_once("listening on ") {
                break url.to_owned();
            }
        };

        let mut request = url.into_client_request().unwrap();
        request
            .headers_mut()
            .insert("origin", "https://approved.example".parse().unwrap());
        let (mut socket, _) = connect_async(request).await.unwrap();
        socket
            .send(Message::text(r#"{"id":1,"method":"system.ping"}"#))
            .await
            .unwrap();
        let reply = socket.next().await.unwrap().unwrap();
        serde_json::from_str::<Value>(reply.to_text().unwrap()).unwrap()
    })
    .await
    .expect("finn did not answer in time");

    assert_eq!(reply, json!({"id": 1, "result": "pong"}));
}
