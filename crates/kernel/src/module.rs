use async_trait::async_trait;
use serde_json::Value;

use crate::Origin;

/// Something a website can be granted access to. Each [`Module`] exposes one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capability {
    /// Method namespace and permission key, e.g. `system` for `system.ping`.
    pub name: &'static str,
    /// Shown to the user when asking for consent.
    pub description: &'static str,
}

/// A feature that browsers can call.
#[async_trait]
pub trait Module: Send + Sync {
    fn capability(&self) -> Capability;

    /// Handles a call the user has already authorized. `method` has its
    /// namespace removed: a request for `system.ping` arrives as `ping`.
    async fn handle(&self, method: &str, params: Value) -> Result<Value, CallError>;
}

/// Decides whether a website may use a capability. May wait on the user.
#[async_trait]
pub trait Authorizer: Send + Sync {
    async fn authorize(&self, origin: &Origin, capability: Capability) -> bool;
}

#[derive(Debug, thiserror::Error)]
pub enum CallError {
    #[error("unknown method")]
    UnknownMethod,
    #[error("invalid params: {0}")]
    InvalidParams(String),
    /// The message is sent to the website, so it must not contain private details.
    #[error("{0}")]
    Failed(String),
}

impl CallError {
    /// Stable, machine-readable code used in the wire protocol.
    pub fn code(&self) -> &'static str {
        match self {
            Self::UnknownMethod => "unknown_method",
            Self::InvalidParams(_) => "invalid_params",
            Self::Failed(_) => "failed",
        }
    }
}
