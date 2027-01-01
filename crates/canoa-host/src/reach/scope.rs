//! The scopes a reach is made for, and how each opens the route its requests leave by (the vocabulary of `network_route`: `host`,
//! `account:ID`, `session:ID`).

use std::sync::Arc;

use batey_net::network::Network;
use canoa::reach::{HERE, ReachScope};

use super::Reach;
use crate::config::ReachConfig;
use crate::environments::Environments;
use crate::network::routes;

/// Opens the network of a scope's route, in words for a refusal when it does not open. Called at the first request.
pub(crate) type Resolver = Box<dyn Fn() -> Result<Arc<Network>, String> + Send + Sync>;

/// The network in force, as a reach's resolver. While the default route is not open it is asked for at each request, so
/// making a reach never waits (reading canoa.cfg makes one), and a reach made meanwhile is not left refused once it opens.
fn current_route() -> Resolver {
    match canoa::network::try_current() {
        Some(network) if network.refusal().is_none() => Box::new(move || Ok(Arc::clone(&network))),
        _ => Box::new(|| Ok(canoa::network::current())),
    }
}

impl Reach {
    /// A reach for the host's own work: requests leave by the host's route, calls with no place are made on this computer.
    pub(crate) fn host(environments: Arc<Environments>, limits: ReachConfig) -> Self {
        Self::made(
            ReachScope::new("host", None, HERE, "the host's route"),
            environments,
            limits,
            current_route(),
        )
        .named(routes::host_route_name())
    }

    /// A reach for the account `id`: requests leave by the route that account names, else the host's.
    pub(crate) fn account(environments: Arc<Environments>, limits: ReachConfig, id: &str) -> Self {
        let fallback = current_route();
        let under = routes::under(id);
        let account = id.to_owned();
        let named = routes::account_has_route(id);
        let route = if named {
            "the account's route"
        } else {
            "the host's route"
        };
        Self::made(
            ReachScope::new("account", Some(id.to_owned()), HERE, route),
            environments,
            limits,
            Box::new(move || {
                let way = match &under {
                    Some(way) => way.clone(),
                    None => routes::account_way(&account).map_err(|failure| failure.to_string())?,
                };
                match way.network() {
                    Some(network) => Ok(Arc::clone(network)),
                    None => fallback(),
                }
            }),
        )
        .named(routes::account_route_id(id))
    }

    pub(super) fn account_sign_in(
        environments: Arc<Environments>,
        limits: ReachConfig,
        id: &str,
        route: Option<String>,
    ) -> Self {
        Self::made(
            ReachScope::new(
                "account",
                Some(id.to_owned()),
                HERE,
                if route.is_some() {
                    "the account's route"
                } else {
                    "the host's route"
                },
            ),
            environments,
            limits,
            current_route(),
        )
        .named(route.unwrap_or_else(routes::host_route_name))
    }

    /// A reach for the session `id`: requests leave by `network`, the one the session's own requests use (the host's when it has
    /// none of its own), and calls with no place are made in `place`, the environment the session runs in (this computer when it
    /// runs in none).
    pub(crate) fn session(
        environments: Arc<Environments>,
        limits: ReachConfig,
        id: &str,
        place: Option<&str>,
        network: Option<Arc<Network>>,
    ) -> Self {
        let own = network.is_some();
        let resolver: Resolver = match network {
            Some(network) => Box::new(move || Ok(Arc::clone(&network))),
            None => current_route(),
        };
        Self::made(
            ReachScope::new(
                "session",
                Some(id.to_owned()),
                place.unwrap_or(HERE),
                if own {
                    "the session's route"
                } else {
                    "the host's route"
                },
            ),
            environments,
            limits,
            resolver,
        )
    }

    /// A reach whose route opens through `resolver`, which is how a test stands in for a route.
    #[cfg(test)]
    pub(crate) fn through(
        environments: Arc<Environments>,
        limits: ReachConfig,
        resolver: Resolver,
    ) -> Self {
        Self::made(
            ReachScope::new("host", None, HERE, "a stand-in route"),
            environments,
            limits,
            resolver,
        )
    }
}
