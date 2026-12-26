//! Profile layers, loadouts, presets, overlay options, skill pins and the open settings of a source, read from the guatiao values a
//! document of canoa.cfg is.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use canoa::brand::CONFIG_FILE;
use std::path::Path;

use coqui_acp_api::guatiao::{FromValue, List, Map, Tag, TryAsRef, Value};
use indexmap::IndexMap;

use super::raw::{Named, RawAppAgent};
use super::sections::{directory_of, invalid};
use super::{
    AgentProfile, ConfigError, HostProfile, Loadout, LocalProfiles, MAX_NAME, McpChoice,
    OverlayFolder, Preset, Settings, cache_lifetime_named, check_name,
};
use crate::profile::{LayerKind, Profile};

/// The text a value is, when it is text.
pub(super) fn as_text(value: &Value) -> Option<&str> {
    <Value as TryAsRef<str>>::try_as_ref(value)
}

/// The table a value is, when it is one.
pub(super) fn as_table(value: &Value) -> Option<&Map> {
    <Value as TryAsRef<Map>>::try_as_ref(value)
}

/// The list a value is, when it is one.
pub(super) fn as_list(value: &Value) -> Option<&List> {
    <Value as TryAsRef<List>>::try_as_ref(value)
}

/// The flag a value is, when it is true or false.
pub(super) fn as_flag(value: &Value) -> Option<bool> {
    <Value as TryAsRef<bool>>::try_as_ref(value).copied()
}

/// Whether every number `value` holds is a number: a float that is not (`nan`, `inf`) is no setting a provider can be given.
fn finite(value: &Value) -> bool {
    match value.tag() {
        // A whole number too large for a float does not read as one, and is still a number.
        Ok(Tag::GUATIAO_NUMBER) => !f64::from_value(value).is_ok_and(|number| !number.is_finite()),
        Ok(Tag::GUATIAO_MAP) => as_table(value).is_none_or(|table| table.values().all(finite)),
        Ok(Tag::GUATIAO_LIST) => as_list(value).is_none_or(|items| items.iter().all(finite)),
        _ => true,
    }
}

/// The JSON object a table is, for the readers whose contract holds one (an overlay's options, an item's values).
fn object_of(value: &Value) -> Option<serde_json::Map<String, serde_json::Value>> {
    guatiao_serde::adapt::from_value(value).ok()
}

/// The settings a source is added with: a float that is not a number is refused as for any setting.
pub(super) fn source_settings_of(
    name: &str,
    table: Option<Map>,
) -> Result<Option<Map>, ConfigError> {
    table
        .map(|table| settings_of(name, table).map(Settings::into_map))
        .transpose()
}

/// The settings of a provider, a table of what JSON carries: a float that is not a number is refused.
pub(super) fn settings_of(name: &str, table: Map) -> Result<Settings, ConfigError> {
    if !table.values().all(finite) {
        return Err(invalid(
            name,
            "a setting holds a float that is not a number, which a provider cannot be given",
        ));
    }
    Ok(Settings::new(table))
}

/// A `[host.profiles]` table: `overlays` and `allow_mcp` taken out, the rest a profile of the person's own layer. Errors
/// name the profile and a setting, never a value.
pub(super) fn profile_of(
    name: &str,
    table: &Map,
    directory: &Path,
) -> Result<HostProfile, ConfigError> {
    let refused = |what: String| ConfigError::Invalid {
        entry: None,
        what: format!("profile {name}: {what}"),
    };
    let mut table = table.clone();
    if check_name(name).is_err() {
        return Err(ConfigError::Invalid {
            entry: None,
            what: format!(
                "a profile name has 1 to {MAX_NAME} letters, digits, hyphens or underscores"
            ),
        });
    }
    let overlays = match table.remove("overlays") {
        None => Vec::new(),
        Some(value) => match as_list(&value) {
            Some(items) => items
                .iter()
                .map(|item| match as_text(item) {
                    Some(text) if coqui_aos::valid_overlay_name(text) => Ok(text.to_owned()),
                    _ => Err(refused(
                        "overlays holds a name that is not an overlay's".to_owned(),
                    )),
                })
                .collect::<Result<Vec<_>, _>>()?,
            None => return Err(refused("overlays has the wrong type".to_owned())),
        },
    };
    let mut allow_mcp = BTreeMap::new();
    if let Some(value) = table.remove("allow_mcp") {
        let Some(allowed) = as_table(&value) else {
            return Err(refused("allow_mcp has the wrong type".to_owned()));
        };
        for entry in allowed.iter() {
            let server = entry.key();
            let digest = match as_text(entry.value()) {
                Some(text) if is_digest(text) => text.to_owned(),
                _ => {
                    return Err(refused(format!(
                        "allow_mcp.{server} is not sha256: and 64 hex digits"
                    )));
                }
            };
            if check_name(server).is_err() {
                return Err(refused(
                    "allow_mcp names a server that is not a server's name".to_owned(),
                ));
            }
            allow_mcp.insert(server.to_owned(), digest);
        }
    }
    let (allow_hooks, allow_any_hooks) = match table.remove("allow_hooks") {
        None => Default::default(),
        Some(value) => match as_table(&value) {
            Some(allowed) => {
                overlay_allowances(allowed).map_err(|what| refused(format!("allow_hooks{what}")))?
            }
            None => return Err(refused("allow_hooks has the wrong type".to_owned())),
        },
    };
    let profile =
        Profile::from_table(table, LayerKind::User).map_err(|error| refused(error.to_string()))?;
    Ok(HostProfile {
        profile,
        overlays,
        overlay_folders: BTreeMap::new(),
        allow_mcp,
        allow_hooks,
        allow_any_hooks,
        agent: None,
        off_mcp: BTreeSet::new(),
        directory: directory.to_owned(),
        skill_pins: BTreeMap::new(),
        options: BTreeMap::new(),
        kb_choice: BTreeMap::new(),
        chosen_skills: Vec::new(),
        loadouts: IndexMap::new(),
        default_loadout: None,
        client_loadouts: BTreeMap::new(),
        presets: IndexMap::new(),
        items: crate::profile::ItemSet::default(),
        session: None,
        protected: None,
        approvers: crate::approve::Approvers::default(),
    })
}

/// The top-level `[profile]`, `[overlays]` and each agent's `profile` and `mcp`. Errors name a table and a setting, never a value.
pub(super) fn local_profiles_of(
    profile: Option<Map>,
    overlays: &Named<Value>,
    agents: &Named<RawAppAgent>,
    base: &Path,
) -> Result<LocalProfiles, ConfigError> {
    let invalid = |what: String| ConfigError::Invalid { entry: None, what };
    let directory = directory_of(base);
    let profile = profile
        .map(|table| {
            Profile::from_table(table, LayerKind::User)
                .map_err(|error| invalid(format!("profile: {error}")))
        })
        .transpose()?;
    let mut names = Vec::new();
    for name in overlays.keys() {
        if !coqui_aos::valid_overlay_name(name) {
            return Err(invalid(
                "overlays holds a name that is not an overlay's".to_owned(),
            ));
        }
        names.push(name.clone());
    }
    let mut by_agent = IndexMap::new();
    for (label, agent) in agents.iter() {
        let mut layer = AgentProfile::default();
        if let Some(own) = &agent.profile {
            layer.profile = Some(
                Profile::from_table(own.clone(), LayerKind::Agent)
                    .map_err(|error| invalid(format!("agents.{label}.profile: {error}")))?,
            );
        }
        if let Some(choices) = &agent.mcp {
            for entry in choices.iter() {
                let server = entry.key();
                let choice = match (as_flag(entry.value()), as_text(entry.value())) {
                    (Some(true), _) => McpChoice::On,
                    (Some(false), _) => McpChoice::Off,
                    (None, Some(digest)) if is_digest(digest) => McpChoice::At(digest.to_owned()),
                    _ => {
                        return Err(invalid(format!(
                            "agents.{label}.mcp.{server} is true, false or a sha256: digest"
                        )));
                    }
                };
                layer.mcp.insert(server.to_owned(), choice);
            }
        }
        if let Some(allowed) = &agent.hooks {
            (layer.hooks, layer.any_hooks) = overlay_allowances(allowed)
                .map_err(|what| invalid(format!("agents.{label}.hooks{what}")))?;
        }
        if layer.profile.is_some()
            || !layer.mcp.is_empty()
            || !layer.hooks.is_empty()
            || !layer.any_hooks.is_empty()
        {
            by_agent.insert(label.clone(), layer);
        }
    }
    Ok(LocalProfiles {
        profile,
        overlays: names,
        overlay_folders: overlay_folders_of(overlays, &directory)?,
        agents: by_agent,
        directory,
        skill_pins: BTreeMap::new(),
        options: BTreeMap::new(),
        kb_choice: BTreeMap::new(),
        loadouts: IndexMap::new(),
        default_loadout: None,
        client_loadouts: BTreeMap::new(),
        presets: IndexMap::new(),
        protected: None,
        approvers: crate::approve::Approvers::default(),
    })
}

/// The overlays a table allows at a tree digest, and those it allows with `true`.
pub(super) type Allowances = (BTreeMap<String, String>, BTreeSet<String>);

/// A table of overlay names, each `true` or the tree digest it is allowed at. The error completes a setting's name and
/// never quotes a value.
pub(super) fn overlay_allowances(allowed: &Map) -> Result<Allowances, String> {
    let mut out = BTreeMap::new();
    let mut any = BTreeSet::new();
    for entry in allowed.iter() {
        let overlay = entry.key();
        if !coqui_aos::valid_overlay_name(overlay) {
            return Err(" names something that is not an overlay's name".to_owned());
        }
        match (as_flag(entry.value()), as_text(entry.value())) {
            (Some(true), _) => {
                any.insert(overlay.to_owned());
            }
            (None, Some(text)) if is_digest(text) => {
                out.insert(overlay.to_owned(), text.to_owned());
            }
            _ => {
                return Err(format!(
                    ".{overlay} is not true or sha256: and 64 hex digits"
                ));
            }
        }
    }
    Ok((out, any))
}

/// `[overlays.NAME] dir`: the folder each such overlay is read from, a relative one taken from `base`. An entry with a
/// `source` is installed from it and names no folder.
fn overlay_folders_of(
    overlays: &Named<Value>,
    base: &Path,
) -> Result<BTreeMap<String, OverlayFolder>, ConfigError> {
    let mut out = BTreeMap::new();
    for (name, entry) in overlays.iter() {
        let Some(table) = as_table(entry) else {
            continue;
        };
        let (Some(dir), None) = (table.get("dir"), table.get("source")) else {
            continue;
        };
        let invalid = |what: &str| ConfigError::Invalid {
            entry: None,
            what: format!("overlays.{name}.{what}"),
        };
        let dir = as_text(dir)
            .filter(|text| !text.is_empty() && !text.chars().any(char::is_control))
            .ok_or_else(|| invalid("dir is the path of a folder"))?;
        let pin = match table.get("pin") {
            None => None,
            Some(value) => Some(
                as_text(value)
                    .filter(|text| coqui_aos::Digest::parse(text).is_ok())
                    .ok_or_else(|| invalid("pin is sha256: and 64 hex digits"))?
                    .to_owned(),
            ),
        };
        out.insert(
            name.clone(),
            OverlayFolder {
                // Read through its components, so that `/` written on Windows is the system's own separator.
                dir: base.join(dir).components().collect(),
                pin,
                refused: None,
            },
        );
    }
    Ok(out)
}

/// `true` in an allowance is for a folder overlay only: what is installed from a source is allowed at its digest.
pub(super) fn any_hooks_are_folders(
    table: &str,
    any: &BTreeSet<String>,
    folders: &BTreeMap<String, OverlayFolder>,
) -> Result<(), ConfigError> {
    match any.iter().find(|name| !folders.contains_key(*name)) {
        None => Ok(()),
        Some(name) => Err(ConfigError::Invalid {
            entry: None,
            what: format!(
                "{table}.{name} = true is only for an overlay [overlays] names by folder (dir); one installed from a \
                 source is allowed at its digest, sha256: and 64 hex digits"
            ),
        }),
    }
}

/// `[loadouts.NAME]`: each a description and lists of overlay, skill and server names. Errors name the table and the key, never
/// a value.
pub(super) fn loadouts_of(raw: &Named<Value>) -> Result<IndexMap<String, Loadout>, ConfigError> {
    let invalid = |what: String| ConfigError::Invalid { entry: None, what };
    let mut out = IndexMap::new();
    for (name, table) in raw.iter() {
        if !crate::profile::entry_name(name) {
            return Err(invalid(
                "loadouts holds a name of more than letters, digits, - and _, or of over 64 characters".to_owned(),
            ));
        }
        let Some(table) = as_table(table) else {
            return Err(invalid(format!("loadouts.{name} is not a table")));
        };
        let mut loadout = Loadout::default();
        for entry in table.iter() {
            let (key, value) = (entry.key(), entry.value());
            let refused = |what: &str| invalid(format!("loadouts.{name}.{key} {what}"));
            match key {
                "description" => {
                    let Some(text) = as_text(value) else {
                        return Err(refused("is not text"));
                    };
                    text.clone_into(&mut loadout.description);
                }
                "overlays" | "skills" | "mcp" => {
                    let Some(items) = as_list(value) else {
                        return Err(refused("is not a list of names"));
                    };
                    let mut names: Vec<String> = Vec::new();
                    for item in items.iter() {
                        let Some(item) = as_text(item) else {
                            return Err(refused("is not a list of names"));
                        };
                        let fits = match key {
                            "overlays" => coqui_aos::valid_overlay_name(item),
                            "skills" => crate::profile::hosted::fetched::confined(item),
                            _ => crate::profile::entry_name(item),
                        };
                        if !fits {
                            return Err(refused("names something that is not a name of its kind"));
                        }
                        if !names.iter().any(|held| held.eq_ignore_ascii_case(item)) {
                            names.push(item.to_owned());
                        }
                    }
                    match key {
                        "overlays" => loadout.overlays = names,
                        "skills" => loadout.skills = names,
                        _ => loadout.mcp = names,
                    }
                }
                _ => {
                    return Err(refused(
                        "is not a loadout setting: description, overlays, skills and mcp are",
                    ));
                }
            }
        }
        out.insert(name.clone(), loadout);
    }
    Ok(out)
}

/// Whether `name` is one a profile may have: 1 to 64 of ASCII letters, digits, spaces, `-`, `_` and `.`, with no space at either
/// end. A profile is chosen by its name in a footer, so it may read as words.
fn preset_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && !name.starts_with(' ')
        && !name.ends_with(' ')
        && name
            .chars()
            .all(|each| each.is_ascii_alphanumeric() || matches!(each, ' ' | '-' | '_' | '.'))
}

/// `[profiles.NAME]`: each a source, model, effort, mode, starting instructions, cache lifetime and loadout, all optional. Errors
/// name the table and the key, never a value. A loadout the file no longer holds is not refused here: a session that names the
/// preset starts with the default loadout and says so.
pub(super) fn presets_of(raw: &Named<Value>) -> Result<IndexMap<String, Preset>, ConfigError> {
    let invalid = |what: String| ConfigError::Invalid { entry: None, what };
    let mut out = IndexMap::new();
    for (name, table) in raw.iter() {
        if !preset_name(name) {
            return Err(invalid(
                "profiles holds a name of more than letters, digits, spaces, - _ and ., or one that begins or ends with a space, or of over 64 characters".to_owned(),
            ));
        }
        let Some(table) = as_table(table) else {
            return Err(invalid(format!("profiles.{name} is not a table")));
        };
        let mut preset = Preset::default();
        let mut scalars = Map::new();
        for entry in table.iter() {
            let (key, value) = (entry.key(), entry.value());
            let refused = |what: &str| invalid(format!("profiles.{name}.{key} {what}"));
            if key == "items" {
                let Some(items) = as_table(value) else {
                    return Err(refused("is not a table of items"));
                };
                for item in items.iter() {
                    let (id, values) = (item.key(), item.value());
                    let word = !id.is_empty()
                        && id.len() <= 32
                        && id.bytes().all(|byte| {
                            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_'
                        });
                    if !word || crate::profile::items::SETTING_IDS.contains(&id) {
                        return Err(invalid(format!(
                            "profiles.{name}.items.{id} is not the id of an item a provider adds"
                        )));
                    }
                    if as_table(values).is_none() {
                        return Err(invalid(format!(
                            "profiles.{name}.items.{id} is not a table"
                        )));
                    }
                    let Some(values) = object_of(values) else {
                        return Err(invalid(format!(
                            "profiles.{name}.items.{id} cannot be read"
                        )));
                    };
                    preset.items.insert(id.to_owned(), values);
                }
                continue;
            }
            if key == "access" {
                let mut only = Map::new();
                only.set(key, value.clone());
                let own = Profile::from_table(only, LayerKind::Session)
                    .map_err(|error| invalid(format!("profiles.{name}: {error}")))?;
                preset.access = own.access;
                continue;
            }
            let Some(text) = as_text(value) else {
                return Err(refused("is not text"));
            };
            if text.is_empty() || text.contains('\0') {
                return Err(refused("is empty or holds a NUL"));
            }
            match key {
                "source" => preset.source = Some(text.to_owned()),
                "model" | "effort" | "mode" => {
                    scalars.set(key, value.clone());
                }
                "context" => preset.context = Some(text.to_owned()),
                "cache_lifetime" => {
                    if cache_lifetime_named(text).is_none() {
                        return Err(refused("is not default, off, short or long"));
                    }
                    preset.cache_lifetime = Some(text.to_owned());
                }
                "loadout" => {
                    if !crate::profile::entry_name(text) {
                        return Err(refused("is not a loadout's name"));
                    }
                    preset.loadout = Some(text.to_owned());
                }
                _ => {
                    return Err(refused(
                        "is not a profile setting: source, model, effort, mode, access, context, cache_lifetime, loadout and items are",
                    ));
                }
            }
        }
        let own = Profile::from_table(scalars, LayerKind::Session)
            .map_err(|error| invalid(format!("profiles.{name}: {error}")))?;
        preset.model = own.model;
        preset.effort = own.effort;
        preset.mode = own.mode;
        out.insert(name.clone(), preset);
    }
    Ok(out)
}

/// The kinds of client that can tell the host which it is, in `initialize`'s `_meta`, and so have a default loadout of their own in
/// `[defaults.clients]`: a browser's side panel, and the Outlook, Word, Excel and PowerPoint task panes.
pub const CLIENT_KINDS: [&str; 5] = ["browser", "outlook", "word", "excel", "powerpoint"];

/// `[defaults.clients]`: the loadout a session whose client is of each kind starts with when it names none. A kind that is not
/// one of [`CLIENT_KINDS`], and a value that is not text, refuse the file. A name `[loadouts]` no longer holds (deleted by hand) does
/// not: a connection of that kind says so in its report and gets the default.
pub(super) fn client_loadouts_of(
    defaults: Option<&Map>,
) -> Result<BTreeMap<String, String>, ConfigError> {
    let invalid = |what: String| ConfigError::Invalid { entry: None, what };
    let Some(value) = defaults.and_then(|table| table.get("clients")) else {
        return Ok(BTreeMap::new());
    };
    let table =
        as_table(value).ok_or_else(|| invalid("[defaults.clients] is a table".to_owned()))?;
    let mut out = BTreeMap::new();
    for entry in table.iter() {
        let kind = entry.key();
        if !CLIENT_KINDS.contains(&kind) {
            return Err(invalid(format!(
                "[defaults.clients] {kind} is not a kind of client: {}",
                CLIENT_KINDS.join(", ")
            )));
        }
        let named = as_text(entry.value()).ok_or_else(|| {
            invalid(format!(
                "[defaults.clients] {kind} is the name of a loadout"
            ))
        })?;
        out.insert(kind.to_owned(), named.to_owned());
    }
    Ok(out)
}

/// `[defaults] loadout`: the loadout a session with none named starts with. The rest of the table is the app's.
pub(super) fn default_loadout_of(
    defaults: Option<&Map>,
    loadouts: &IndexMap<String, Loadout>,
) -> Result<Option<String>, ConfigError> {
    let Some(value) = defaults.and_then(|table| table.get("loadout")) else {
        return Ok(None);
    };
    let named = as_text(value)
        .filter(|name| loadouts.contains_key(*name))
        .ok_or_else(|| ConfigError::Invalid {
            entry: None,
            what: "[defaults] loadout is not the name of a loadout in [loadouts]".to_owned(),
        })?;
    Ok(Some(named.to_owned()))
}

/// `[skill_pins]`: a skill's name (compared without regard to ASCII case) and the `sha256:` tree digest it must have.
pub(super) fn skill_pins_of(table: &Map) -> Result<BTreeMap<String, String>, ConfigError> {
    let refused = |what: &str| ConfigError::Invalid {
        entry: None,
        what: format!("[skill_pins] {what}"),
    };
    let mut out = BTreeMap::new();
    for entry in table.iter() {
        let name = entry.key();
        if !crate::profile::hosted::fetched::confined(name) {
            return Err(refused("names something that is not a skill's name"));
        }
        let Some(text) = as_text(entry.value()) else {
            return Err(refused("holds a value that is not a digest"));
        };
        let Ok(digest) = coqui_aos::Digest::parse(text) else {
            return Err(refused(
                "holds a value that is not sha256: and 64 hex digits",
            ));
        };
        if out
            .insert(name.to_ascii_lowercase(), digest.to_string())
            .is_some()
        {
            return Err(refused("names a skill twice, spelt in another case"));
        }
    }
    Ok(out)
}

/// `[overlays.NAME] options`: a table of option names and values, by overlay. Whether an option is declared and of what
/// type is for the overlay's manifest to say, so the errors name a table and never a value.
pub(super) fn overlay_options_of(
    overlays: &Named<Value>,
) -> Result<BTreeMap<String, coqui_aos::Document>, ConfigError> {
    let mut out = BTreeMap::new();
    for (name, entry) in overlays.iter() {
        let Some(options) = as_table(entry).and_then(|entry| entry.get("options")) else {
            continue;
        };
        let invalid = || ConfigError::Invalid {
            entry: None,
            what: format!("overlays.{name}.options is not a table of values"),
        };
        if as_table(options).is_none() {
            return Err(invalid());
        }
        let Some(values) = object_of(options) else {
            return Err(invalid());
        };
        out.insert(name.clone(), values);
    }
    Ok(out)
}

/// `[overlays.NAME] kb`: `"index"` serves the overlay's knowledge through the `canoa-kb` tools, `"files"` puts it in the context
/// whole. An overlay with no key is absent: its own `[knowledge] serve` hint decides.
pub(super) fn overlay_kb_of(
    overlays: &Named<Value>,
) -> Result<BTreeMap<String, bool>, ConfigError> {
    let mut out = BTreeMap::new();
    for (name, entry) in overlays.iter() {
        let Some(choice) = as_table(entry).and_then(|entry| entry.get("kb")) else {
            continue;
        };
        match as_text(choice) {
            Some("index") => {
                out.insert(name.clone(), true);
            }
            Some("files") => {
                out.insert(name.clone(), false);
            }
            _ => {
                return Err(ConfigError::Invalid {
                    entry: None,
                    what: format!("overlays.{name}.kb is \"index\" or \"files\""),
                });
            }
        }
    }
    Ok(out)
}

/// `sha256:` and 64 lower-case hex digits.
fn is_digest(text: &str) -> bool {
    text.strip_prefix("sha256:").is_some_and(|hex| {
        hex.len() == 64
            && hex
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    })
}

/// The source settings read as lists of paths: `dirs` and `manifests` by every Guatiao bridge source, `paths` by Python's,
/// `import_dirs` by the registry. A source may resolve a relative one against whatever working directory it has later, or
/// against its own file's, so each is made absolute here.
const PATH_LISTS: [&str; 5] = ["dirs", "manifests", "paths", "import_dirs", "kinds"];

/// The source settings read as one path: `home`, the Python installation Python's source runs from.
const PATHS: [&str; 1] = ["home"];

pub(super) fn absolute_paths(
    name: &str,
    directory: &Path,
    settings: &mut Settings,
) -> Result<(), ConfigError> {
    let absolute = |text: &str| -> Result<String, ConfigError> {
        let path = directory.join(text);
        let path = std::path::absolute(&path).unwrap_or(path);
        Ok(path
            .to_str()
            .ok_or_else(|| invalid(name, &format!("{CONFIG_FILE}'s directory is not Unicode, so a relative path cannot be made absolute")))?
            .to_owned())
    };
    for key in PATH_LISTS {
        let Some(items) = settings
            .0
            .get(key)
            .and_then(<Value as TryAsRef<List>>::try_as_ref)
        else {
            continue;
        };
        let mut made = List::new();
        for item in items.iter() {
            match <Value as TryAsRef<str>>::try_as_ref(item) {
                Some(text) => made.push(absolute(text)?.as_str()),
                None => made.push(item.clone()),
            }
        }
        settings.0.set(key, made);
    }
    for key in PATHS {
        if let Some(text) = settings.text(key) {
            let made = absolute(text)?;
            settings.0.set(key, made.as_str());
        }
    }
    Ok(())
}
