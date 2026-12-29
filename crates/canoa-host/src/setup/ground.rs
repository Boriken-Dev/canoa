//! What a running host holds, for [`super::Setup`]: its secrets and canoa.cfg (through [`HostServices`]), the secret vault's locks,
//! the accounts and the daemons the host keeps.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "locks are std's"
)]

use std::sync::{Arc, OnceLock, Weak};

use canoa::config_store::{Changes, ConfigStore as _, Op, value_of};
use canoa::secret_provider::LockState;
use serde_json::{Value as Json, json};

use super::{Ground, Locked, Marks};
use crate::accounts::Accounts;
use crate::contributions::Declared;
use crate::daemons::{State, Supervisor};
use crate::secrets::vault::Vault;
use crate::services::HostServices;
use crate::stored_secrets::Book as _;

/// A host's ground: every part is optional, so a command that has only a home (`canoa setup`) holds what it has.
pub(crate) struct HostGround {
    services: Arc<HostServices>,
    vault: Option<Arc<Vault>>,
    accounts: Option<Arc<Accounts>>,
    daemons: OnceLock<Weak<Supervisor>>,
}

impl HostGround {
    /// The ground of the host whose secrets and canoa.cfg `services` reach.
    pub(crate) fn new(
        services: Arc<HostServices>,
        vault: Option<Arc<Vault>>,
        accounts: Option<Arc<Accounts>>,
    ) -> Arc<Self> {
        Arc::new(Self {
            services,
            vault,
            accounts,
            daemons: OnceLock::new(),
        })
    }

    /// The daemons whose states say what is kept stopped.
    pub(crate) fn watching(&self, daemons: &Arc<Supervisor>) {
        let _ = self.daemons.set(Arc::downgrade(daemons));
    }

    fn change(&self, op: Op) -> Result<(), String> {
        let layers = self
            .services
            .layers()
            .ok_or_else(|| format!("this host has no {} to write", canoa::brand::CONFIG_FILE))?;
        crate::config_store::LayeredStore::of(&layers)
            .change(Changes::of(vec![op]), &crate::reach::host())
            .map(drop)
            .map_err(|error| error.message.to_string())
    }
}

impl Ground for HostGround {
    fn declared(&self) -> Vec<Declared> {
        crate::contributions::current().needs()
    }

    fn secret_held(&self, id: &str) -> bool {
        matches!(self.services.read(id), Ok(Some(_)))
    }

    fn setting_held(&self, path: &str) -> bool {
        crate::contributions::config_at(path).is_ok_and(|held| held.json.is_some())
    }

    fn locked(&self) -> Vec<Locked> {
        let Some(vault) = &self.vault else {
            return Vec::new();
        };
        let mut locked: Vec<Locked> = vault
            .locks()
            .into_iter()
            .filter(|(_, lock)| lock.state == LockState::Locked)
            .map(|(name, lock)| Locked {
                name,
                why: lock.why,
            })
            .collect();
        locked.sort_by(|a, b| a.name.cmp(&b.name));
        locked
    }

    fn unlocked(&self, name: &str) -> bool {
        let Some(vault) = &self.vault else {
            return false;
        };
        if !vault.entries().iter().any(|(each, _)| each == name) {
            return false;
        }
        // A provider that cannot be locked is open.
        vault
            .lock_of(name)
            .is_none_or(|lock| lock.state == LockState::Unlocked)
    }

    fn signed_in(&self, id: &str) -> bool {
        self.accounts.as_ref().is_some_and(
            |accounts| matches!(accounts.load(id), Ok(Some(record)) if !record.needs_sign_in),
        )
    }

    fn route_ready(&self, name: &str) -> bool {
        let Ok(config) = self.services.config_now() else {
            return false;
        };
        let catalog = crate::network::routes::RouteCatalog::of(&config);
        crate::network::routes::problems_of_named(&catalog, &config, name, "host").is_empty()
    }

    fn daemons(&self) -> Vec<(String, String)> {
        let Some(daemons) = self.daemons.get().and_then(Weak::upgrade) else {
            return Vec::new();
        };
        daemons
            .reports()
            .into_iter()
            .filter(|report| {
                matches!(
                    report.state,
                    State::Blocked(_) | State::Restarting { .. } | State::Failed(_)
                )
            })
            .map(|report| {
                (
                    format!("daemon:{}/{}", report.extension, report.name),
                    report.state.describe(),
                )
            })
            .collect()
    }

    fn has_config(&self) -> bool {
        // A host with no files of its own (a test's, an embedded one) has nowhere to record a first start, so it never is one.
        self.services
            .layers()
            .is_none_or(|layers| layers.own.exists())
    }

    fn marks(&self) -> Marks {
        let held = |path: &str| {
            crate::contributions::config_at(path)
                .ok()
                .and_then(|held| held.json)
                .and_then(|text| serde_json::from_str::<Json>(&text).ok())
        };
        Marks {
            done: held("setup.done") == Some(Json::Bool(true)),
            skipped: held("setup.skipped")
                .and_then(|list| {
                    list.as_array().map(|items| {
                        items
                            .iter()
                            .filter_map(|item| item.as_str().map(str::to_owned))
                            .collect()
                    })
                })
                .unwrap_or_default(),
        }
    }

    fn write_marks(&self, marks: &Marks) -> Result<(), String> {
        if marks.done {
            self.change(Op::set(["setup", "done"], value_of(&json!(true))))?;
        }
        if marks.skipped.is_empty() {
            return Ok(());
        }
        let skipped: Vec<&String> = marks.skipped.iter().collect();
        self.change(Op::set(["setup", "skipped"], value_of(&json!(skipped))))
    }

    fn put_secret(&self, id: &str, value: &str) -> Result<(), String> {
        self.services.write(id, value)
    }

    fn put_setting(&self, path: &str, value: &Json) -> Result<(), String> {
        self.change(Op::set(path.split('.'), value_of(value)))
    }

    fn unlock(&self, name: &str, secret: Option<&str>) -> Result<(), String> {
        let vault = self
            .vault
            .as_ref()
            .ok_or("this host has no secret stores to unlock")?;
        match secret {
            // Typed once, a slip of the hand would make a store nobody can open.
            Some(_) if vault.lock_of(name).is_some_and(|lock| lock.makes_store) => Err(format!(
                "{name} is not made yet: unlock it in Secrets, which asks for its new password twice"
            )),
            Some(secret) => vault.unlock_typed(name, secret, "once"),
            None => vault.unlock_by_prompt(name),
        }
    }
}
