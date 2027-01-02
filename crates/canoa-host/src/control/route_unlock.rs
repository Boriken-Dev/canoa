//! `routes/unlock`, `routes/lock`, and what `routes/list` and `routes/test` say of a route that asks to be unlocked.
//!
//! The answer a person gives to a route's unlock belongs to the verified key that sent it and the link it came on, and nothing else
//! reads it: `routes/unlock` keeps the answer and the lease it opens for that link alone, `routes/lock` or the end of the link
//! revokes both, and no account is made, read or changed. The answer is never in an answer, a listing, a log or canoa.cfg.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "the control channel's replies are std's"
)]

use coqui_acp_api::guatiao::{FromValue, Secret};
use serde::Serialize;
use zeroize::Zeroizing;

use super::network_routes::{RouteList, TestParams, Tried};
use super::params::Refusal;
use super::{BAD_PARAMS, Caller, REFUSED};
use crate::config::Config;
use crate::network::routes::unlocks::{self, Owner};
use crate::network::routes::{self, RouteCatalog};

/// What `routes/unlock` takes.
#[derive(FromValue)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(super) struct UnlockParams {
    /// The route that asks.
    name: String,
    /// The person's answer to what it asks.
    answer: Secret<String>,
}

/// What `routes/lock` takes.
#[derive(FromValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(super) struct LockParams {
    /// The route to take back.
    name: String,
}

/// `routes/unlock`.
#[derive(Debug, Serialize)]
pub(super) struct Unlocked {
    name: String,
    unlocked: bool,
    /// The link this connection is, which a session names in `initialize` (`dev.boriken.canoa/link`) to reach the route through it.
    link: u64,
}

/// `routes/lock`.
#[derive(Debug, Serialize)]
pub(super) struct Locked {
    name: String,
    /// Whether this connection held an unlock.
    was_unlocked: bool,
}

/// The connection a request belongs to: the verified key (or this process's own link) and the link it came on.
///
/// # Errors
///
/// The request came on no link, so there is no connection for an unlock to belong to.
pub(super) fn owner_of(caller: &Caller) -> Result<Owner, Refusal> {
    let link = super::link::current().ok_or((
        REFUSED,
        "an unlock belongs to the connection that answers it, and this request came on none"
            .to_owned(),
    ))?;
    Ok(Owner::new(caller.key().unwrap_or("owner"), link))
}

/// `routes/unlock` `{"name", "answer"}`: the provider judges the answer with nothing started, then the route opens for this
/// connection alone. Refused in the provider's words, which hold no value; a refused answer leaves what the connection had.
pub(super) fn unlock(
    config: &Config,
    catalog: &RouteCatalog,
    caller: &Caller,
    asked: UnlockParams,
) -> Result<Unlocked, Refusal> {
    let UnlockParams { name, answer } = asked;
    let owner = owner_of(caller)?;
    let answer = Zeroizing::new(answer.expose().clone());
    if answer.is_empty() {
        return Err((BAD_PARAMS, "answer is empty".to_owned()));
    }
    unlocks::unlock(config, catalog, &name, &owner, answer).map_err(|why| (REFUSED, why))?;
    Ok(Unlocked {
        name,
        unlocked: true,
        link: owner.link(),
    })
}

/// `routes/lock` `{"name"}`: this connection's answer is forgotten and its lease ends.
pub(super) fn lock(caller: &Caller, asked: LockParams) -> Result<Locked, Refusal> {
    let LockParams { name } = asked;
    let owner = owner_of(caller)?;
    let was_unlocked = unlocks::lock(&owner, &name);
    Ok(Locked { name, was_unlocked })
}

/// `routes/list`, with what this connection has unlocked.
pub(super) fn list(config: &Config, catalog: &RouteCatalog, caller: &Caller) -> RouteList {
    let owner = owner_of(caller).ok();
    let mut listed = super::network_routes::list_with(config, catalog, &|name| {
        owner
            .as_ref()
            .is_some_and(|owner| unlocks::is_unlocked(config, catalog, owner, name))
    });
    listed.link = owner.as_ref().map(Owner::link);
    listed
}

/// `routes/test`: a route that asks to be unlocked is tried over the lease this connection unlocked, never over one it did not.
pub(super) fn test(
    config: &Config,
    catalog: &RouteCatalog,
    caller: &Caller,
    asked: TestParams,
) -> Result<Tried, Refusal> {
    let owner = owner_of(caller).ok();
    let open = routes::opener(config);
    super::network_routes::test_over(config, asked, &|name| match &owner {
        _ if !routes::asks_unlock(catalog, config, name) => open(name),
        Some(owner) => routes::network_for(catalog, config, name, owner),
        None => Err(routes::locked_without_a_connection(name)),
    })
}
