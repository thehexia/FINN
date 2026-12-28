//! JSON messages exchanged with the browser, one per WebSocket text frame.

use finn_kernel::CallError;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Deserialize)]
pub(crate) struct Request {
    /// Chosen by the client and echoed in the response.
    pub id: u64,
    /// `<module>.<method>`, e.g. `system.ping`.
    pub method: String,
    #[serde(default)]
    pub params: Value,
}

#[derive(Debug, Serialize)]
pub(crate) struct Response {
    /// `null` when the request could not be parsed.
    id: Option<u64>,
    #[serde(flatten)]
    outcome: Outcome,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
enum Outcome {
    Result(Value),
    Error { code: &'static str, message: String },
}

impl Response {
    pub(crate) fn error(id: Option<u64>, code: &'static str, message: impl Into<String>) -> Self {
        let message = message.into();
        Self {
            id,
            outcome: Outcome::Error { code, message },
        }
    }

    pub(crate) fn from_call(id: u64, result: Result<Value, CallError>) -> Self {
        match result {
            Ok(value) => Self {
                id: Some(id),
                outcome: Outcome::Result(value),
            },
            Err(error) => Self::error(Some(id), error.code(), error.to_string()),
        }
    }
}
