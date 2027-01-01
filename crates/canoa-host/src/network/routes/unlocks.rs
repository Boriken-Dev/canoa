//! The unlocks a connection holds: the answer a person gave to a route that asks for one (the passphrase of an identity it presents)
//! and the lease opened with it.
//!
//! Both belong to one route, one verified peer and the one connection it answered on. Nothing else reads them: not the host's own
//! use of a route, not an account's, not another connection of the same peer. They end when the connection does, when the person
//! locks the route again, or when the same connection answers anew. No account is made, read or changed.
//!
//! A session a connection starts (it names the connection in `initialize`) reaches the route through that connection's lease: the
//! programs it starts get their proxy settings from it and the host's own requests for the session leave by it. The session's
//! use is taken away when the connection locks the route, answers anew or ends: each network made from the lease is revoked, so
//! the session's next request is refused.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "locks are std's"
)]

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak};

use batey_net::network::Network;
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

    /// The link the connection is, as a session names it.
    pub(crate) const fn link(&self) -> u64 {
        self.link
    }

    /// The scope a lease of this connection is opened under, which no other use of a route has.
    fn scope(&self) -> String {
        format!("connection:{}/{}", self.peer, self.link)
    }

    fn key(&self, route: &str) -> (String, u64, String) {
        (self.peer.clone(), self.link, route.to_owned())
    }
}

/// What takes an unlocked lease away from the sessions that use it: every network made from the lease is registered here, and
/// revoking it refuses their next request.
#[derive(Default)]
pub(crate) struct Revocation {
    revoked: AtomicBool,
    networks: Mutex<Vec<Weak<Network>>>,
}

impl Revocation {
    /// Has `network` follow the lease: revoked with it, at once when it already is.
    pub(crate) fn watch(&self, network: &Arc<Network>) {
        self.networks
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(Arc::downgrade(network));
        if self.revoked.load(Ordering::SeqCst) {
            network.revoke();
        }
    }

    fn revoke(&self) {
        self.revoked.store(true, Ordering::SeqCst);
        let networks =
            core::mem::take(&mut *self.networks.lock().unwrap_or_else(PoisonError::into_inner));
        for network in networks.iter().filter_map(Weak::upgrade) {
            network.revoke();
        }
    }
}

/// What a connection holds for one route: the answer, kept sealed until it is revoked, and the lease it opened.
struct Entry {
    _answer: Zeroizing<String>,
    /// What the route was made of when the person answered: the answer opens no other.
    definition: String,
    resolved: Resolved,
    revocation: Arc<Revocation>,
}

impl Entry {
    /// The lease for one more user, a session of the connection: it shares the lease and is taken away with it.
    fn again(&self) -> Resolved {
        let mut again = Resolved::of(
            Arc::clone(&self.resolved.network),
            self.resolved.settings.clone(),
        );
        again.per_session = true;
        again.hold = self.resolved.hold.as_ref().map(super::Hold::again);
        again.revocation = Some(Arc::clone(&self.revocation));
        again
    }
}

impl Drop for Entry {
    fn drop(&mut self) {
        self.revocation.revoke();
    }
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
        .catalog()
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
    let definition = state.definition_text(name);
    let resolved = resolve_with(state, name, &scope, Some(&answer))?;
    let revocation = Arc::new(Revocation::default());
    revocation.watch(&resolved.network);
    // The previous answer of this connection for this route ends with its lease, and so does the use sessions made of it. Ending
    // a lease may take a moment, so it is done once the lock is let go.
    let previous = entries().insert(
        owner.key(name),
        Entry {
            _answer: answer,
            definition,
            resolved,
            revocation,
        },
    );
    drop(previous);
    Ok(())
}

/// The route `name` for a session `owner`'s connection started: the lease that connection unlocked, never one another did, nor one
/// of the route as it was before canoa.cfg made it another. Sessions under way keep that one.
///
/// # Errors
///
/// The connection has not unlocked the route `state` has.
pub(super) fn resolve_for(state: &State, owner: &Owner, name: &str) -> Result<Resolved, String> {
    let definition = state.definition_text(name);
    match entries().get(&owner.key(name)) {
        Some(entry) if entry.definition == definition => Ok(entry.again()),
        Some(_) => Err(format!(
            "route {name}: it has changed since it was unlocked on this connection, so it asks to be unlocked again"
        )),
        None => Err(format!(
            "route {name}: it asks to be unlocked, and nobody has unlocked it on this connection"
        )),
    }
}

/// Takes the route `name` back from `owner`: its answer is forgotten and its lease ends. Whether it was unlocked.
pub(crate) fn lock(owner: &Owner, name: &str) -> bool {
    let held = entries().remove(&owner.key(name));
    held.is_some()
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

/// Whether `owner` has the route `name` unlocked, as `config` defines it.
pub(crate) fn is_unlocked(
    config: &Config,
    catalog: &RouteCatalog,
    owner: &Owner,
    name: &str,
) -> bool {
    network_of(config, catalog, owner, name).is_some()
}

/// The network of the lease `owner` unlocked for the route `name` that `config` defines.
pub(crate) fn network_of(
    config: &Config,
    catalog: &RouteCatalog,
    owner: &Owner,
    name: &str,
) -> Option<Arc<Network>> {
    // Asked only for a name this connection holds, since a provider may have to look for the route.
    if !entries().contains_key(&owner.key(name)) {
        return None;
    }
    let state = State::over(config, catalog.clone());
    resolve_for(&state, owner, name)
        .ok()
        .map(|resolved| resolved.network)
}

#[cfg(test)]
pub(crate) mod tests;

#[cfg(test)]
mod session_tests;
