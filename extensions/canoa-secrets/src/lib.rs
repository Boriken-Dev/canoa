//! The secrets an agent may ask the person for, and the person's own list of them, as a Canoa connection layer: the `secrets`
//! provider of the `connection_layer` kind (`canoa::connection_layer`).
//!
//! On a connection whose person's app offered the secret prompts it gives the agent's sessions the `canoa-secrets` MCP server
//! (`secret_request`, `secret_use`, `secret_show`, from `coqui-acp-secrets`) behind a bearer of its own, binds each session once its
//! agent names it, follows the session's permission mode, and asks the person's app, sealed to the key the connection proved, through
//! the `_coqui_acp/secret_*` extension. It answers the control methods `secrets/providers`, `secrets/list`, `secrets/reveal`,
//! `secrets/forget`, `secrets/configure`, `secrets/nearby`, `secrets/look_nearby`, `secrets/set` and `secrets/unlock`.
//!
//! The vault the secrets rest in, the host's identity and the account credentials stay with the host: this library reaches them
//! through `canoa::connection_layer::LayerHost`.
#![forbid(unsafe_code)]

extern crate alloc;

mod control;
mod layer;
mod link;
mod starter;
mod texts;
mod tools;

#[cfg(test)]
mod control_tests;
#[cfg(test)]
mod link_tests;
#[cfg(test)]
mod testkit;

pub use layer::{GRANT, ID, SecretsLayer};
pub use texts::SPANISH;

/// The name this crate's library is registered under.
pub const LIBRARY: &str = "canoa-secrets";

coqui_acp_api::guatiao::local_providers!(
    id = "canoa-secrets",
    version = env!("CARGO_PKG_VERSION"),
    providers = [SecretsLayer]
);
