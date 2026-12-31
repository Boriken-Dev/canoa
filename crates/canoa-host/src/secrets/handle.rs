//! Where the host keeps what other kinds give it to keep: a handle on one entry of `[secrets.providers]`, by name. The login of an
//! account, a session service's passwords and an extension's secrets are each one item of the vault the person chose, in the form
//! Guácara writes down for a login, so another program that shares the vault reads the same item.
//!
//! A handle always asks the vault and never the cache: a login that rotates is read as it is. Its words on failure name what failed
//! and never a value.

use alloc::sync::Arc;
use core::time::Duration;

use canoa_guacara::hold::{Held, Holding, Known, News};
use canoa_guacara::{GuacaraSecrets, Login, Trouble};
use coqui_acp_api::guatiao::Secret;

use super::vault::Vault;

/// The entry `entry` of `vault`.
#[derive(Clone)]
pub(crate) struct Handle {
    vault: Arc<Vault>,
    entry: String,
}

impl core::fmt::Debug for Handle {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Handle")
            .field("entry", &self.entry)
            .finish_non_exhaustive()
    }
}

impl Handle {
    /// The handle on `entry` of `vault`.
    pub(crate) fn new(vault: Arc<Vault>, entry: impl Into<String>) -> Self {
        Self {
            vault,
            entry: entry.into(),
        }
    }

    /// The entry's name.
    pub(crate) fn entry(&self) -> &str {
        &self.entry
    }

    /// Runs `call` on the vault, and once more when it was locked and what the host holds opens it.
    fn with<T>(&self, call: impl Fn(&GuacaraSecrets) -> Result<T, Trouble>) -> Result<T, Trouble> {
        let vault = self.vault.logins(&self.entry).map_err(Trouble::Failed)?;
        match call(&vault) {
            Err(Trouble::Locked(why)) => {
                if self.vault.opens_by_itself(&self.entry) {
                    call(&vault)
                } else {
                    Err(Trouble::Locked(why))
                }
            }
            answer => answer,
        }
    }

    pub(crate) fn read(&self, item: &str) -> Result<Option<Login>, Trouble> {
        self.with(|vault| vault.login(item))
    }

    pub(crate) fn keep(
        &self,
        item: &str,
        login: &Login,
        hold: Option<&Secret<String>>,
    ) -> Result<String, Trouble> {
        self.with(|vault| vault.keep_login(item, login, hold))
    }

    pub(crate) fn forget(&self, item: &str, hold: Option<&Secret<String>>) -> Result<(), Trouble> {
        self.with(|vault| vault.forget_login(item, hold))
    }

    /// Whether the vault keeps who uses an item. One that cannot be asked is taken to, so that the call that follows says why.
    pub(crate) fn can_hold(&self) -> bool {
        self.vault
            .logins(&self.entry)
            .map_or(true, |vault| vault.can_hold())
    }

    pub(crate) fn hold(&self, holding: &Holding, wait: Duration) -> Result<Held, Trouble> {
        self.with(|vault| vault.hold(holding.clone(), wait))
    }

    pub(crate) fn watch(&self, items: &[Known], wait: Duration) -> Result<Vec<News>, Trouble> {
        self.with(|vault| vault.watch(items.to_vec(), wait))
    }
}
