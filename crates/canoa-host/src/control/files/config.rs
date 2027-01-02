//! Read, validate and write `canoa.cfg` sections on the control channel (`config/*`).
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "files and locks are std's"
)]

use canoa::brand::CONFIG_FILE;
use std::path::Path;
use std::sync::PoisonError;

use canoa::config_store::{Changes, ConfigStore, Key, Op, json_of, value_of};

use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

use super::super::params::reply;
use super::{
    CHANGED, Files, GUARDED_SECTIONS, HOST, MAX_SECTION_BYTES, Outcome, REFUSED, SECTIONS, bad,
    refused, text_param,
};

/// The sections the host itself reads, which it takes up when it next starts.
const READ_AT_START: &[&str] = &["permissions", "usage"];

/// The keys of one `[connections.NAME]` table: where to connect and the peer's id, never a secret.
const CONNECTION_KEYS: &[&str] = &["kind", "address", "transport", "peer", "method"];

/// A name for the `[host]` table as the file holds it now: what a write names to say which table it was made from.
fn host_digest(table: Option<&Value>) -> String {
    let bytes = serde_json::to_vec(table.unwrap_or(&Value::Null)).unwrap_or_default();
    data_encoding::HEXLOWER.encode(&Sha256::digest(bytes))
}

/// The params of `config/get` that name several sections: `{"sections": ["appearance", "store"]}`.
#[derive(guatiao::FromValue)]
#[map(deny_unknown_fields)]
pub(crate) struct Several {
    pub(crate) sections: Vec<String>,
}

/// The answer to [`Several`]: each section's table, or null for one the file has none of.
#[derive(serde::Serialize)]
struct SeveralAnswer {
    sections: std::collections::BTreeMap<String, Option<Value>>,
    restart: bool,
}

impl Files {
    /// The store this host's configuration lives in, when it was given one a page may edit.
    pub(super) fn store(&self) -> Result<&dyn ConfigStore, (i32, String)> {
        self.store.as_ref().map(|kept| &*kept.0).ok_or_else(|| {
            (
                REFUSED,
                format!("this host was not started with a {CONFIG_FILE} a page may edit"),
            )
        })
    }

    /// Every table the person's own layer of the store holds.
    pub(super) fn own_tables(&self) -> Result<serde_json::Map<String, Value>, (i32, String)> {
        let store = self.store()?;
        let info = store.describe().map_err(store_failed)?;
        let own = info
            .writable()
            .ok_or_else(|| refused("the configuration has no layer to write"))?
            .to_owned();
        let snapshot = store.read(&crate::reach::host()).map_err(store_failed)?;
        let layer = snapshot
            .layers
            .iter()
            .find(|layer| layer.id == own)
            .ok_or_else(|| refused("the configuration's own layer is not there"))?;
        Ok(crate::format::unset(&layer.document)
            .filter(crate::format::is_table)
            .and_then(|document| {
                guatiao_serde::adapt::from_value::<serde_json::Map<String, Value>>(&document).ok()
            })
            .unwrap_or_default())
    }

    /// One section as every layer of the configuration holds it, lowest first, with each layer's label and whether it is the person's
    /// own. A layer with no such section gives null. A host with no configuration store gives none.
    pub(crate) fn layered_section(&self, section: &str) -> Vec<crate::store::layers::StoreLayer> {
        self.read_layers(section).unwrap_or_default()
    }

    /// [`Files::layered_section`], saying why when the configuration cannot be read.
    pub(crate) fn read_layers(
        &self,
        section: &str,
    ) -> Result<Vec<crate::store::layers::StoreLayer>, String> {
        let Some(store) = self.config_store() else {
            return Ok(Vec::new());
        };
        let why = |error: coqui_acp_api::guatiao::library::ProviderError| error.to_string();
        let info = store.describe().map_err(why)?;
        let snapshot = store.read(&crate::reach::host()).map_err(why)?;
        Ok(snapshot
            .layers
            .iter()
            .map(|layer| {
                let about = info.layers.iter().find(|each| each.id == layer.id);
                crate::store::layers::StoreLayer {
                    label: about.map_or_else(|| layer.id.clone(), |each| each.label.clone()),
                    own: about.is_some_and(|each| each.writable),
                    base: about
                        .and_then(|each| each.origin.as_deref())
                        .and_then(|file| std::path::Path::new(file).parent())
                        .map(std::path::Path::to_path_buf),
                    table: json_of(&layer.document)
                        .and_then(|document| document.get(section).cloned())
                        .unwrap_or(Value::Null),
                }
            })
            .collect())
    }

    /// One section as the layers of the configuration say it together: a table merged key by key, a higher layer's value winning.
    /// Only `[store]` has a merge of its own (`layers::layered`), since a catalog is replaced whole by its label; nothing is
    /// written from this, which is the person's own layer's alone.
    pub(crate) fn effective_store(&self) -> crate::store::layers::Table {
        let layers = self.layered_section("store");
        crate::store::layers::layered(&layers.iter().map(|layer| &layer.table).collect::<Vec<_>>())
    }

    /// `config/get`: one named section of the person's own canoa.cfg, as JSON, or null when it has none.
    pub(crate) fn config_get(&self, params: &Value) -> Outcome {
        let section = text_param(params, "section")?.ok_or_else(|| bad("section is needed"))?;
        Ok(reply(&SectionRow {
            section: section.to_owned(),
            value: self.section_value(section)?,
            restart: false,
        }))
    }

    /// `config/get` with `sections`: each named section as `config/get` answers one, from the file read once. A page that wants
    /// the whole configuration at its start asks once instead of once for each table.
    pub(crate) fn config_get_several(&self, asked: &Several) -> Outcome {
        for section in &asked.sections {
            readable_section(section)?;
        }
        let table = self.own_tables()?;
        let sections = asked
            .sections
            .iter()
            .map(|section| {
                let value = table
                    .get(section)
                    .and_then(|value| serde_json::to_value(value).ok());
                (section.clone(), value)
            })
            .collect();
        serde_json::to_value(SeveralAnswer {
            sections,
            restart: false,
        })
        .map_err(|error| (REFUSED, error.to_string()))
    }

    /// One named section of the person's own canoa.cfg, as JSON, or none when it has none. The tree is the person's own writing and
    /// is carried as it is.
    pub(crate) fn section_value(&self, section: &str) -> Result<Option<Value>, (i32, String)> {
        let section = readable_section(section)?;
        let table = self.own_tables()?;
        Ok(table
            .get(section)
            .and_then(|value| serde_json::to_value(value).ok()))
    }

    /// Refuses, for a key that may not read secrets, a `config/set` that changes an entry which names a saved secret.
    // typed-boundary: free-form a table of canoa.cfg, as the method that writes it takes it
    pub(crate) fn check_named_section(
        &self,
        rule: canoa::destination::Keep,
        params: &Value,
    ) -> Result<(), (i32, String)> {
        if rule != canoa::destination::Keep::Settings {
            return Ok(());
        }
        // The host's own table is no page's section: its caller has asked for the right to it already.
        let section = match text_param(params, "section")? {
            Some(HOST) => HOST,
            _ => section_of(params)?,
        };
        let held = self.hidden_section(section)?.unwrap_or(Value::Null);
        let next = params.get("value").unwrap_or(&Value::Null);
        canoa::destination::check_named(&json!({section: held}), &json!({section: next}))
            .map_err(|why| (REFUSED, why.wire()))
    }

    /// The same for writes by path: the `ops` of `config/change`, or the one `path` and `value` of `config/advanced_set`.
    // typed-boundary: free-form a table of canoa.cfg, as the method that writes it takes it
    pub(crate) fn check_named_ops(
        &self,
        rule: canoa::destination::Keep,
        params: &Value,
    ) -> Result<(), (i32, String)> {
        if rule != canoa::destination::Keep::Settings {
            return Ok(());
        }
        let held =
            serde_json::to_value(self.own_tables()?).map_err(|why| (REFUSED, why.to_string()))?;
        let mut next = held.clone();
        let ops = params
            .get("ops")
            .and_then(Value::as_array)
            .map_or_else(|| vec![params], |ops| ops.iter().collect());
        for op in ops {
            let path: Vec<&str> = op
                .get("path")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect();
            put_at(&mut next, &path, op.get("value").unwrap_or(&Value::Null));
        }
        canoa::destination::check_named(&held, &next).map_err(|why| (REFUSED, why.wire()))
    }

    /// `config/set`: replaces one named section of the person's own canoa.cfg with an object, or removes it with null. The file
    /// is written in the format it is in, after the host has read what it would hold.
    pub(crate) fn config_set(&self, params: &Value, guarded: bool) -> Outcome {
        let _one = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        self.config_set_held(params, guarded)
    }

    /// Reads one section, lets `change` make the section it should become, and writes that, all under the one lock that every
    /// write of canoa.cfg takes, so two writers never take each other's change out.
    pub(crate) fn config_update(
        &self,
        section: &str,
        guarded: bool,
        change: impl FnOnce(Value) -> Result<Value, String>,
    ) -> Result<(), (i32, String)> {
        let _one = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        let current = self.section_value(section)?.unwrap_or(Value::Null);
        let next = change(current).map_err(|why| (REFUSED, why))?;
        self.config_set_held(&json!({"section": section, "value": next}), guarded)
            .map(|_| ())
    }

    /// The names of the servers `[profile.mcp]` defines, which a page cannot read as a section.
    pub(crate) fn profile_mcp_names(&self) -> Vec<String> {
        self.own_tables()
            .ok()
            .and_then(|table| {
                table
                    .get("profile")?
                    .get("mcp")?
                    .as_object()
                    .map(|servers| servers.keys().cloned().collect())
            })
            .unwrap_or_default()
    }

    /// Where the person's canoa.cfg is, when this host has one a page may edit.
    pub(crate) fn config_file(&self) -> Option<&Path> {
        self.config.as_deref()
    }

    /// One table of canoa.cfg that no page edits through `config/set` (the host's own, such as the speech providers, which name
    /// programs and hold keys): `None` when the file or the table is not there.
    pub(crate) fn hidden_section(&self, section: &str) -> Result<Option<Value>, (i32, String)> {
        let table = self.own_tables()?;
        Ok(table
            .get(section)
            .and_then(|value| serde_json::to_value(value).ok()))
    }

    /// [`Files::config_update`] for a table `config/set` does not offer, under the same lock.
    pub(crate) fn hidden_update(
        &self,
        section: &str,
        change: impl FnOnce(Value) -> Result<Value, String>,
    ) -> Result<(), (i32, String)> {
        let _one = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        let current = self.hidden_section(section)?.unwrap_or(Value::Null);
        let next = change(current).map_err(|why| (REFUSED, why))?;
        self.write_section(section, &next).map(|_| ())
    }

    /// The tables of `section` (`speech`, `say`) as every layer of canoa.cfg says them together: a table is one entry whose name is
    /// its key, a higher layer's replacing a lower one's whole, and one whose `enabled` is false is left out. A host with one file
    /// reads that file alone; a write never reaches any but the person's own (`hidden_update`).
    pub(crate) fn layered_tables(
        &self,
        section: &str,
    ) -> Result<Vec<crate::assist::voice_tables::Merged>, (i32, String)> {
        Ok(self
            .layered_tables_all(section)?
            .into_iter()
            .filter(|each| !each.off)
            .collect())
    }

    /// [`Files::layered_tables`] with the tables the person's file turns off, `off`, which a page lists so they can be turned on.
    pub(crate) fn layered_tables_all(
        &self,
        section: &str,
    ) -> Result<Vec<crate::assist::voice_tables::Merged>, (i32, String)> {
        let own = self.hidden_section(section)?;
        let mut layers = self.layered_section(section);
        if layers.is_empty() {
            layers.push(crate::store::layers::StoreLayer {
                label: CONFIG_FILE.to_owned(),
                own: true,
                base: None,
                table: own.unwrap_or(Value::Null),
            });
        }
        Ok(crate::assist::voice_tables::merged(&layers))
    }

    /// Takes the table `name` out of the person's own `section`. A table only a lower layer gives is not the person's to take out,
    /// and the lower file is left as it is: the person's file then holds a table of that name with `enabled = false`, which
    /// replaces the lower one and hides it.
    pub(crate) fn remove_table(&self, section: &str, name: &str) -> Result<(), (i32, String)> {
        let held = self.layered_tables_all(section)?;
        if held.iter().any(|each| each.name == name && each.off) {
            // Already off: taking it out again would turn it on, which is `turn_on_table`'s to do.
            return Ok(());
        }
        let lower_only = held
            .into_iter()
            .any(|each| each.name == name && !each.is_own());
        let mine = self
            .hidden_section(section)?
            .is_some_and(|held| held.get(name).is_some());
        if !mine && !lower_only {
            return Ok(());
        }
        self.hidden_update(section, |current| {
            let mut map = current.as_object().cloned().unwrap_or_default();
            if map.remove(name).is_none() {
                let mut off = serde_json::Map::new();
                off.insert("enabled".to_owned(), Value::Bool(false));
                map.insert(name.to_owned(), Value::Object(off));
            }
            Ok(if map.is_empty() {
                Value::Null
            } else {
                Value::Object(map)
            })
        })
    }

    /// Turns on the table `name` the person's own `section` turned off: its `enabled = false` is taken out, and the table with it
    /// when that was all it said, so a lower layer's table shows through again. A table that says more keeps what it says. Nothing
    /// else is written, and no lower file ever is.
    pub(crate) fn turn_on_table(&self, section: &str, name: &str) -> Result<(), (i32, String)> {
        self.hidden_update(section, |current| {
            let mut map = current.as_object().cloned().unwrap_or_default();
            let Some(Value::Object(table)) = map.get_mut(name) else {
                return Ok(current);
            };
            if table.get("enabled") != Some(&Value::Bool(false)) {
                return Ok(current);
            }
            table.remove("enabled");
            if table.is_empty() {
                map.remove(name);
            }
            Ok(if map.is_empty() {
                Value::Null
            } else {
                Value::Object(map)
            })
        })
    }

    /// What this host's canoa.cfg keeps for each model of a library's Store type, by model id (`[<table>.models."<id>"]`): each an
    /// object of the settings the library's schema names. Empty when the host has no canoa.cfg or the table is not there.
    pub(crate) fn model_settings(&self, table: &str) -> serde_json::Map<String, Value> {
        self.own_tables()
            .ok()
            .and_then(|tables| {
                tables
                    .get(table)
                    .and_then(|value| serde_json::to_value(value).ok())
            })
            .map(|value| models_in(&value))
            .unwrap_or_default()
    }

    /// Keeps `values` as the settings of `model` in `[<table>.models."<model>"]`, or takes them away with `None`; an emptied table
    /// is not left behind.
    pub(crate) fn set_model_settings(
        &self,
        table: &str,
        model: &str,
        values: Option<serde_json::Map<String, Value>>,
    ) -> Result<(), (i32, String)> {
        self.hidden_update(table, |current| {
            let mut models = models_in(&current);
            match values {
                Some(values) => {
                    models.insert(model.to_owned(), Value::Object(values));
                }
                None => {
                    models.remove(model);
                }
            }
            let mut section = current.as_object().cloned().unwrap_or_default();
            if models.is_empty() {
                section.remove("models");
            } else {
                section.insert("models".to_owned(), Value::Object(models));
            }
            Ok(if section.is_empty() {
                Value::Null
            } else {
                Value::Object(section)
            })
        })
    }

    fn config_set_held(&self, params: &Value, guarded: bool) -> Outcome {
        let section = section_of(params)?;
        if GUARDED_SECTIONS.contains(&section) && !guarded {
            return Err((
                super::super::DENIED,
                format!("{section} takes the grant config.write.sessions"),
            ));
        }
        self.write_section(section, params.get("value").unwrap_or(&Value::Null))
    }

    fn write_section(&self, section: &str, value: &Value) -> Outcome {
        self.change_section(section, value, true)
    }

    /// `[host]`, which no page edits through `config/set` (it names the programs the host runs and the keys' grants): read for a
    /// key that holds `hosting`.
    pub(crate) fn host_get(&self) -> Outcome {
        let value = self.hidden_section(HOST)?;
        Ok(json!({
            "section": HOST,
            "digest": host_digest(value.as_ref()),
            "value": value,
            "restart": true,
        }))
    }

    /// Replaces `[host]` with an object, or removes it with null, after the host has read what canoa.cfg would then hold; the host
    /// reads it only when it starts. With `write` false nothing is written: the answer is the host's own verdict.
    ///
    /// A write that names the `digest` of the table its page read is refused when the file holds another table now, so a page
    /// never overwrites keys, agents or settings added in the meantime; the refusal's code is [`CHANGED`].
    pub(crate) fn host_set(&self, params: &Value, write: bool) -> Outcome {
        let _one = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        if write && let Some(read) = text_param(params, "digest")? {
            let now = host_digest(self.hidden_section(HOST)?.as_ref());
            if now != read {
                return Err((
                    CHANGED,
                    "the host's own settings changed since this page read them: read them again and make the change again"
                        .to_owned(),
                ));
            }
        }
        let mut done =
            self.change_section(HOST, params.get("value").unwrap_or(&Value::Null), write)?;
        if write {
            done["digest"] = Value::String(host_digest(self.hidden_section(HOST)?.as_ref()));
            if let Ok(store) = self.store()
                && let Ok(cfg) = crate::Config::from_store(store)
                && let Ok(mut slot) = self.openers.write()
            {
                *slot = cfg.openers;
            }
        }
        Ok(done)
    }

    /// `config/get` of a table in `OWNER_SECTIONS`, for the app this host runs in.
    pub(crate) fn owner_get(&self, section: &str) -> Outcome {
        Ok(json!({
            "section": section,
            "value": self.hidden_section(section)?,
            "restart": false,
        }))
    }

    /// `config/set` (`write`) or `config/check` of a table in `OWNER_SECTIONS`, for the app this host runs in.
    pub(crate) fn owner_set(&self, params: &Value, section: &str, write: bool) -> Outcome {
        let _one = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        self.change_section(section, params.get("value").unwrap_or(&Value::Null), write)
    }

    /// `config/check`: whether `section` set to the value would leave canoa.cfg one the host accepts, and in the host's words why
    /// not. Nothing is written.
    pub(crate) fn config_check(&self, params: &Value, guarded: bool) -> Outcome {
        let _one = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        let section = section_of(params)?;
        if GUARDED_SECTIONS.contains(&section) && !guarded {
            return Err((
                super::super::DENIED,
                format!("{section} takes the grant config.write.sessions"),
            ));
        }
        self.change_section(section, params.get("value").unwrap_or(&Value::Null), false)
    }

    /// Refuses a `[host]` table that adds a source file (`source`, with `source_settings`) whose settings a rule of `policy` refuses.
    /// The file is read as data for the settings it declares, so nothing of it runs; one that cannot be read is left for the
    /// host to refuse with the reason when it loads it.
    // typed-boundary: free-form the `[host]` table a page writes
    pub(crate) fn check_host_sources(
        &self,
        value: &Value,
        policy: &canoa::policy::Policy,
    ) -> Result<(), (i32, String)> {
        if !policy.has_source_rules() {
            return Ok(());
        }
        let base = self.config_file().and_then(Path::parent);
        for table in ["agents", "providers"] {
            let Some(entries) = value.get(table).and_then(Value::as_object) else {
                continue;
            };
            for (name, entry) in entries {
                let Some(file) = entry.get("source").and_then(Value::as_str) else {
                    continue;
                };
                let file =
                    base.map_or_else(|| Path::new(file).to_path_buf(), |base| base.join(file));
                let settings = entry
                    .get("source_settings")
                    .and_then(Value::as_object)
                    .cloned()
                    .unwrap_or_default();
                let said = crate::source_settings::judge_file(
                    policy,
                    &format!("host.{table}.{name}.source_settings"),
                    &file,
                    &settings,
                );
                if let Some(why) = crate::source_settings::refusal(&said) {
                    return Err(refused(why));
                }
            }
        }
        Ok(())
    }

    fn change_section(&self, section: &str, value: &Value, write: bool) -> Outcome {
        let store = self.store()?;
        if !(value.is_null() || value.is_object()) {
            return Err(bad("value is an object, or null to remove the section"));
        }
        if serde_json::to_vec(value).map_or(usize::MAX, |bytes| bytes.len()) > MAX_SECTION_BYTES {
            return Err((
                REFUSED,
                format!("a section is at most {MAX_SECTION_BYTES} bytes"),
            ));
        }
        if section == "connections" {
            check_connections(value)?;
        }
        if section == "profiles" {
            check_profiles(value)?;
        }
        if section == HOST {
            self.check_host_sources(value, &canoa::policy::current())?;
        }
        // The rules the person made are `[permissions.rules]`, which only `rules/write` changes.
        let kept;
        let value = if section == "permissions" {
            kept = self.with_held_rules(value)?.unwrap_or(Value::Null);
            &kept
        } else {
            value
        };
        let op = match value {
            Value::Object(_) => Op::set([section], value_of(value)),
            _ => Op::remove([section]),
        };
        let mut changes = Changes::of(vec![op]);
        changes.check_only = !write;
        store
            .change(changes, &crate::reach::host())
            .map_err(store_failed)?;
        if !write {
            return Ok(json!({"section": section, "valid": true}));
        }
        Ok(
            json!({"section": section, "restart": section == HOST || READ_AT_START.contains(&section)}),
        )
    }
}

/// A store's refusal as a refusal of the page's request, in the store's words.
pub(super) fn store_failed(error: coqui_acp_api::guatiao::library::ProviderError) -> (i32, String) {
    (REFUSED, error.to_string())
}

/// Refuses a `profiles` table with no `default` profile, or one that removes the section: the default profile is always there, so
/// a write that would take it out is not made.
fn check_profiles(value: &Value) -> Result<(), (i32, String)> {
    let kept = value.as_object().is_some_and(|table| {
        table
            .get(crate::config::DEFAULT_PRESET)
            .is_some_and(Value::is_object)
    });
    if kept {
        Ok(())
    } else {
        Err(refused(
            "the default profile cannot be removed: a write of the profiles keeps profiles.default, which a session that names no profile starts with",
        ))
    }
}

/// Refuses a `connections` table that holds anything but those keys as text, or an address with a user name or password where the
/// policy in force refuses one (`address.login`): a page writes this table, and what it keeps there is shown and dialled later.
fn check_connections(value: &Value) -> Result<(), (i32, String)> {
    let Some(table) = value.as_object() else {
        return Ok(());
    };
    for (name, connection) in table {
        let Some(keys) = connection.as_object() else {
            return Err(refused(&format!("connections.{name} is a table")));
        };
        for (key, field) in keys {
            if !CONNECTION_KEYS.contains(&key.as_str()) {
                return Err(refused(&format!(
                    "connections.{name}: {key} is not a key of a connection"
                )));
            }
            if !field.is_string() {
                return Err(refused(&format!("connections.{name}: {key} is text")));
            }
        }
        if let Some(address) = keys.get("address").and_then(Value::as_str) {
            let trimmed = address.trim();
            let url = url::Url::parse(trimmed)
                .map_err(|_| refused(&format!("connections.{name}: address is a URL")))?;
            let has_user = guamo::ConnectionString::parse(trimmed, &guamo::Standard)
                .is_ok_and(|parsed| parsed.user().is_some());
            if canoa::address::holds_login(&url) || has_user {
                let said = canoa::policy::current().judge(
                    canoa::policy::Fact::AddressLogin,
                    true,
                    &format!("connections.{name}: the address holds a user name or password"),
                );
                if let canoa::policy::Verdict::Refused(why) = said {
                    return Err(refused(&why));
                }
            }
        }
    }
    Ok(())
}

fn section_of(params: &Value) -> Result<&str, (i32, String)> {
    let section = text_param(params, "section")?.ok_or_else(|| bad("section is needed"))?;
    checked_section(section)
}

fn readable_section(section: &str) -> Result<&str, (i32, String)> {
    if matches!(section, "shortcuts" | "terminal_shortcuts") {
        Ok(section)
    } else {
        checked_section(section)
    }
}

/// What `config/get` answers: the section's tree, null when the file has none.
#[derive(Debug, serde::Serialize)]
struct SectionRow {
    section: String,
    value: Option<Value>,
    restart: bool,
}

/// `section`, when it is one a page may edit.
fn checked_section(section: &str) -> Result<&str, (i32, String)> {
    if SECTIONS.contains(&section) {
        Ok(section)
    } else {
        Err((
            super::super::DENIED,
            format!("{section} is not a section a page may edit"),
        ))
    }
}

/// The settings a library's table keeps per model: its `models` member, each model an object; anything else is left out.
fn models_in(section: &Value) -> serde_json::Map<String, Value> {
    section
        .get("models")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter(|(_, values)| values.is_object())
        .map(|(model, values)| (model.clone(), values.clone()))
        .collect()
}

/// The table `name` the configuration `store` holds, as JSON; an empty object when the store cannot be read or has no such table.
pub(crate) fn table_in(store: &dyn ConfigStore, name: &str) -> Value {
    let table = store
        .get(Key::new([name]), &crate::reach::host())
        .ok()
        .and_then(|held| held.value)
        .and_then(|value| json_of(&value))
        .filter(Value::is_object);
    table.unwrap_or_else(|| Value::Object(serde_json::Map::new()))
}

/// Sets (or, with null, takes out) what stands at `path` of a document.
// typed-boundary: free-form any table of canoa.cfg
fn put_at(document: &mut Value, path: &[&str], value: &Value) {
    let Some((key, rest)) = path.split_first() else {
        return;
    };
    if !document.is_object() {
        *document = json!({});
    }
    let Some(table) = document.as_object_mut() else {
        return;
    };
    if !rest.is_empty() {
        put_at(
            table.entry((*key).to_owned()).or_insert(Value::Null),
            rest,
            value,
        );
    } else if value.is_null() {
        table.remove(*key);
    } else {
        table.insert((*key).to_owned(), value.clone());
    }
}
