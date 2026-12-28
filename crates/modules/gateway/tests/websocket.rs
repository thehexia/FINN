//! Drives the gateway over a real socket with stand-in modules.

#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "a failed step should fail the test"
)]

use std::{net::SocketAddr, sync::Arc};

use async_trait::async_trait;
use finn_gateway::{Dispatcher, router};
use finn_kernel::{Authorizer, CallError, Capability, Module, Origin};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio_tungstenite::{
    connect_async,
    tungstenite::{Error, Message, client::IntoClientRequest},
};

const ALLOWED: &str = "https://allowed.example";

struct Echo;

#[async_trait]
impl Module for Echo {
    fn capability(&self) -> Capability {
        Capability {
            name: "echo",
            description: "",
        }
    }

    async fn handle(&self, method: &str, params: Value) -> Result<Value, CallError> {
        match method {
            "say" => Ok(params),
            _ => Err(CallError::UnknownMethod),
        }
    }
}

struct AllowOneSite;

#[async_trait]
impl Authorizer for AllowOneSite {
    async fn authorize(&self, origin: &Origin, _: Capability) -> bool {
        origin.as_str() == ALLOWED
    }
}

async fn start() -> SocketAddr {
    let app = router(Dispatcher::new(
        vec![Arc::new(Echo)],
        Arc::new(AllowOneSite),
    ));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await });
    address
}

async fn call(origin: &str, message: &str) -> Value {
    let mut request = format!("ws://{}/ws", start().await)
        .into_client_request()
        .unwrap();
    request
        .headers_mut()
        .insert("origin", origin.parse().unwrap());
    let (mut socket, _) = connect_async(request).await.unwrap();
    socket.send(Message::text(message)).await.unwrap();
    let reply = socket.next().await.unwrap().unwrap();
    serde_json::from_str(reply.to_text().unwrap()).unwrap()
}

async fn rejected_status(headers: &[(&'static str, &str)]) -> u16 {
    let mut request = format!("ws://{}/ws", start().await)
        .into_client_request()
        .unwrap();
    for (name, value) in headers {
        request.headers_mut().insert(*name, value.parse().unwrap());
    }
    match connect_async(request).await {
        Err(Error::Http(response)) => response.status().as_u16(),
        other => panic!("expected an HTTP rejection, got {other:?}"),
    }
}

#[tokio::test]
async fn allowed_site_gets_a_result() {
    let reply = call(ALLOWED, r#"{"id":1,"method":"echo.say","params":"hi"}"#).await;
    assert_eq!(reply, json!({"id": 1, "result": "hi"}));
}

#[tokio::test]
async fn other_site_is_denied() {
    let reply = call("https://other.example", r#"{"id":2,"method":"echo.say"}"#).await;
    assert_eq!(reply["id"], 2);
    assert_eq!(reply["error"]["code"], "permission_denied");
}

#[tokio::test]
async fn bad_requests_get_error_codes() {
    for (message, code) in [
        ("not json", "invalid_request"),
        (r#"{"id":3,"method":"echo.nope"}"#, "unknown_method"),
        (r#"{"id":3,"method":"nope.say"}"#, "unknown_method"),
        (r#"{"id":3,"method":"echo"}"#, "unknown_method"),
    ] {
        assert_eq!(call(ALLOWED, message).await["error"]["code"], code);
    }
}

#[tokio::test]
async fn untrusted_handshakes_are_rejected() {
    assert_eq!(rejected_status(&[]).await, 403);
    assert_eq!(rejected_status(&[("origin", "null")]).await, 403);
    assert_eq!(
        rejected_status(&[("origin", ALLOWED), ("host", "rebound.example")]).await,
        403
    );
}
