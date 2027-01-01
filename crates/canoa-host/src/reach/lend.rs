//! What a call site lends: a reach of the scope the call is made for, over the environments and limits of the host that serves.
//!
//! The host installs its environments and `[host.reach]` limits when it starts to serve; a call made before that, or in a process
//! that serves nothing (a command of the program, a library's test), is lent a reach over this computer alone.

use std::sync::{Arc, PoisonError, RwLock};

use batey_net::network::Network;

use super::Reach;
use crate::config::{Config, ReachConfig};
use crate::environments::Environments;

static INSTALLED: RwLock<Option<(Arc<Environments>, ReachConfig)>> = RwLock::new(None);

/// Makes `environments` and `limits` what every reach lent from now on is made over.
pub(crate) fn install(environments: Arc<Environments>, limits: ReachConfig) {
    *INSTALLED.write().unwrap_or_else(PoisonError::into_inner) = Some((environments, limits));
}

fn made_over() -> (Arc<Environments>, ReachConfig) {
    if let Some(found) = INSTALLED
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
    {
        return found.clone();
    }
    let mut held = INSTALLED.write().unwrap_or_else(PoisonError::into_inner);
    held.get_or_insert_with(|| {
        let config = Config::default();
        (Environments::of(&config), config.reach)
    })
    .clone()
}

/// A reach for the host's own work (scope `host`).
pub(crate) fn host() -> Reach {
    let (environments, limits) = made_over();
    Reach::host(environments, limits)
}

/// A reach for work done for the account `id` (scope `account`): its route, else the host's.
pub(crate) fn account(id: &str) -> Reach {
    let (environments, limits) = made_over();
    Reach::account(environments, limits, id)
}

/// A repeat sign-in: the host has opened the account's route for this call.
pub(crate) fn account_sign_in(id: &str, route: Option<String>) -> Reach {
    let (environments, limits) = made_over();
    Reach::account_sign_in(environments, limits, id, route)
}

/// A reach for work done for the session `id` (scope `session`): in `place`, the environment the session runs in (this computer
/// when it runs in none), and by `network`, the one the session's own requests use (the host's when it has none).
pub(crate) fn session(id: &str, place: Option<&str>, network: Option<Arc<Network>>) -> Reach {
    let (environments, limits) = made_over();
    Reach::session(environments, limits, id, place, network)
}
