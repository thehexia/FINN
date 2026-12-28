//! Scans with the real app, helper, TWAIN and FINN's virtual driver. Run only
//! by `scripts/check-scan.sh`, which installs nothing but checks that the
//! driver and helper are there.

use std::{process::Stdio, time::Duration};

use base64::{Engine, engine::general_purpose::STANDARD};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::Command,
    time::timeout,
};
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream, connect_async,
    tungstenite::{Message, client::IntoClientRequest},
};

/// The only source this test may scan from: never a real scanner.
const DRIVER: &str = "FINN Virtual Scanner";

type Socket = WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>;

#[expect(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "a panic fails the test"
)]
async fn call(socket: &mut Socket, request: Value) -> Value {
    socket
        .send(Message::text(request.to_string()))
        .await
        .unwrap();
    let reply = socket.next().await.unwrap().unwrap();
    let reply: Value = serde_json::from_str(reply.to_text().unwrap()).unwrap();
    assert!(reply.get("error").is_none(), "FINN answered {reply}");
    reply["result"].clone()
}

#[tokio::test]
#[ignore = "needs the installed virtual driver; run scripts/check-scan.sh"]
async fn a_site_lists_and_scans_the_virtual_driver() {
    // The test gives consent for its own made-up site, in its own directory.
    let data = tempfile::tempdir().unwrap();
    std::fs::write(
        data.path().join("permissions.json"),
        r#"{"https://approved.example":["scanner"]}"#,
    )
    .unwrap();

    let mut app = Command::new(env!("CARGO_BIN_EXE_finn"))
        .env("FINN_DATA_DIR", data.path())
        .env("FINN_PORT", "0")
        .env("FINN_SCAN_HIDE_WINDOW", "1")
        .env("RUST_LOG", "info")
        .env("NO_COLOR", "1")
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut log = BufReader::new(app.stdout.take().unwrap()).lines();

    let image = timeout(Duration::from_secs(90), async {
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

        let sources = call(&mut socket, json!({"id": 1, "method": "scanner.list"})).await;
        let source = sources
            .as_array()
            .unwrap()
            .iter()
            .find(|source| source["name"] == DRIVER)
            .unwrap_or_else(|| panic!("{DRIVER} is not listed: {sources}"))["id"]
            .clone();
        call(
            &mut socket,
            json!({"id": 2, "method": "scanner.scan", "params": {"source": source}}),
        )
        .await
    })
    .await
    .expect("finn did not answer in time");

    check_test_page(&image);
}

#[expect(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "a panic fails the test"
)]
/// The driver "scans" an 8.5 x 11 inch page with the TWAIN logo at 200 dpi.
fn check_test_page(image: &Value) {
    let png = STANDARD.decode(image["png"].as_str().unwrap()).unwrap();
    let mut decoder = png::Decoder::new(std::io::Cursor::new(png));
    decoder.set_transformations(png::Transformations::EXPAND);
    let mut reader = decoder.read_info().unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let frame = reader.next_frame(&mut pixels).unwrap();
    assert_eq!(frame.color_type, png::ColorType::Rgb);
    assert_eq!(image["width"], frame.width);
    assert_eq!(image["height"], frame.height);
    assert!((1690..=1710).contains(&frame.width), "{}", frame.width);
    assert!((2190..=2210).contains(&frame.height), "{}", frame.height);

    // A point given in thousandths of the page.
    let at = |x: u32, y: u32| {
        let column = usize::try_from(frame.width * x / 1000).unwrap();
        let row = usize::try_from(frame.height * y / 1000).unwrap();
        let start = row * frame.line_size + column * 3;
        <[u8; 3]>::try_from(&pixels[start..start + 3]).unwrap()
    };
    let [red, green, blue] = at(599, 590);
    assert!(red > 120 && green < 60 && blue < 90, "not the red triangle");
    assert_eq!(at(250, 250), [255, 255, 255], "not blank paper");
    assert_eq!(at(60, 1), [0, 0, 0], "no mark in the top left corner");
}
