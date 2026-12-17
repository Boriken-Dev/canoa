//! The unlocks a connection holds: the answer a person gave to a route that asks for one (the passphrase of an identity it presents)
//! and the lease opened with it.
//!
//! Both belong to one route, one verified peer and the one connection it answered on. Nothing else reads them: not the host's own
//! use of a route, not an account's, not another connection of the same peer. They end when the connection does, when the person
//! locks the route again, or when the same connection answers anew. No account is made, read or changed.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "locks are std's"
)]

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

use canoa::network::Network;
use zeroize::Zeroizing;

use super::{RouteCatalog, State, resolve_with};
use crate::config::Config;
use crate::network::session::Resolved;

/// The connection an unlock belongs to: the verified peer and the link it is answering on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Owner {
    peer: String,
    link: u64,
}

impl Owner {
    /// The connection `link` of the peer `peer`: a paired key's id, or `owner` for the application's own link.
    pub(crate) fn new(peer: impl Into<String>, link: u64) -> Self {
        Self {
            peer: peer.into(),
            link,
        }
    }

    /// The scope a lease of this connection is opened under, which no other use of a route has.
    fn scope(&self) -> String {
        format!("connection:{}/{}", self.peer, self.link)
    }

    fn key(&self, route: &str) -> (String, u64, String) {
        (self.peer.clone(), self.link, route.to_owned())
    }
}

/// What a connection holds for one route: the answer, kept sealed until it is revoked, and the lease it opened.
struct Entry {
    _answer: Zeroizing<String>,
    resolved: Resolved,
}

/// What every connection of this process has unlocked, by peer, link and route: process-wide because the leases it holds are.
static UNLOCKED: Mutex<BTreeMap<(String, u64, String), Entry>> = Mutex::new(BTreeMap::new());

fn entries() -> std::sync::MutexGuard<'static, BTreeMap<(String, u64, String), Entry>> {
    UNLOCKED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Unlocks the route `name` for `owner` with `answer`: the provider judges the answer with nothing started, and then the route
/// opens for this connection alone and is kept until [`lock`] or [`end_link`].
///
/// # Errors
///
/// The route is not there, asks for no unlock, finds the answer wrong (its words, which hold no value) or does not open.
pub(crate) fn unlock(
    config: &Config,
    catalog: &RouteCatalog,
    name: &str,
    owner: &Owner,
    answer: Zeroizing<String>,
) -> Result<(), String> {
    unlock_in(&State::over(config, catalog.clone()), name, owner, answer)
}

/// [`unlock`] over `state`.
fn unlock_in(
    state: &State,
    name: &str,
    owner: &Owner,
    answer: Zeroizing<String>,
) -> Result<(), String> {
    let scope = owner.scope();
    let (provider, settings) =
        super::definition(state, name, &scope).map_err(|error| error.to_string())?;
    let route = state
        .catalog
        .instance(&provider, &settings)
        .map_err(|why| format!("route {name}: {why}"))?;
    let info = route
        .describe()
        .map_err(|error| format!("route {name}: {error}"))?;
    if info.unlock.is_none() {
        return Err(format!("route {name} asks for no unlock"));
    }
    let mut request = super::request_of(state, &scope, &info, &settings);
    request.unlock = Some(coqui_acp_api::guatiao::Secret::new(String::clone(&answer)));
    let checked = route
        .check(request)
        .map_err(|error| format!("route {name}: {error}"))?;
    if !checked.problems.is_empty() {
        return Err(format!("route {name}: {}", checked.problems.join("; ")));
    }
    let resolved = resolve_with(state, name, &scope, Some(&answer))?;
    // The previous answer of this connection for this route ends with its lease.
    entries().insert(
        owner.key(name),
        Entry {
            _answer: answer,
            resolved,
        },
    );
    Ok(())
}

/// Takes the route `name` back from `owner`: its answer is forgotten and its lease ends. Whether it was unlocked.
pub(crate) fn lock(owner: &Owner, name: &str) -> bool {
    entries().remove(&owner.key(name)).is_some()
}

/// Ends everything the connection `link` unlocked, whichever peer it was.
pub(crate) fn end_link(link: u64) {
    let ended: Vec<Entry> = {
        let mut all = entries();
        let keys: Vec<(String, u64, String)> = all
            .keys()
            .filter(|(_, each, _)| *each == link)
            .cloned()
            .collect();
        keys.iter().filter_map(|key| all.remove(key)).collect()
    };
    // The leases end here, after the lock is let go: ending one may take a moment.
    drop(ended);
}

/// Whether `owner` has the route `name` unlocked.
pub(crate) fn is_unlocked(owner: &Owner, name: &str) -> bool {
    entries().contains_key(&owner.key(name))
}

/// The network of the lease `owner` unlocked for `name`.
pub(crate) fn network_of(owner: &Owner, name: &str) -> Option<Arc<Network>> {
    entries()
        .get(&owner.key(name))
        .map(|entry| Arc::clone(&entry.resolved.network))
}

#[cfg(test)]
pub(crate) mod tests;
