//! The questions and to-dos an agent leaves for the person while it goes on working, as a Canoa session service: the `asks` provider of
//! the `session_service` kind (the `canoa-asks` MCP server an agent's sessions are given, and the control methods `asks/list`,
//! `asks/read`, `asks/answer`, `asks/reply`, `asks/later`, `asks/dismiss` and `asks/reopen`).
//!
//! An ask never stops the agent: `ask_add` returns at once. What the person answers is written only by the control methods, and the
//! answer reaches the agent with the result of its next call to any of these tools.
#![forbid(unsafe_code)]

extern crate alloc;

pub mod config;
pub mod control;
pub mod delivery;
pub mod model;
mod service;
pub mod store;
pub mod text;
pub mod tools;
pub mod workspace;

pub use service::{AsksService, SERVER_NAME, SERVICE, library};

/// The name this crate's library is registered under.
pub const LIBRARY: &str = "canoa-asks";

/// Now, in milliseconds since the Unix epoch.
#[allow(clippy::std_instead_of_core, reason = "the clock is std's")]
pub(crate) fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
        })
}
