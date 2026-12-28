//! The shared contracts modules use to cooperate without depending on each other.
//!
//! Keep this crate small: it holds types and traits, never business logic.

mod module;
mod origin;

pub use module::{Authorizer, CallError, Capability, Module};
pub use origin::{InvalidOrigin, Origin};
