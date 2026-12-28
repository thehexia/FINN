use std::sync::Arc;

use axum::{
    Router,
    extract::{
        State, WebSocketUpgrade,
        ws::{Message, WebSocket},
    },
    http::{HeaderMap, StatusCode, header, uri::Authority},
    response::{IntoResponse, Response},
    routing::get,
};
use finn_kernel::Origin;

use crate::Dispatcher;

const MAX_MESSAGE_BYTES: usize = 1024 * 1024;

/// Serves the WebSocket at `/ws`. Bind it to a loopback address only.
pub fn router(dispatcher: Dispatcher) -> Router {
    Router::new()
        .route("/ws", get(connect))
        .with_state(Arc::new(dispatcher))
}

async fn connect(
    State(dispatcher): State<Arc<Dispatcher>>,
    headers: HeaderMap,
    upgrade: WebSocketUpgrade,
) -> Response {
    // Browsers do not apply the same-origin policy to WebSockets, so any page
    // can reach this point. Pages cannot forge these two headers.
    if !has_loopback_host(&headers) {
        return (StatusCode::FORBIDDEN, "host must be loopback").into_response();
    }
    let origin = match headers.get(header::ORIGIN).map(|value| value.to_str()) {
        Some(Ok(value)) => Origin::parse(value),
        _ => return (StatusCode::FORBIDDEN, "missing origin").into_response(),
    };
    match origin {
        Ok(origin) => upgrade
            .max_message_size(MAX_MESSAGE_BYTES)
            .on_upgrade(move |socket| serve(socket, origin, dispatcher)),
        Err(error) => (StatusCode::FORBIDDEN, error.to_string()).into_response(),
    }
}

/// Guards against DNS rebinding, where a public hostname resolves to 127.0.0.1.
fn has_loopback_host(headers: &HeaderMap) -> bool {
    headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<Authority>().ok())
        .is_some_and(|authority| matches!(authority.host(), "127.0.0.1" | "localhost"))
}

/// Answers requests in order. A request waiting for consent holds up later
/// ones on the same connection.
async fn serve(mut socket: WebSocket, origin: Origin, dispatcher: Arc<Dispatcher>) {
    tracing::info!(%origin, "connected");
    while let Some(Ok(message)) = socket.recv().await {
        let Message::Text(text) = message else {
            continue;
        };
        let Some(json) = answer(&dispatcher, &origin, &text).await else {
            break;
        };
        if socket.send(Message::text(json)).await.is_err() {
            break;
        }
    }
    tracing::info!(%origin, "disconnected");
}

async fn answer(dispatcher: &Dispatcher, origin: &Origin, request: &str) -> Option<String> {
    let response = dispatcher.dispatch(origin, request).await;
    serde_json::to_string(&response)
        .inspect_err(|error| tracing::error!(%error, "could not serialize a response"))
        .ok()
}
