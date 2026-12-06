//! The knowledge tools an agent searches the knowledge of its overlays with, as a Canoa connection layer: the `kb` provider of the
//! `connection_layer` kind (`canoa::connection_layer`).
//!
//! On a connection whose client asked for them (`_meta["dev.boriken.canoa/kb"]` true in `initialize`) it gives the agent's sessions
//! the `canoa-kb` MCP server (`kb_search`, `kb_list`, `kb_read`): one server to each `session/new`, `session/load` and
//! `session/resume` over loopback HTTP behind a bearer minted for that session or, for an agent that takes only stdio, through the
//! host's bridge with the bearer in its environment. A session sees the overlays its connection applies and nothing else. coqui-aos
//! answers the tools and makes the indexes; this library holds what a host adds: the server and its bearers, the indexes' place and
//! the `llm` search mode.
//!
//! The overlays a connection applies, who its caller is, the network its profile chose, the folder indexes are kept in, the
//! `[host.kb]` table and the models that embed and order passages stay with the host: this library reaches them through
//! `canoa::connection_layer::knowledge::KnowledgeHost`.
#![forbid(unsafe_code)]
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "locks, threads, sockets and the clock are std's"
)]

extern crate alloc;

mod embedder;
mod hub;
mod layer;
mod library;
mod providers;
mod rank;
mod search;
mod server;
mod tools;

#[cfg(test)]
mod testkit;
#[cfg(test)]
mod tests;

pub use hub::{META, SERVER_NAME, SKILL_NAME, asked_in, skill_files};
pub use layer::{ID, KbLayer};
pub use rank::Ranker;

/// The name this crate's library is registered under.
pub const LIBRARY: &str = "canoa-kb";

coqui_acp_api::guatiao::local_providers!(
    id = "canoa-kb",
    version = env!("CARGO_PKG_VERSION"),
    providers = [KbLayer]
);
