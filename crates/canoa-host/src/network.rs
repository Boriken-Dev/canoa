//! The host's network: the default route of `[network]` installed as the process's, and the proxy variables of the programs the host starts.
//!
//! Every fetch the host makes builds its HTTP client from [`batey_net::network::Network`], so they all follow one set of rules: the
//! system's proxy (PAC and WPAD included) and its login, the operating system's certificate verifier and the client certificates of
//! its keystores, with the route the person chose overriding any of it. The programs the host starts (agents, runtimes, git)
//! get the proxy as `HTTP_PROXY`, `HTTPS_PROXY` and `NO_PROXY` when their environment names none.

use alloc::sync::Arc;
use std::sync::{Mutex, PoisonError, RwLock};

use batey_net::network::Network;
use batey_net::settings::NetworkSettings;

pub(crate) mod proxy_ca;
pub(crate) mod reader;
#[cfg(test)]
mod reader_tests;
pub(crate) mod routes;
pub(crate) mod session;
#[cfg(test)]
pub(crate) mod standins;
#[cfg(unix)]
mod stop_listening;
#[cfg(test)]
pub(crate) mod tests;

use crate::config::{Config, ConfigError};

/// What the programs the host starts reach: the addresses the loaded libraries say, which the Store's programs (their endpoints and
/// the services they reach) and each agent vendor (the API and login hosts of its program) name. A PAC script cannot be written as
/// environment variables, so it is asked about these to choose the proxy a program is given. `[network] endpoints` adds to them.
static PROGRAM_ENDPOINTS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Adds the addresses `urls` to what the programs the host starts reach; one already there is not added again.
pub(crate) fn note_endpoints(urls: impl IntoIterator<Item = String>) {
    let mut kept = PROGRAM_ENDPOINTS
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    for url in urls {
        if !url.is_empty() && !kept.contains(&url) {
            kept.push(url);
        }
    }
}

/// What the programs the host starts reach, from every library loaded so far (the bundled ones first).
pub(crate) fn program_endpoints() -> Vec<String> {
    crate::vendors::load_bundled();
    PROGRAM_ENDPOINTS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

/// Makes `config`'s default route the process's network, over the route providers of the generation in force, and follows
/// `store`, where `config` was read from; see [`routes::install_following`].
///
/// # Errors
///
/// As [`routes::install_following`].
pub(crate) fn install(
    config: &Config,
    generations: &Arc<crate::generation::Generations>,
    store: Option<Arc<dyn canoa::config_store::ConfigStore>>,
) -> Result<routes::Opening, ConfigError> {
    tell_helper_programs();
    routes::install_following(config, generations, store)
}

/// Gives a command that runs no host the routes of `config`, read again from `layers`; see [`routes::stand_alone`].
pub(crate) fn stand_alone(config: &Config, layers: &crate::config::Layers) {
    tell_helper_programs();
    let store = Arc::new(crate::config_store::LayeredStore::of(layers));
    routes::stand_alone(config, store);
}

/// Has the programs `coqui-acp-harness` starts itself (a sign-in, an account's usage reader, a gateway) given the proxy of the
/// network in force where they are started, as the host's own are.
pub(crate) fn tell_helper_programs() {
    coqui_acp_harness::set_launch_environment(crate::spawn::launch_additions);
}

/// Records what the process's network was made from.
fn set_installed(settings: NetworkSettings) {
    *INSTALLED.write().unwrap_or_else(PoisonError::into_inner) = Some(settings);
}

/// Gives the process the system's network again.
fn forget_installed() {
    *INSTALLED.write().unwrap_or_else(PoisonError::into_inner) = None;
    drop(canoa::network::install(
        canoa::network::system(),
        canoa::network::GitTls::System,
    ));
}

/// What [`install`] last made the process's network from.
static INSTALLED: RwLock<Option<NetworkSettings>> = RwLock::new(None);

/// The settings the process's network was made from: the roots it trusts and the client certificate it presents, which a session's
/// own network keeps while it chooses its own proxy. The defaults when none was installed.
pub(crate) fn installed_settings() -> NetworkSettings {
    INSTALLED
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
        .unwrap_or_default()
}

/// The proxy variables of a program that reaches what programs usually reach.
pub(crate) fn program_variables(network: &Network) -> Vec<(String, String)> {
    network.child_variables(&program_endpoints())
}

/// What a program that leaves by the route of `network` is told: its proxy, or `NO_PROXY=*` for one that goes direct, since a
/// program told nothing may look for a proxy.
///
/// # Errors
///
/// The route has a proxy that cannot be written as variables: a program told less would go direct.
pub(crate) fn route_variables(
    network: &Network,
) -> Result<Vec<(String, String)>, batey_net::settings::NetworkError> {
    let variables = network.try_child_variables(&program_endpoints())?;
    Ok(if variables.is_empty() {
        session::direct_variables()
    } else {
        variables
    })
}

/// The proxy variables of a program that reaches `urls`.
pub(crate) fn variables_for(network: &Network, urls: &[String]) -> Vec<(String, String)> {
    network.variables_for(urls)
}
