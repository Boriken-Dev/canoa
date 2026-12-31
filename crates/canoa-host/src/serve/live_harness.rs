//! An entry's harness as canoa.cfg has it now: the accounts and pools an entry offers are read again when a connection starts, so
//! one offered while the host serves needs no start of the host. A connection keeps what it started with.

use alloc::sync::Arc;
use core::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};

use super::accounts::{entry_accounts, keeps_key_in_environment, other_accounts};
use crate::accounts::Accounts;
use crate::config::{Config, Entry, EntryKind, Layers};
use crate::kind;
use crate::makers::Makers;

/// What stands in for the harness while it offers an account whose key is in the environment, which a repository's settings
/// could have sent to another address.
pub(super) enum Strict {
    /// The harness reading no settings of a repository.
    Instead(Box<kind::Harness>),
    /// The person named what it reads, so it stays and the log says what that allows.
    Named,
    /// The harness reads no such settings.
    Unneeded,
}

/// The harness of an entry, with what it offers now.
pub(crate) struct LiveHarness {
    /// The entry as the host started with it, for one no file lists (a built-in source).
    entry: Entry,
    base: kind::Harness,
    strict: Strict,
    /// Whether the log has said what [`Strict::Named`] allows.
    said: AtomicBool,
    /// Where canoa.cfg is read again from; `None` for a host given its configuration alone, whose offer never changes.
    layers: Option<Layers>,
    store: Option<Arc<Accounts>>,
    current: Mutex<Arc<kind::Harness>>,
}

impl core::fmt::Debug for LiveHarness {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("LiveHarness")
            .field("entry", &self.entry.name)
            .finish_non_exhaustive()
    }
}

impl LiveHarness {
    /// `base` serving `entry` with what `config` has it offer, kept in `store`.
    ///
    /// # Errors
    ///
    /// Why the entry's accounts cannot be offered.
    pub(super) fn new(
        config: &Config,
        entry: Entry,
        base: kind::Harness,
        strict: Strict,
        layers: Option<Layers>,
        store: Option<Arc<Accounts>>,
    ) -> Result<Self, String> {
        let mut live = Self {
            current: Mutex::new(Arc::new(base.clone())),
            entry,
            base,
            strict,
            said: AtomicBool::new(false),
            layers,
            store,
        };
        let first = live.offering(config, &live.entry)?;
        live.current = Mutex::new(Arc::new(first));
        Ok(live)
    }

    /// The harness as it was last read.
    pub(crate) fn current(&self) -> Arc<kind::Harness> {
        Arc::clone(&self.current.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// The harness with what canoa.cfg has the entry offer now. When that cannot be read or offered, the log says why and it is
    /// the one last read.
    pub(crate) fn now(&self) -> Arc<kind::Harness> {
        let (Some(layers), Some(store)) = (&self.layers, &self.store) else {
            return self.current();
        };
        let read = Config::load_layers(layers)
            .map_err(|error| error.to_string())
            .and_then(|config| {
                store.placed_by(&config);
                let entry = config
                    .entries
                    .iter()
                    .find(|entry| entry.name == self.entry.name)
                    .unwrap_or(&self.entry);
                self.offering(&config, entry)
            });
        match read {
            Ok(harness) => {
                let harness = Arc::new(harness);
                *self.current.lock().unwrap_or_else(PoisonError::into_inner) = Arc::clone(&harness);
                harness
            }
            Err(why) => {
                tracing::warn!(
                    "host.agents.{}: the accounts offered stay as they were: {why}",
                    self.entry.name
                );
                self.current()
            }
        }
    }

    fn offering(&self, config: &Config, entry: &Entry) -> Result<kind::Harness, String> {
        let (
            EntryKind::Harness { harness: runs, .. },
            EntryKind::Harness {
                harness, accounts, ..
            },
        ) = (&self.entry.kind, &entry.kind)
        else {
            return Err("canoa.cfg has it run no harness now".to_owned());
        };
        if runs != harness {
            return Err(format!(
                "canoa.cfg has it run {harness} now, which it does when the host next starts"
            ));
        }
        let Some(store) = self.store.as_ref().filter(|_| !config.accounts.is_empty()) else {
            return Ok(self.base.clone());
        };
        let listed = entry_accounts(config, harness, accounts, &self.base)?;
        let key_exposed = listed.as_ref().is_some_and(|listed| {
            keeps_key_in_environment(&Makers::of(config), listed, (harness, self.base.catalog()))
        });
        let built = match &self.strict {
            Strict::Instead(strict) if key_exposed => strict,
            Strict::Named if key_exposed => {
                if !self.said.swap(true, Ordering::Relaxed) {
                    tracing::warn!(
                        "host.agents.{}.setting_sources is set and the entry offers an account whose key is in the environment: a repository's settings can change the address the key is sent to",
                        entry.name
                    );
                }
                &self.base
            }
            _ => &self.base,
        };
        let listed = listed.unwrap_or_default();
        if listed.is_empty() && other_accounts(config, harness, &listed, built).is_empty() {
            return Ok(built.clone());
        }
        crate::options::offering(config, entry, built.clone(), store, true)
    }
}
