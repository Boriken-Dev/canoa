//! `secret`: the value of one secret of the host's store, handed to a provider that asked its reach for it, and what decides which
//! secrets a scope may ask for.
//!
//! The rule is the host's, made where the reach was lent, so a provider cannot name its way to a secret it was not given:
//!
//! - A scope may read the secrets it owns. An account owns the ids its settings name: a `{secret:ID}` anywhere in a text value, and
//!   a text value under a member whose name ends in `_secret` (a route's `password_secret`). The host scope and a session own none.
//! - Any other id is allowed only when `[host.secrets.ID] share_with` names the scope (`host`, `account:NAME`, `session:ID`, or
//!   `account:*`, `session:*`, `*`). There is no default grant.
//! - An id the scope may not read, and an id the store holds nothing under, answer alike: `not_found: no secret ID`. The store is not
//!   asked for an id the scope may not read, so a refusal never says whether it is locked or set.
//! - An id the scope may read whose store is locked answers `locked: ...`, and one whose store did not answer `unavailable: ...`,
//!   in the store's own words. The host opens a locked store with what it already holds and never asks the person from inside a call.
//!
//! The value is a [`Secret`]: wiped when dropped, `[redacted]` in `Debug`. Nothing here writes it, or what it was read from, to a log.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "the access table is shared between threads"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, PoisonError, RwLock};

use canoa::environment::files::{self, word};
use canoa::reach::{self as kind, ReachScope, secret_word};
use coqui_acp_api::guatiao::Secret;
use coqui_acp_api::guatiao::library::ProviderError;
use indexmap::IndexMap;
use serde_json::Value;

use super::Reach;
use super::egress::scope_key;
use crate::config::{Config, SecretConfig};

/// Who may read which secret, from what canoa.cfg says. It holds ids and scopes, never a value.
#[derive(Debug, Default)]
pub(crate) struct Access {
    /// `[host.secrets.ID]`.
    shares: IndexMap<String, SecretConfig>,
    /// The ids each account's settings name, by the account's id.
    owned: BTreeMap<String, BTreeSet<String>>,
    /// The name of each account, by its id: a scope names an account by id and canoa.cfg by name, and either may be written.
    names_of_ids: BTreeMap<String, String>,
}

/// The secret ids a settings value names: each `{secret:ID}` in a text, and a text under a member whose name ends in `_secret`.
fn named_in(value: &Value, member: Option<&str>, found: &mut BTreeSet<String>) {
    match value {
        Value::String(text) => {
            if member.is_some_and(|name| name.ends_with("_secret")) && !text.is_empty() {
                found.insert(text.clone());
            }
            let mut rest = text.as_str();
            while let Some(start) = rest.find("{secret:") {
                rest = &rest[start + "{secret:".len()..];
                let Some(end) = rest.find('}') else { break };
                if end > 0 {
                    found.insert(rest[..end].to_owned());
                }
                rest = &rest[end..];
            }
        }
        Value::Array(items) => items.iter().for_each(|item| named_in(item, member, found)),
        Value::Object(map) => map
            .iter()
            .for_each(|(name, item)| named_in(item, Some(name), found)),
        _ => {}
    }
}

impl Access {
    /// What `config` says.
    pub(crate) fn of(config: &Config) -> Self {
        let mut owned = BTreeMap::new();
        let mut names_of_ids = BTreeMap::new();
        for (name, account) in &config.accounts {
            names_of_ids.insert(account.id.clone(), name.clone());
            if let Some(settings) = &account.settings {
                let mut found = BTreeSet::new();
                for (member, value) in &settings.to_json() {
                    named_in(value, Some(member), &mut found);
                }
                owned.insert(account.id.clone(), found);
            }
        }
        Self {
            shares: config.secrets_shared.clone(),
            owned,
            names_of_ids,
        }
    }

    /// Whether the person shared the secret `id` with the scope `key` (`host`, `account:ID` or `session:ID`).
    fn shared(&self, key: &str, id: &str) -> bool {
        let Some(secret) = self.shares.get(id) else {
            return false;
        };
        // A scope names an account by its id and canoa.cfg by its name: either may be written.
        let by_name = key
            .strip_prefix("account:")
            .and_then(|account| self.names_of_ids.get(account))
            .map(|name| format!("account:{name}"));
        secret.shared_with(key) || by_name.is_some_and(|key| secret.shared_with(&key))
    }

    /// Whether a call made for `scope` may read the secret `id`.
    pub(crate) fn may_read(&self, scope: &ReachScope, id: &str) -> bool {
        if id.is_empty() {
            return false;
        }
        let owns = scope.kind == "account"
            && scope
                .name
                .as_deref()
                .and_then(|account| self.owned.get(account))
                .is_some_and(|ids| ids.contains(id));
        owns || self.shared(&scope_key(scope), id)
    }
}

/// What the host holds of who may read which secret, replaced by each [`install`].
static STATE: RwLock<Option<Arc<Access>>> = RwLock::new(None);

#[cfg(test)]
std::thread_local! {
    /// The table a test names for its own thread, which [`current`] reads before the process's.
    static NAMED: core::cell::RefCell<Option<Arc<Access>>> = const { core::cell::RefCell::new(None) };
}

/// Makes `access` the table of the calling thread's test, until the guard drops.
#[cfg(test)]
pub(crate) fn naming(access: Access) -> NamedGuard {
    NAMED.with(|named| *named.borrow_mut() = Some(Arc::new(access)));
    NamedGuard
}

#[cfg(test)]
pub(crate) struct NamedGuard;

#[cfg(test)]
impl Drop for NamedGuard {
    fn drop(&mut self) {
        NAMED.with(|named| *named.borrow_mut() = None);
    }
}

/// Makes what `config` says the table every reach lent from now on asks.
pub(crate) fn install(config: &Config) {
    *STATE.write().unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(Access::of(config)));
}

fn current() -> Arc<Access> {
    #[cfg(test)]
    if let Some(named) = NAMED.with(|named| named.borrow().clone()) {
        return named;
    }
    STATE
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
        .unwrap_or_default()
}

fn missing(id: &str) -> ProviderError {
    files::failure(word::NOT_FOUND, &format!("no secret {id}"))
}

/// The refusal for a store that could not be read, in the store's words (which hold no value).
fn unreadable(why: &str) -> ProviderError {
    let word = if why.to_ascii_lowercase().contains("locked") {
        secret_word::LOCKED
    } else {
        secret_word::UNAVAILABLE
    };
    kind::failure(word, why)
}

impl Reach {
    /// The secret `id` for this call, or `not_found` when the scope may not read it.
    pub(super) fn secret_for(&self, id: &str) -> Result<Secret<String>, ProviderError> {
        self.shared.live()?;
        if !current().may_read(&self.scope, id) {
            return Err(missing(id));
        }
        match crate::stored_secrets::read(id) {
            Ok(Some(value)) => Ok(Secret::new(String::clone(&value))),
            Ok(None) => Err(missing(id)),
            Err(why) => Err(unreadable(&why)),
        }
    }
}

/// [`named_in`] over an object's members, for a test.
#[cfg(test)]
pub(super) fn named_in_for_test(value: &Value, found: &mut BTreeSet<String>) {
    if let Value::Object(map) = value {
        for (member, item) in map {
            named_in(item, Some(member), found);
        }
    }
}
