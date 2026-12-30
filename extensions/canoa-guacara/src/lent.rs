//! What the providers are lent to work with: Canoa's own way to the network, and programs run as Guácara runs them.

use canoa::network::Network;
use coqui_acp_api::guatiao::library::ProviderError;
use guacara::guacara_api::{Fetch, Host, Run, error::unreachable};
use guacara::{ProcessHost, fetch_through};
use guatiao::Value;

/// Lends the network of whoever asks: its proxy, its sign-in there and the certificates it trusts.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Lent;

impl Host for Lent {
    // typed-boundary: free-form Guácara's kind answers what a program wrote as a value
    fn run(&self, run: Run) -> Result<Value, ProviderError> {
        ProcessHost.run(run)
    }

    // typed-boundary: free-form Guácara's kind answers an exchange as a value
    fn fetch(&self, fetch: Fetch) -> Result<Value, ProviderError> {
        let agent = Network::current()
            .agent(ureq::Agent::config_builder().build())
            .map_err(|error| unreachable(format!("the network cannot be used: {error}")))?;
        fetch_through(&agent, fetch)
    }
}
