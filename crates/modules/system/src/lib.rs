//! Example feature module. Copy this crate to start a new one.

use async_trait::async_trait;
use finn_kernel::{CallError, Capability, Module};
use serde_json::{Value, json};

#[derive(Debug)]
pub struct SystemModule;

#[async_trait]
impl Module for SystemModule {
    fn capability(&self) -> Capability {
        Capability {
            name: "system",
            description: "See your operating system and the FINN version",
        }
    }

    async fn handle(&self, method: &str, _params: Value) -> Result<Value, CallError> {
        match method {
            "ping" => Ok(json!("pong")),
            "info" => Ok(json!({
                "os": std::env::consts::OS,
                "arch": std::env::consts::ARCH,
                "version": env!("CARGO_PKG_VERSION"),
            })),
            _ => Err(CallError::UnknownMethod),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn ping_pongs() {
        let result = SystemModule.handle("ping", Value::Null).await.unwrap();
        assert_eq!(result, "pong");
    }

    #[tokio::test]
    async fn unknown_method_is_an_error() {
        let result = SystemModule.handle("nope", Value::Null).await;
        assert!(matches!(result, Err(CallError::UnknownMethod)));
    }
}
