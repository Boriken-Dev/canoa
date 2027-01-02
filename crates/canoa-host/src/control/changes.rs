//! What the `canoa-store` tools change on this host, once the person has said yes: an overlay installed, updated or removed, a
//! program installed, updated, rolled back or removed, and the loadout every new session starts with.
//!
//! Each change is worked out first and kept under the session that asked, as a plan only that session can apply. The person is
//! shown what the host kept, and what is applied is what the host kept, found again by its token and checked against the digest
//! the person was shown: a plan that moved since, or one made for another session, is refused and nothing changes. Nothing here
//! is reachable by a catalog's words, and no source comes from the agent: an entry is looked up in the sources the person listed.

use canoa::brand::CONFIG_FILE;
use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use canoa::store::{Action as StoreAction, Check, InstallPlan};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest as _, Sha256};

use super::index_rows::{Carries, Origin};
use super::overlays::rows::{CheckParams, Checked};
use super::store_rows::{Applied, Removed, RolledBack};
use super::typed_wire::Typed;
use super::{Caller, Control, Grant};
use crate::profile::OverlaySource;
use crate::store::mcp::{Action, Change, Detail, Prepared};

/// What a committed store tool change answers.
#[derive(Debug, Serialize)]
#[serde(untagged)]
pub(crate) enum Committed {
    OverlayApplied(OverlayApplied),
    OverlayRemoved(OverlayRemoved),
    Loadout(LoadoutChanged),
    ProgramApplied(Applied),
    ProgramRolledBack(RolledBack),
    ProgramRemoved(Removed),
}

#[derive(Debug, Serialize)]
pub(crate) struct OverlayApplied {
    pub overlay: String,
    pub digest: String,
    pub commit: String,
    pub reaches: &'static str,
}

#[derive(Debug, Serialize)]
pub(crate) struct OverlayRemoved {
    pub overlay: String,
    pub removed: bool,
    pub reaches: &'static str,
}

#[derive(Debug, Serialize)]
pub(crate) struct LoadoutChanged {
    pub name: String,
    pub on: bool,
    pub reaches: &'static str,
}

/// The fields `changes` reads from an overlay entry of the store index.
#[derive(Default, Deserialize)]
struct OverlayEntry {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    catalog: Option<String>,
    #[serde(default)]
    pin: Option<String>,
    #[serde(default)]
    origin: Option<Origin>,
    #[serde(default)]
    contents: Option<Carries>,
}

/// The fields `changes` reads from a program entry of the store index.
#[derive(Default, Deserialize)]
struct ProgramStoreEntry {
    #[serde(default)]
    provider: Option<String>,
    #[serde(default)]
    name: Option<String>,
}

fn non_empty(value: Option<&str>) -> Option<&str> {
    value.filter(|text| !text.is_empty())
}

/// What names a session's plans on the host.
const OWNER_PREFIX: &str = "canoa-store:";
/// Files or items listed on a card before it says how many more there are.
const LISTED: usize = 12;
/// The most steps or outside changes a card can show: they are never cut, so a plan with more is not asked about.
const NEVER_CUT: usize = 15;

type Made<T> = Result<T, String>;

fn why((_, message): (i32, String)) -> String {
    message
}

/// The caller a session's changes are made as: its own owner name, so one session's plans are never another's, and the grants of
/// the key behind the connection.
fn caller_of(session: &str, grants: &BTreeSet<Grant>) -> Caller {
    Caller::Peer {
        id: format!("{OWNER_PREFIX}{session}"),
        grants: grants.clone(),
        own: false,
    }
}

/// Refuses unless the key holds every one of `needed`, naming what is missing.
fn need(caller: &Caller, needed: &[Grant]) -> Made<()> {
    let missing: Vec<&str> = needed
        .iter()
        .filter(|grant| !caller.may(**grant))
        .map(|grant| grant.as_str())
        .collect();
    if missing.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "this key lacks the {} grant{}, which this change takes",
            missing.join(" and "),
            if missing.len() == 1 { "" } else { "s" }
        ))
    }
}

fn same_digest(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

/// Whether the pin canoa.cfg gives an overlay may be moved to `new` by a change the person approves: it is the pin the store
/// wrote itself (the digest now installed), or already the digest to install. A pin the person set by hand is theirs to move.
fn pin_may_move(pin: &str, installed: Option<&str>, new: &str) -> bool {
    same_digest(pin, new) || installed.is_some_and(|installed| same_digest(pin, installed))
}

/// A list of at most [`LISTED`] lines, then how many more.
fn listed(lines: &mut Vec<String>, prefix: &str, items: impl IntoIterator<Item = String>) {
    let items: Vec<String> = items.into_iter().collect();
    for item in items.iter().take(LISTED) {
        lines.push(format!("  {prefix} {item}"));
    }
    if items.len() > LISTED {
        lines.push(format!("  …and {} more", items.len() - LISTED));
    }
}

/// Lines that are the host's own word on what a change does: all of them or no card.
fn listed_whole(
    lines: &mut Vec<String>,
    prefix: &str,
    items: impl IntoIterator<Item = String>,
) -> Made<()> {
    let items: Vec<String> = items.into_iter().collect();
    if items.len() > NEVER_CUT {
        return Err(format!(
            "this change has {} items the person must see in full, more than a card holds: ask the person to use the Store",
            items.len()
        ));
    }
    for item in items {
        lines.push(format!("  {prefix} {item}"));
    }
    Ok(())
}

// typed-boundary: free-form reads string lists from raw `[loadouts]` canoa.cfg tables
fn names(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

impl Control {
    /// Works out `change` for the session and keeps it for that session alone. Nothing is installed, removed or written.
    pub(crate) fn tool_prepare(
        &self,
        session: &str,
        grants: &BTreeSet<Grant>,
        change: &Change,
    ) -> Made<Prepared> {
        let caller = caller_of(session, grants);
        match (change.kind.as_str(), change.action) {
            ("overlay", Action::Install | Action::Update) => self.overlay_install(&caller, change),
            ("overlay", Action::Remove) => self.overlay_remove(&caller, change),
            ("overlay" | "skill", Action::Enable | Action::Disable) => {
                self.loadout_change(&caller, change)
            }
            ("skill", _) => Err(
                "a skill a catalog offers is fetched by the Store in the Canoa app, which checks it against its pin; \
                 this host has no path for it from a tool. Tell the person which skill to install there."
                    .to_owned(),
            ),
            ("program", _) => self.program_change(&caller, change),
            _ => Err("that kind of change is not one this host makes".to_owned()),
        }
    }

    /// Applies what [`Control::tool_prepare`] kept, if it still holds and is what `prepared.digest` says.
    pub(crate) fn tool_commit(
        &self,
        session: &str,
        grants: &BTreeSet<Grant>,
        prepared: &Prepared,
        cancel: &Arc<AtomicBool>,
    ) -> Made<Committed> {
        let caller = caller_of(session, grants);
        match &prepared.detail {
            Some(Detail::OverlayInstall {
                name,
                spec,
                catalog,
            }) => self.overlay_apply(&caller, prepared, (name, spec, catalog.as_deref())),
            Some(Detail::OverlayRemove { name }) => self.overlay_removed(&caller, prepared, name),
            Some(Detail::Loadout { name, list, on }) => {
                self.loadout_apply(&caller, prepared, (name, list, *on))
            }
            Some(Detail::ProgramInstall { provider }) => {
                self.program_apply(&caller, prepared, provider, cancel)
            }
            Some(Detail::ProgramRemove { provider } | Detail::ProgramRollback { provider }) => {
                self.program_switch(&caller, prepared, provider)
            }
            None => Err("the host holds nothing to apply for that".to_owned()),
        }
    }

    /// Gives up what [`Control::tool_prepare`] kept.
    pub(crate) fn tool_discard(
        &self,
        session: &str,
        grants: &BTreeSet<Grant>,
        prepared: &Prepared,
    ) {
        let caller = caller_of(session, grants);
        match &prepared.detail {
            Some(Detail::OverlayInstall { name, .. }) => {
                self.overlays.forget_plan(&caller, &prepared.token);
                let _ = self.overlays.discard(name);
            }
            Some(Detail::ProgramInstall { provider }) => {
                if let Ok(stores) = self.stores() {
                    stores.forget(caller.owner(), provider, &prepared.token);
                }
            }
            _ => {}
        }
    }

    // ---- overlays -------------------------------------------------------------------------------------------------

    /// How canoa.cfg stands towards the overlay `name` from the source `repo` `reference` `path`: the key it is under, if any, and the
    /// pin it gives. An overlay named there by hand, or from another source, is the person's and is refused.
    fn overlay_standing(
        &self,
        name: &str,
        source: &(String, String, String),
        catalog: Option<&str>,
    ) -> Made<(Option<String>, Option<String>)> {
        let section = self.config_section("overlays");
        let Some((key, present)) = section
            .as_object()
            .and_then(|table| table.iter().find(|(key, _)| key.eq_ignore_ascii_case(name)))
        else {
            return Ok((None, None));
        };
        let spec = present
            .get("source")
            .and_then(Value::as_str)
            .or_else(|| present.as_str());
        let from = spec.and_then(|spec| match OverlaySource::parse_git(spec) {
            Ok(OverlaySource::Git {
                repo,
                reference,
                path,
            }) => Some((repo, reference, path)),
            _ => None,
        });
        if from.as_ref() != Some(source) {
            return Err(format!(
                "{CONFIG_FILE} names {key} from another source or by hand: remove it there first to let the store manage it"
            ));
        }
        let record = self.overlays.installed(Some(key)).map_err(why)?;
        let recorded = record
            .overlays
            .get(key.as_str())
            .and_then(|record| record.catalog.as_deref());
        let Some(recorded) = recorded else {
            return Err(format!(
                "{CONFIG_FILE} names {key} by hand: remove it there first to let the store manage it"
            ));
        };
        if let Some(catalog) = catalog
            && catalog != recorded
        {
            return Err(format!(
                "{key} was installed from the catalog {recorded}, and this entry is from {catalog}: remove it first to take it from there"
            ));
        }
        Ok((
            Some(key.clone()),
            present
                .get("pin")
                .and_then(Value::as_str)
                .map(str::to_owned),
        ))
    }

    /// The first of canoa.cfg and the overlays folder that is on the person's protected list, if one is.
    fn protected_place(&self, overlays_too: bool) -> Option<String> {
        let stores = self.stores().ok()?;
        let mut places = vec![self.files.config_file()];
        if overlays_too {
            places.push(self.overlays.root_path());
        }
        places
            .into_iter()
            .flatten()
            .find(|place| stores.protects(place))
            .map(|place| place.display().to_string())
    }

    // typed-boundary: free-form reads a raw canoa.cfg section whose unknown keys must be preserved on write-back
    fn config_section(&self, name: &str) -> Value {
        self.files
            .section_value(name)
            .ok()
            .flatten()
            .unwrap_or(Value::Null)
    }

    fn overlay_install(&self, caller: &Caller, change: &Change) -> Made<Prepared> {
        need(
            caller,
            &[
                Grant::OverlayWrite,
                Grant::ConfigWrite,
                Grant::ConfigWriteSessions,
            ],
        )?;
        let raw = change
            .entry
            .as_ref()
            .ok_or("the Store lists no such overlay")?;
        let entry = serde_json::from_value::<OverlayEntry>(raw.clone()).unwrap_or_default();
        let name = non_empty(entry.name.as_deref()).ok_or("the entry has no name")?;
        let origin = entry.origin.as_ref().ok_or("the entry names no source")?;
        if origin.kind != "git" {
            return Err("this entry's source is not a git source the host fetches".to_owned());
        }
        let repo = non_empty(Some(origin.location.as_str()))
            .ok_or("the entry's source has no location")?;
        let reference =
            non_empty(origin.reference.as_deref()).ok_or("the entry's source has no ref")?;
        let path = non_empty(origin.path.as_deref()).unwrap_or("");
        let repo = repo.strip_prefix("git+").unwrap_or(repo);
        let spec = if path.is_empty() {
            format!("git+{repo}@{reference}")
        } else {
            format!("git+{repo}@{reference}#{path}")
        };
        let source = match OverlaySource::parse_git(&spec) {
            Ok(OverlaySource::Git {
                repo,
                reference,
                path,
            }) => (repo, reference, path),
            _ => return Err("this entry's source is not a git source the host fetches".to_owned()),
        };
        let catalog = non_empty(entry.catalog.as_deref());
        let pin = non_empty(entry.pin.as_deref());
        let (key, config_pin) = self.overlay_standing(name, &source, catalog)?;
        let asked = CheckParams {
            name: name.to_owned(),
            repo: Some(repo.to_owned()),
            reference: Some(reference.to_owned()),
            path: Some(path.to_owned()),
            pin: pin.map(str::to_owned),
            catalog: catalog.map(str::to_owned),
            ..CheckParams::default()
        };
        let checked = self
            .overlays
            .check_in(&self.tree_content(), caller, &asked, &|repo| {
                self.may_read_source(caller, repo)
            })
            .map_err(why)?;
        let digest = checked.digest.clone();
        let token = checked.token.clone();
        let discard = || {
            self.overlays.forget_plan(caller, &token);
            let _ = self.overlays.discard(name);
        };
        let before = checked.from_digest.as_deref();
        if let Some(pin) = config_pin.as_deref()
            && !pin_may_move(pin, before, &digest)
        {
            discard();
            return Err(format!(
                "{CONFIG_FILE} pins {pin} for {name}, which is neither what the store installed nor what was fetched ({digest}): a pin set by hand is the person's to move, so nothing was changed"
            ));
        }
        let protected = self.protected_place(true);
        let prepared = |nothing: Option<String>| Prepared {
            token: token.clone(),
            digest: digest.clone(),
            title: format!(
                "{} the overlay {name}",
                if before.is_some() {
                    "Update"
                } else {
                    "Install"
                }
            ),
            lines: self.overlay_lines(
                &entry,
                &checked,
                &spec,
                name,
                key.is_some(),
                protected.as_deref(),
            ),
            protected: protected.clone(),
            nothing,
            detail: Some(Detail::OverlayInstall {
                name: name.to_owned(),
                spec: spec.clone(),
                catalog: catalog.map(str::to_owned),
            }),
        };
        if key.is_some() && before.is_some_and(|before| same_digest(before, &digest)) {
            discard();
            return Ok(prepared(Some(format!(
                "{name} is already installed at this digest"
            ))));
        }
        Ok(prepared(None))
    }

    fn overlay_lines(
        &self,
        entry: &OverlayEntry,
        checked: &Checked,
        spec: &str,
        name: &str,
        managed: bool,
        protected: Option<&str>,
    ) -> Vec<String> {
        let digest = checked.digest.as_str();
        let mut lines = vec![
            format!(
                "{} the overlay {name}",
                if managed { "Update" } else { "Install" }
            ),
            format!(
                "Catalog: {}",
                non_empty(entry.catalog.as_deref()).unwrap_or("none")
            ),
            format!("Source: {spec}"),
            format!("Commit: {}", checked.commit),
            format!("Tree digest: {digest}"),
            match non_empty(entry.pin.as_deref()) {
                Some(pin) => format!("The catalog pins: {pin} (the files fetched match it)"),
                None => "The catalog gives no pin: only the digest above is checked".to_owned(),
            },
        ];
        if let Some(from) = checked.from_digest.as_deref() {
            lines.push(format!("Now installed: {from}"));
            if !same_digest(from, digest) {
                lines.push(format!(
                    "It moves the pin in {CONFIG_FILE} from {from} to {digest}."
                ));
            }
        }
        if let Some(contents) = &entry.contents {
            for (label, listed_names) in [
                ("skills", &contents.skills),
                ("MCP servers", &contents.mcp_servers),
                ("hooks", &contents.hooks),
                ("environment scripts", &contents.env_scripts),
            ] {
                if !listed_names.is_empty() {
                    lines.push(format!(
                        "The catalog says it holds {label}: {}",
                        listed_names
                            .iter()
                            .take(LISTED)
                            .cloned()
                            .collect::<Vec<_>>()
                            .join(", ")
                    ));
                }
            }
        }
        lines.push(
            "Hooks, environment scripts and MCP servers it holds stay off until you allow them at their digest.".to_owned(),
        );
        lines.push(
            "Skills it names from other catalogs are not fetched by this change. It reaches sessions started after it; running ones keep what they have.".to_owned(),
        );
        let added = checked.added.clone();
        let changed = checked.changed.clone();
        let removed = checked.removed.clone();
        let total = checked.files.len();
        lines.push(format!(
            "Files: {} in all; {} added, {} changed, {} removed",
            total,
            added.len(),
            changed.len(),
            removed.len()
        ));
        listed(&mut lines, "+", added);
        listed(&mut lines, "~", changed);
        listed(&mut lines, "-", removed);
        lines.push(format!(
            "It writes the overlay's folder beside {CONFIG_FILE} and its entry in [overlays]."
        ));
        if let Some(place) = protected {
            lines.push(format!("It writes a place on your protected list: {place}"));
        }
        lines
    }

    fn overlay_apply(
        &self,
        caller: &Caller,
        prepared: &Prepared,
        (name, spec, catalog): (&str, &str, Option<&str>),
    ) -> Made<Committed> {
        need(
            caller,
            &[
                Grant::OverlayWrite,
                Grant::ConfigWrite,
                Grant::ConfigWriteSessions,
            ],
        )?;
        // What is applied is the plan the host kept, and it is the one the person was shown.
        let kept = self
            .overlays
            .kept_digest(caller, &prepared.token)
            .map_err(why)?;
        if !same_digest(&kept, &prepared.digest) {
            self.overlays.forget_plan(caller, &prepared.token);
            return Err(
                "the plan is not what the person was shown: nothing was changed".to_owned(),
            );
        }
        let source = match OverlaySource::parse_git(spec) {
            Ok(OverlaySource::Git {
                repo,
                reference,
                path,
            }) => (repo, reference, path),
            _ => return Err("the source is not a git source the host fetches".to_owned()),
        };
        // canoa.cfg may have changed while the person decided.
        self.overlay_standing(name, &source, catalog)
            .inspect_err(|_| {
                self.overlays.forget_plan(caller, &prepared.token);
            })?;
        let installed_now = self.overlays.installed(Some(name)).ok().and_then(|answer| {
            answer
                .overlays
                .get(name)
                .and_then(|record| record.digest.clone())
        });
        // The pin goes first, under the lock every write of canoa.cfg takes: if the files then fail to be placed the pin is put
        // back, and a failed write of canoa.cfg leaves the files as they were.
        let mut before: Option<(String, Option<Value>)> = None;
        self.files
            .config_update("overlays", true, |current| {
                let mut table = match current {
                    Value::Object(table) => table,
                    _ => Map::new(),
                };
                let key = table
                    .keys()
                    .find(|key| key.eq_ignore_ascii_case(name))
                    .cloned()
                    .unwrap_or_else(|| name.to_owned());
                let old = table.get(&key).cloned();
                if let Some(pin) = old
                    .as_ref()
                    .and_then(|old| old.get("pin"))
                    .and_then(Value::as_str)
                    && !pin_may_move(pin, installed_now.as_deref(), &prepared.digest)
                {
                    return Err(format!(
                        "{CONFIG_FILE} now pins another digest: nothing was changed"
                    ));
                }
                let mut entry = Map::new();
                if let Some(options) = old
                    .as_ref()
                    .and_then(|old| old.get("options"))
                    .and_then(Value::as_object)
                    .filter(|options| !options.is_empty())
                {
                    entry.insert("options".to_owned(), Value::Object(options.clone()));
                }
                entry.insert("source".to_owned(), Value::String(spec.to_owned()));
                entry.insert("pin".to_owned(), Value::String(prepared.digest.clone()));
                table.insert(key.clone(), Value::Object(entry));
                before = Some((key, old));
                Ok(Value::Object(table))
            })
            .map_err(|error| {
                self.overlays.forget_plan(caller, &prepared.token);
                why(error)
            })?;
        let record = match self.overlays.apply(caller, &prepared.token, catalog) {
            Ok(record) => record,
            Err(error) => {
                let restored = self.files.config_update("overlays", true, |current| {
                    let mut table = match current {
                        Value::Object(table) => table,
                        _ => Map::new(),
                    };
                    if let Some((key, old)) = before {
                        match old {
                            Some(old) => table.insert(key, old),
                            None => table.remove(&key),
                        };
                    }
                    Ok(if table.is_empty() {
                        Value::Null
                    } else {
                        Value::Object(table)
                    })
                });
                let mut message = why(error);
                if let Err(error) = restored {
                    message.push_str(&format!(
                        "; {CONFIG_FILE}'s entry could not be put back: {}",
                        why(error)
                    ));
                }
                return Err(message);
            }
        };
        let installed = record
            .digest
            .clone()
            .unwrap_or_else(|| prepared.digest.clone());
        tracing::info!(overlay = name, digest = %installed, "an overlay was installed by a store tool");
        Ok(Committed::OverlayApplied(OverlayApplied {
            overlay: name.to_owned(),
            digest: installed,
            commit: record.commit,
            reaches: "sessions started from now on",
        }))
    }

    fn overlay_remove(&self, caller: &Caller, change: &Change) -> Made<Prepared> {
        need(
            caller,
            &[
                Grant::OverlayWrite,
                Grant::ConfigWrite,
                Grant::ConfigWriteSessions,
            ],
        )?;
        let entry = change
            .entry
            .as_ref()
            .and_then(|raw| serde_json::from_value::<OverlayEntry>(raw.clone()).ok());
        let name = entry
            .as_ref()
            .and_then(|entry| non_empty(entry.name.as_deref()))
            .unwrap_or(&change.id);
        let answer = self.overlays.installed(Some(name)).map_err(why)?;
        let Some(record) = answer.overlays.get(name) else {
            return Ok(Prepared {
                token: String::new(),
                digest: String::new(),
                title: String::new(),
                lines: Vec::new(),
                nothing: Some(format!("{name} is not installed")),
                detail: None,
                protected: None,
            });
        };
        let spec = record.source.as_str();
        let source = match OverlaySource::parse_git(spec) {
            Ok(OverlaySource::Git {
                repo,
                reference,
                path,
            }) => (repo, reference, path),
            _ => {
                return Err(format!(
                    "{name} was not installed by the store: remove it where it was added"
                ));
            }
        };
        let (key, _) = self.overlay_standing(name, &source, None)?;
        if key.is_none() || record.catalog.is_none() {
            return Err(format!(
                "{CONFIG_FILE} does not name {name} as the store installed it: the store does not remove it"
            ));
        }
        let digest = record.digest.clone().unwrap_or_default();
        let files = record.files.len();
        let protected = self.protected_place(true);
        let mut lines = vec![
            format!("Remove the overlay {name}"),
            format!("Source: {spec}"),
            format!("Installed digest: {digest}"),
            format!("{files} files in it"),
            "It deletes the overlay's folder, the history fetched for it, and its entry in [overlays].".to_owned(),
            "New sessions start without it; running sessions keep what they have. Skills fetched for it stay, listed as named by no overlay, until the person removes them in the Store.".to_owned(),
        ];
        if let Some(place) = &protected {
            lines.push(format!("It writes a place on your protected list: {place}"));
        }
        Ok(Prepared {
            protected,
            token: String::new(),
            digest: digest.clone(),
            title: format!("Remove the overlay {name}"),
            lines,
            nothing: None,
            detail: Some(Detail::OverlayRemove {
                name: name.to_owned(),
            }),
        })
    }

    fn overlay_removed(&self, caller: &Caller, prepared: &Prepared, name: &str) -> Made<Committed> {
        need(
            caller,
            &[
                Grant::OverlayWrite,
                Grant::ConfigWrite,
                Grant::ConfigWriteSessions,
            ],
        )?;
        let answer = self.overlays.installed(Some(name)).map_err(why)?;
        let now = answer
            .overlays
            .get(name)
            .and_then(|record| record.digest.as_deref())
            .unwrap_or_default();
        if !same_digest(now, &prepared.digest) {
            return Err(
                "the overlay changed since the person was shown it: nothing was removed".to_owned(),
            );
        }
        self.overlays.remove(name).map_err(why)?;
        self.files
            .config_update("overlays", true, |current| {
                let mut table = match current {
                    Value::Object(table) => table,
                    _ => Map::new(),
                };
                table.retain(|key, _| !key.eq_ignore_ascii_case(name));
                Ok(if table.is_empty() {
                    Value::Null
                } else {
                    Value::Object(table)
                })
            })
            .map_err(|error| {
                format!(
                    "the overlay's files were removed but its entry in {CONFIG_FILE} could not be: {}",
                    why(error)
                )
            })?;
        tracing::info!(overlay = name, "an overlay was removed by a store tool");
        Ok(Committed::OverlayRemoved(OverlayRemoved {
            overlay: name.to_owned(),
            removed: true,
            reaches: "sessions started from now on",
        }))
    }

    // ---- the loadout ----------------------------------------------------------------------------------------------

    // typed-boundary: free-form hashes raw `[loadouts]` and `[defaults]` canoa.cfg tables for optimistic concurrency
    fn loadout_digest(loadouts: &Value, defaults: &Value) -> String {
        format!(
            "loadout:{}",
            data_encoding::HEXLOWER.encode(&Sha256::digest(
                serde_json::to_string(&(loadouts, defaults))
                    .unwrap_or_default()
                    .as_bytes()
            ))
        )
    }

    /// The loadout new sessions start with: its name, and what it holds now. With no default it is the `Default` the app
    /// writes, holding everything the profile lists.
    // typed-boundary: free-form reads and preserves unknown keys in `[loadouts]` and `[defaults]` canoa.cfg tables
    fn starting_loadout(&self, loadouts: &Value, defaults: &Value) -> (String, Map<String, Value>) {
        let named = defaults
            .get("loadout")
            .and_then(Value::as_str)
            .filter(|name| loadouts.get(name).is_some_and(Value::is_object));
        let name = named.unwrap_or("Default").to_owned();
        if let Some(Value::Object(held)) = loadouts.get(&name) {
            return (name, held.clone());
        }
        let mut table = Map::new();
        let overlays: Vec<Value> = self
            .config_section("overlays")
            .as_object()
            .map(|table| table.keys().cloned().map(Value::String).collect())
            .unwrap_or_default();
        if !overlays.is_empty() {
            table.insert("overlays".to_owned(), Value::Array(overlays));
        }
        let servers: Vec<Value> = self
            .files
            .profile_mcp_names()
            .into_iter()
            .map(Value::String)
            .collect();
        if !servers.is_empty() {
            table.insert("mcp".to_owned(), Value::Array(servers));
        }
        (name, table)
    }

    fn loadout_change(&self, caller: &Caller, change: &Change) -> Made<Prepared> {
        need(caller, &[Grant::ConfigWrite, Grant::ConfigWriteSessions])?;
        let on = change.action == Action::Enable;
        let name = change.id.as_str();
        let (list, what) = if change.kind == "skill" {
            if !super::overlays::valid_skill_name(name) {
                return Err("that is not a skill name".to_owned());
            }
            ("skills", "a skill you chose")
        } else {
            let section = self.config_section("overlays");
            let named = section
                .as_object()
                .is_some_and(|table| table.keys().any(|key| key.eq_ignore_ascii_case(name)));
            if !named {
                return Err(format!("[overlays] does not name {name}"));
            }
            ("overlays", "an overlay")
        };
        if change.kind == "skill" && on && !self.overlays.chosen_skill(name) {
            return Err(format!(
                "no skill named {name} is recorded as one the person chose: it is chosen in the Store first"
            ));
        }
        let loadouts = self.config_section("loadouts");
        let defaults = self.config_section("defaults");
        let (loadout, table) = self.starting_loadout(&loadouts, &defaults);
        let held = names(table.get(list))
            .iter()
            .any(|item| item.eq_ignore_ascii_case(name));
        if held == on {
            return Ok(Prepared {
                token: String::new(),
                digest: String::new(),
                title: String::new(),
                lines: Vec::new(),
                nothing: Some(format!(
                    "{name} is already {} in the loadout",
                    if on { "on" } else { "off" }
                )),
                detail: None,
                protected: None,
            });
        }
        let digest = Self::loadout_digest(&loadouts, &defaults);
        Ok(Prepared {
            token: String::new(),
            digest,
            title: format!("Turn {what} {}: {name}", if on { "on" } else { "off" }),
            lines: vec![
                format!(
                    "Turn {} the {} {name} in the loadout {loadout}",
                    if on { "on" } else { "off" },
                    change.kind
                ),
                format!(
                    "It is kept in {CONFIG_FILE}'s [loadouts] and applies to sessions started after it; running ones keep what they have."
                ),
            ],
            nothing: None,
            protected: self.protected_place(false),
            detail: Some(Detail::Loadout {
                name: name.to_owned(),
                list: list.to_owned(),
                on,
            }),
        })
    }

    fn loadout_apply(
        &self,
        caller: &Caller,
        prepared: &Prepared,
        (name, list, on): (&str, &str, bool),
    ) -> Made<Committed> {
        need(caller, &[Grant::ConfigWrite, Grant::ConfigWriteSessions])?;
        let mut starting = String::new();
        self.files
            .config_update("loadouts", true, |section| {
                let defaults = self.config_section("defaults");
                if Self::loadout_digest(&section, &defaults) != prepared.digest {
                    return Err(
                        "the loadout changed since the person was shown it: nothing was changed"
                            .to_owned(),
                    );
                }
                let (loadout, mut table) = self.starting_loadout(&section, &defaults);
                let mut items = names(table.get(list));
                items.retain(|item| !item.eq_ignore_ascii_case(name));
                if on {
                    items.push(name.to_owned());
                }
                if list == "skills" {
                    items.sort();
                }
                if items.is_empty() {
                    table.remove(list);
                } else {
                    table.insert(
                        list.to_owned(),
                        Value::Array(items.into_iter().map(Value::String).collect()),
                    );
                }
                let mut all = match section {
                    Value::Object(all) => all,
                    _ => Map::new(),
                };
                all.insert(loadout.clone(), Value::Object(table));
                starting = loadout;
                Ok(Value::Object(all))
            })
            .map_err(why)?;
        // The loadout is written first: one that is not yet the default changes no session until the default names it.
        self.files
            .config_update("defaults", true, |section| {
                let mut table = match section {
                    Value::Object(table) => table,
                    _ => Map::new(),
                };
                table.insert("loadout".to_owned(), Value::String(starting.clone()));
                Ok(Value::Object(table))
            })
            .map_err(why)?;
        Ok(Committed::Loadout(LoadoutChanged {
            name: name.to_owned(),
            on,
            reaches: "sessions started from now on",
        }))
    }

    // ---- programs -------------------------------------------------------------------------------------------------

    fn program_change(&self, caller: &Caller, change: &Change) -> Made<Prepared> {
        let raw = change
            .entry
            .as_ref()
            .ok_or("the Store lists no such program")?;
        let entry = serde_json::from_value::<ProgramStoreEntry>(raw.clone()).unwrap_or_default();
        let provider = non_empty(entry.provider.as_deref())
            .ok_or("the entry names no store")?
            .to_owned();
        let title = non_empty(entry.name.as_deref())
            .unwrap_or(&provider)
            .to_owned();
        let stores = self.stores().map_err(why)?;
        let managed = stores.managed_version(&provider).map_err(why)?;
        match change.action {
            Action::Install | Action::Update => {
                need(caller, &[Grant::StorePrograms, Grant::StoreRead])?;
                let (action, verb) = if change.action == Action::Install {
                    (StoreAction::Install, "install")
                } else {
                    (StoreAction::Update, "update")
                };
                let plan = stores
                    .plan_kept_for(caller.owner(), &provider, action, change.version.as_deref())
                    .map_err(why)?;
                let token = plan.token.clone();
                let digest = plan_digest(&plan);
                let mut prepared = Prepared {
                    token: token.clone(),
                    digest,
                    title: format!(
                        "{} {title}{}",
                        if change.action == Action::Install {
                            "Install"
                        } else {
                            "Update"
                        },
                        plan.version
                            .as_deref()
                            .map_or_else(String::new, |version| format!(" {version}"))
                    ),
                    lines: program_lines(&title, &provider, &plan, managed.as_deref())?,
                    protected: None,
                    nothing: None,
                    detail: Some(Detail::ProgramInstall {
                        provider: provider.clone(),
                    }),
                };
                if token.is_empty() || plan.downloads.is_empty() {
                    stores.forget(caller.owner(), &provider, &token);
                    prepared.nothing = Some(format!(
                        "{title} has nothing to {verb}: it is already current"
                    ));
                }
                Ok(prepared)
            }
            Action::Remove | Action::Rollback => {
                need(caller, &[Grant::StorePrograms])?;
                let Some(version) = managed else {
                    return Ok(Prepared {
                        token: String::new(),
                        digest: String::new(),
                        title: String::new(),
                        lines: Vec::new(),
                        nothing: Some(format!("the host keeps no copy of {title}")),
                        detail: None,
                        protected: None,
                    });
                };
                let remove = change.action == Action::Remove;
                let previous = stores.previous_version(&provider).map_err(why)?;
                if !remove && previous.is_none() {
                    return Ok(Prepared {
                        token: String::new(),
                        digest: String::new(),
                        title: String::new(),
                        lines: Vec::new(),
                        nothing: Some(format!("{title} has no earlier copy to go back to")),
                        detail: None,
                        protected: None,
                    });
                }
                let lines = if remove {
                    vec![
                        format!("Remove the copy of {title} the host manages (version {version})"),
                        format!("Store: {provider}"),
                        "What an install changed outside the host's own folder is left as it is."
                            .to_owned(),
                    ]
                } else {
                    vec![
                        format!(
                            "Switch {title} from version {version} back to version {}",
                            previous.as_deref().unwrap_or_default()
                        ),
                        format!("Store: {provider}"),
                    ]
                };
                Ok(Prepared {
                    token: String::new(),
                    digest: match (&previous, remove) {
                        (Some(previous), false) => format!("copy:{version}->{previous}"),
                        _ => format!("copy:{version}"),
                    },
                    title: format!("{} {title}", if remove { "Remove" } else { "Roll back" }),
                    lines,
                    protected: None,
                    nothing: None,
                    detail: Some(if remove {
                        Detail::ProgramRemove {
                            provider: provider.clone(),
                        }
                    } else {
                        Detail::ProgramRollback {
                            provider: provider.clone(),
                        }
                    }),
                })
            }
            Action::Enable | Action::Disable => {
                Err("a program is not part of the loadout".to_owned())
            }
        }
    }

    fn program_apply(
        &self,
        caller: &Caller,
        prepared: &Prepared,
        provider: &str,
        cancel: &Arc<AtomicBool>,
    ) -> Made<Committed> {
        need(caller, &[Grant::StorePrograms])?;
        let stores = self.stores().map_err(why)?;
        let kept = stores
            .kept(caller.owner(), provider, &prepared.token)
            .ok_or("the host holds no such plan any more: nothing was changed")?;
        let digest = plan_digest(&kept);
        if digest != prepared.digest {
            stores.forget(caller.owner(), provider, &prepared.token);
            return Err(
                "the plan is not what the person was shown: nothing was changed".to_owned(),
            );
        }
        stores
            .apply_kept(
                caller.owner(),
                provider,
                &prepared.token,
                Arc::clone(cancel),
            )
            .map(Committed::ProgramApplied)
            .map_err(why)
    }

    fn program_switch(
        &self,
        caller: &Caller,
        prepared: &Prepared,
        provider: &str,
    ) -> Made<Committed> {
        need(caller, &[Grant::StorePrograms])?;
        let stores = self.stores().map_err(why)?;
        let now = stores.managed_version(provider).map_err(why)?;
        let rolling = matches!(prepared.detail, Some(Detail::ProgramRollback { .. }));
        let now = match (now, rolling) {
            (Some(version), true) => {
                let previous = stores.previous_version(provider).map_err(why)?;
                previous.map(|previous| format!("copy:{version}->{previous}"))
            }
            (Some(version), false) => Some(format!("copy:{version}")),
            (None, _) => None,
        };
        if now.as_deref() != Some(prepared.digest.as_str()) {
            return Err(
                "the copy changed since the person was shown it: nothing was changed".to_owned(),
            );
        }
        if matches!(prepared.detail, Some(Detail::ProgramRemove { .. })) {
            stores
                .remove_provider(provider)
                .map(Committed::ProgramRemoved)
                .map_err(why)
        } else {
            stores
                .rollback_provider(provider)
                .map(Committed::ProgramRolledBack)
                .map_err(why)
        }
    }
}

/// What the host shows the person of `plan`, and what it checks again before it applies the plan: the plan as the wire writes it.
fn plan_digest(plan: &InstallPlan) -> String {
    let shown = serde_json::to_string(&Typed(plan.clone())).unwrap_or_default();
    format!(
        "plan:{}",
        data_encoding::HEXLOWER.encode(&Sha256::digest(shown.as_bytes()))
    )
}

/// How a download is checked, in words.
fn check_words(check: &Check) -> String {
    match check {
        Check::Sha256 { value } => format!("sha256 {value}"),
        Check::Sha512 { value } => format!("sha512 {value}"),
        Check::Md5 { value } => format!("md5 {value}"),
        Check::GitBlob { value } => format!("git blob {value}"),
        Check::Unverified { why } => format!("unchecked: {why}"),
        _ => "unchecked".to_owned(),
    }
}

/// What a program's plan says it will do, in lines.
pub(super) fn program_lines(
    title: &str,
    provider: &str,
    plan: &InstallPlan,
    managed: Option<&str>,
) -> Made<Vec<String>> {
    let mut lines = vec![
        format!(
            "{} {title}{}",
            match plan.action {
                StoreAction::Install => "Install",
                StoreAction::Update => "Update",
                _ => "Change",
            },
            plan.version
                .as_deref()
                .map_or_else(String::new, |version| format!(" to version {version}"))
        ),
        format!("Store: {provider}"),
    ];
    if let Some(from) = plan.from_version.as_deref().or(managed) {
        lines.push(format!("Now installed: {from}"));
    }
    // What the plan does to the computer comes first and is shown whole: a card that cannot hold it is not shown.
    let changes: Vec<String> = plan
        .changes
        .iter()
        .map(|change| format!("{}: {} ({})", change.kind, change.target, change.detail))
        .collect();
    if changes.is_empty() {
        lines.push("It changes nothing outside the host's own folder.".to_owned());
    } else {
        lines.push("It changes, outside the host's own folder:".to_owned());
        listed_whole(&mut lines, "", changes)?;
    }
    if !plan.steps.is_empty() {
        lines.push("It runs, as this user:".to_owned());
        listed_whole(&mut lines, "", plan.steps.clone())?;
    }
    if !plan.notices.is_empty() {
        lines.push("Notices from the store:".to_owned());
        listed_whole(&mut lines, "", plan.notices.clone())?;
    }
    if let Some(bytes) = plan.bytes {
        lines.push(format!("Downloads about {bytes} bytes"));
    }
    lines.push(format!("It fetches {} file(s):", plan.downloads.len()));
    listed(
        &mut lines,
        "",
        plan.downloads
            .iter()
            .map(|download| format!("{} ({})", download.uri, check_words(&download.check))),
    );
    Ok(lines)
}
