//! The vault as a connection layer reaches it: the narrow `canoa::connection_layer::Vault` over the host's own, which accounts keep
//! their credentials in whether or not any layer is carried. What the person's page lists, reads, forgets, sets up and unlocks is
//! answered here; what the layer decides (which parameters, which form to put) is the layer's.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "the clock and locks are std's"
)]

use std::sync::Arc;
use std::time::Duration;

use canoa::connection_layer::{
    Keep, NearbyVault, PASSWORD_AGAIN_FIELD, PASSWORD_FIELD, Unlocking, VALUE_FIELD,
    Vault as VaultSeam, VaultError,
};
use canoa::settings_section::SECRET_PLACEHOLDER;
use serde::Serialize;
use serde_json::{Map, Value, json};
use zeroize::Zeroizing;

use super::builtin::{FILE, SYSTEM};
use super::prompt::{self, KeepChoice};
use super::settings::Entry;
use super::vault::{EntryLock, Opened, Row, Unread, Vault};
use crate::control::Files;

/// One discovered entry of `secrets/providers`, in the shape of a configured one with the fields it has no value for null.
#[derive(Debug, Serialize)]
struct FoundEntry {
    name: String,
    kind: &'static str,
    origin: &'static str,
    capabilities: Vec<String>,
    provider: String,
    title: Option<String>,
    keep: Option<String>,
    settings: Option<Value>,
    lock: Option<Value>,
    unlock_with: Option<String>,
    from: Map<String, Value>,
}

/// The host's vault, and the files whose `[secrets]` section its entries are written to.
pub(crate) struct Seam {
    vault: Arc<Vault>,
    files: Arc<Files>,
}

impl Seam {
    pub(crate) fn new(vault: Arc<Vault>, files: Arc<Files>) -> Arc<Self> {
        Arc::new(Self { vault, files })
    }

    /// The keeps a value may be given when the person types it: every one but the provider's own store, which is the entry's.
    fn typed_keeps(&self) -> Vec<KeepChoice> {
        self.vault
            .keeps()
            .into_iter()
            .filter(|keep| keep.id() != "store")
            .map(|keep| KeepChoice {
                id: keep.id().to_owned(),
                title: keep.label().to_owned(),
            })
            .collect()
    }
}

/// Whether `provider` is the operating system's store on a computer that has none: it is neither offered nor listed.
fn is_off(provider: &str, system: &Result<(), String>) -> bool {
    provider == SYSTEM && system.is_err()
}

/// The entries of `unread` the page says it could not read: those it lists.
fn said_unread<'a>(
    unread: &'a [Unread],
    entries: &[(String, Entry)],
    system: &Result<(), String>,
) -> Vec<&'a Unread> {
    let is_listed = |name: &str| {
        let mut entries = entries.iter();
        !entries.any(|(entry, of)| entry == name && is_off(&of.provider, system))
    };
    let unread = unread.iter();
    unread.filter(|each| is_listed(&each.provider)).collect()
}

/// The section of canoa.cfg the person's page writes.
const SECTION: &str = "secrets";

impl VaultSeam for Seam {
    fn max_wait(&self) -> Duration {
        self.vault.max_wait()
    }

    fn keeps(&self) -> Vec<Keep> {
        self.vault
            .keeps()
            .into_iter()
            .map(|keep| Keep {
                id: keep.id().to_owned(),
                label: keep.label().to_owned(),
            })
            .collect()
    }

    fn recall(&self, session: &str, name: &str) -> Option<Zeroizing<Vec<u8>>> {
        self.vault.recall(session, name)
    }

    fn remember(
        &self,
        session: Option<&str>,
        field: &str,
        value: &[u8],
        keep: &str,
    ) -> Result<(), String> {
        self.vault.remember(session, field, value, keep)
    }

    fn end_session(&self, session: &str) {
        self.vault.end_session(session);
    }

    fn list(&self) -> Value {
        let listing = self.vault.listing();
        let system = crate::accounts::store::os_store();
        let unread = said_unread(&listing.unread, &self.vault.entries(), &system);
        json!({
            "secrets": listing.rows.iter().map(Row::json).collect::<Vec<_>>(),
            "unread": unread,
            "keeps": self.vault.keeps().into_iter().map(|keep| json!({"id": keep.id(), "label": keep.label()})).collect::<Vec<_>>(),
        })
    }

    /// The providers this host offers and the entries the settings hold. The operating system's store is left out where it does not
    /// answer, with why, and the sealed files say they are what `auto` keeps in its place.
    fn providers(&self) -> Value {
        let vault = &self.vault;
        let system = crate::accounts::store::os_store();
        let off = |provider: &str| is_off(provider, &system);
        let all = vault.providers();
        let listed = all.iter().filter(|each| !off(&each.id));
        // What a configured entry can do is what its provider says of itself; a discovered one says its own.
        let abilities = |provider: &str| -> Vec<&'static str> {
            let Some(info) = all
                .iter()
                .find(|each| each.id == provider)
                .map(|each| &each.info)
            else {
                return Vec::new();
            };
            [
                (info.can_store, "store"),
                (info.can_list, "list"),
                (info.needs_person, "needs_person"),
                (info.can_lock, "lock"),
            ]
            .into_iter()
            .filter_map(|(has, word)| has.then_some(word))
            .collect()
        };
        // An entry's settings are answered as its provider's schema allows: a secret it marks, at any depth, is the placeholder, and a
        // value the schema does not describe is hidden whole, so a secret written by hand into canoa.cfg is never echoed.
        let shown = |entry: &super::settings::Entry| -> Map<String, Value> {
            let hidden = || {
                entry
                    .config
                    .keys()
                    .map(|key| (key.clone(), Value::String(SECRET_PLACEHOLDER.to_owned())))
                    .collect()
            };
            all.iter()
                .find(|each| each.id == entry.provider)
                .and_then(|each| each.schema.as_ref())
                .map_or_else(hidden, |schema| {
                    schema.redact(&entry.config).unwrap_or_else(|_| hidden())
                })
        };
        let locks = vault.locks();
        let known_as = vault.known_as();
        let mut entries: Vec<Value> = vault.entries().into_iter().filter(|(_, entry)| !off(&entry.provider)).map(|(name, entry)| json!({
            "name": name, "kind": "secret_provider", "origin": "configured", "capabilities": abilities(&entry.provider),
            "provider": entry.provider, "keep": entry.keep.id(),
            "settings": shown(&entry),
            "lock": locks.get(&name).map(EntryLock::json),
            "known_as": known_as.get(&name),
            "unlock_with": entry.unlock_with.as_ref().map(|taken| format!("{}:{}", taken.entry, taken.name)),
            "from": entry.from.iter().map(|(setting, taken)| (
                setting.clone(), json!({"entry": taken.entry, "name": taken.name}),
            )).collect::<Map<String, Value>>(),
        })).collect();
        // What a provider finds on this computer comes after the configured entries and never repeats one; it shows an id, a kind
        // and capabilities, with no settings and no value.
        entries.extend(
            vault
                .discovered()
                .into_iter()
                .filter(|found| !off(&found.provider))
                .map(|found| {
                    let row = FoundEntry {
                        name: found.id,
                        kind: "secret_provider",
                        origin: "discovered",
                        capabilities: found.capabilities,
                        provider: found.provider,
                        title: found.title,
                        keep: None,
                        settings: None,
                        lock: None,
                        unlock_with: None,
                        from: Map::new(),
                    };
                    serde_json::to_value(row).unwrap_or(Value::Null)
                }),
        );
        json!({
            "providers": listed.map(|each| {
                let mut shown = each.json();
                if vault.finds_nearby(&each.id) {
                    shown["nearby"] = if vault.looks_nearby() { "always" } else { "asked" }.into();
                }
                if each.id == FILE && let Err(why) = &system {
                    let note = format!(
                        "On this host `auto` keeps accounts and remembered secrets here, because {why}."
                    );
                    shown["description"] = json!(match &each.info.description {
                        Some(text) => format!("{text} {note}"),
                        None => note,
                    });
                }
                shown
            }).collect::<Vec<_>>(),
            "entries": entries,
            "system_store": match &system {
                Ok(()) => json!({"available": true}),
                Err(why) => json!({"available": false, "why": why}),
            },
        })
    }

    fn configure(&self, name: &str, table: Option<Map<String, Value>>) -> Result<(), String> {
        let vault = &self.vault;
        self.files
            .hidden_update(SECTION, |current| {
                let mut section = current.as_object().cloned().unwrap_or_default();
                let mut providers = section
                    .get("providers")
                    .and_then(Value::as_object)
                    .cloned()
                    .unwrap_or_default();
                match table {
                    Some(table) => {
                        providers.insert(name.to_owned(), Value::Object(table));
                    }
                    None => {
                        if providers.remove(name).is_none() {
                            return Err(format!("there is no provider entry {name} to remove"));
                        }
                    }
                }
                if providers.is_empty() {
                    section.remove("providers");
                } else {
                    section.insert("providers".to_owned(), Value::Object(providers));
                }
                let next = Value::Object(section);
                vault
                    .check_section(&next)
                    .map_err(|why| format!("those settings cannot be used: {why}"))?;
                Ok(if next.as_object().is_some_and(Map::is_empty) {
                    Value::Null
                } else {
                    next
                })
            })
            .map_err(|(_, why)| why)
    }

    fn nearby(&self, wait: Option<Duration>) -> Result<Vec<NearbyVault>, String> {
        self.vault.nearby(wait)
    }

    fn look_nearby(&self, always: bool) -> Result<(), String> {
        self.files
            .hidden_update(SECTION, |current| {
                let mut section = current.as_object().cloned().unwrap_or_default();
                if always {
                    section.insert("look_nearby".to_owned(), Value::Bool(true));
                } else {
                    section.remove("look_nearby");
                }
                Ok(if section.is_empty() {
                    Value::Null
                } else {
                    Value::Object(section)
                })
            })
            .map_err(|(_, why)| why)
    }

    fn reveal(&self, provider: &str, name: &str) -> Result<Option<Zeroizing<String>>, String> {
        Ok(self
            .vault
            .reveal(provider, name)?
            .map(|value| crate::control::settings_sections::shown_to_person(name, value)))
    }

    fn forget(&self, provider: &str, name: &str) -> Result<bool, String> {
        self.vault.forget(provider, name)
    }

    /// The form that asks for a value: the value, and how long to keep it when the provider does not keep it itself.
    fn set_form(&self, provider: &str) -> Result<String, VaultError> {
        let keeps_itself = self
            .vault
            .entries()
            .into_iter()
            .find(|(entry, _)| entry == provider)
            .and_then(|(_, entry)| {
                self.vault
                    .providers()
                    .into_iter()
                    .find(|each| each.id == entry.provider)
            })
            .ok_or_else(|| VaultError::NotFound(format!("there is no provider entry {provider}")))?
            .info
            .can_store;
        let keeps = (!keeps_itself).then(|| self.typed_keeps());
        prompt::form((VALUE_FIELD, "Value"), None, keeps.as_deref()).map_err(VaultError::Refused)
    }

    fn set(&self, provider: &str, name: &str, value: &[u8], keep: &str) -> Result<(), String> {
        self.vault.set(provider, name, value, keep)
    }

    fn unlock(&self, provider: &str) -> Result<Unlocking, VaultError> {
        let Some(lock) = self.vault.lock_of(provider) else {
            let why = format!("{provider} is not a provider entry that can be locked");
            return Err(
                if self
                    .vault
                    .entries()
                    .iter()
                    .any(|(name, _)| name == provider)
                {
                    VaultError::Refused(why)
                } else {
                    VaultError::NotFound(why)
                },
            );
        };
        match self.vault.open_quietly(provider) {
            Ok(Opened::Yes) => return Ok(Unlocking::Done),
            Err(why) => return Err(VaultError::Refused(why)),
            Ok(Opened::NeedsSecret) => {}
        }
        if !lock.takes_secret {
            return self
                .vault
                .unlock_by_prompt(provider)
                .map(|()| Unlocking::Done)
                .map_err(VaultError::Refused);
        }
        // The password, and how long to keep it so that the entry is opened again without asking if it locks again. Keeping it
        // "once" keeps nothing, which is all a store that stays unlocked needs.
        let keeps = self.typed_keeps();
        if lock.makes_store {
            return prompt::form(
                (PASSWORD_FIELD, "New password"),
                Some((PASSWORD_AGAIN_FIELD, "The same password again")),
                Some(&keeps),
            )
            .map(Unlocking::Making)
            .map_err(VaultError::Refused);
        }
        prompt::form((PASSWORD_FIELD, "Password"), None, Some(&keeps))
            .map(Unlocking::Password)
            .map_err(VaultError::Refused)
    }

    fn unlock_typed(&self, provider: &str, secret: &str, keep: &str) -> Result<(), String> {
        let secret = Zeroizing::new(secret.to_owned());
        self.vault.unlock_typed(provider, &secret, keep)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::super::settings::Keep as Kept;
    use super::*;

    #[test]
    fn a_store_this_computer_does_not_have_is_not_said_to_be_unread_and_one_that_is_shut_is() {
        let entry = |provider: &str| Entry {
            provider: provider.to_owned(),
            keep: Kept::Once,
            config: Map::new(),
            from: BTreeMap::new(),
            unlock_with: None,
        };
        let entries = [
            ("system".to_owned(), entry(SYSTEM)),
            ("mine".to_owned(), entry(FILE)),
        ];
        let unread = ["system", "mine"].map(|name| Unread {
            provider: name.to_owned(),
            why: "it is shut".to_owned(),
        });
        let said = |system: Result<(), String>| {
            let said = said_unread(&unread, &entries, &system);
            said.iter()
                .map(|each| each.provider.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(said(Err("no session bus".to_owned())), ["mine"]);
        assert_eq!(said(Ok(())), ["system", "mine"]);
    }
}
