//! The account readers of the coqui-acp crates (Claude's and Codex's plan limits and models, a key's gateway, Antigravity's
//! login) build their HTTP client through one hook. It is installed here so each read leaves by [`Network::current`]: the route
//! of the account the host is running the call for ([`Network::within`], in `accounts/routed.rs`), else the host's own.

use canoa::network::Network;
use coqui_acp_api::reader::{self, ureq};

/// The client a read is made with, from the network in force on this thread.
fn agent(config: ureq::config::Config) -> Result<ureq::Agent, String> {
    Network::current()
        .agent(config)
        .map_err(|error| error.to_string())
}

/// Installs the hook for the process. Done once; a second call changes nothing.
pub(crate) fn install() {
    // An error here means it is already installed, with this same function.
    let _ = reader::install_agent(agent);
}
