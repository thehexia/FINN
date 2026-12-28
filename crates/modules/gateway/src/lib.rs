//! The WebSocket endpoint browsers connect to. Routes calls to modules once
//! the user has authorized them.

mod dispatcher;
mod protocol;
mod server;

pub use dispatcher::Dispatcher;
pub use server::router;
