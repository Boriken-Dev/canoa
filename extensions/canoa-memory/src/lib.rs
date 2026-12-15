//! The person's memory as a Canoa session service: the `memory` provider of the `session_service` kind (the `canoa-memory` MCP
//! server an agent's sessions are given, and the control methods `memory/list`, `memory/read`, `memory/write`, `memory/forget`,
//! `memory/clear` and `memory/context`).
//!
//! The five tools and their rules are the shared memory contract. They are written once, in [`tools`], over two interfaces a host
//! implements: [`MemoryStore`] (where memories are kept; [`FileStore`] keeps them as files) and [`MemoryHost`] (who is asking and
//! what the host decides; [`host::ServiceHost`] is this service's).
#![forbid(unsafe_code)]

extern crate alloc;

pub mod files;
pub mod host;
pub mod json;
pub mod model;
mod pictographic;
pub mod rank;
mod service;
pub mod text;
pub mod tools;

pub use files::FileStore;
pub use model::{
    Asked, Asking, Diff, Limits, Memory, MemoryHost, MemoryStore, Proposal, Right, StoreError,
};
pub use rank::{Block, Query, rank as rank_memories, summaries_block};
pub use service::{MemoryService, SERVER_NAME, SERVICE, library};
pub use tools::{Reply, Tools};

/// The name this crate's library is registered under.
pub const LIBRARY: &str = "canoa-memory";
