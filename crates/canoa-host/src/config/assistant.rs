//! `[host.assistant]`: the one lasting conversation of the person, which entry or role runs it, the preset it starts with and the
//! folder it works in.

use alloc::string::String;
use std::path::PathBuf;

use indexmap::IndexMap;

use super::entries::{Entry, RoleConfig};
use super::raw::RawAssistant;
use super::types::Preset;
use super::{ConfigError, DEFAULT_PRESET};

/// What runs the assistant's session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AssistantSource {
    /// A `[host.roles.NAME]`: the member with usage left starts a new session.
    Role(String),
    /// A `[host.agents.NAME]` with `shared = true`.
    Entry(String),
}

impl AssistantSource {
    /// The name of the entry or role.
    #[must_use]
    pub fn name(&self) -> &str {
        match self {
            Self::Role(name) | Self::Entry(name) => name,
        }
    }
}

/// `[host.assistant]`.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct AssistantConfig {
    /// `role` or `entry`: exactly one of the two.
    pub source: AssistantSource,
    /// `preset`: a `[profiles.NAME]` its session starts with.
    pub preset: Option<String>,
    /// `folder`: its working folder; a relative one is under `<Documents>/<product folder>/`.
    pub folder: PathBuf,
}

impl AssistantConfig {
    /// The default of `folder`.
    pub const DEFAULT_FOLDER: &'static str = "assistant";
}

fn refuse(what: String) -> ConfigError {
    ConfigError::Invalid {
        entry: None,
        what: format!("host.assistant: {what}"),
    }
}

fn shared_entry(entries: &[Entry], name: &str) -> Result<(), ConfigError> {
    match entries.iter().find(|entry| entry.name == name) {
        None => Err(refuse(format!(
            "entry names {name:?}, which is no [host.agents.{name}]"
        ))),
        Some(entry) if !entry.shared => Err(refuse(format!(
            "the entry {name} is not shared: its session would end with the connection that opened it, so the assistant needs shared = true on [host.agents.{name}]"
        ))),
        Some(_) => Ok(()),
    }
}

/// `[host.assistant]`, checked against the entries, roles and presets of the same file.
pub(super) fn assistant_of(
    raw: Option<RawAssistant>,
    entries: &[Entry],
    roles: &IndexMap<String, RoleConfig>,
    presets: &IndexMap<String, Preset>,
) -> Result<Option<AssistantConfig>, ConfigError> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let source = match (raw.role, raw.entry) {
        (Some(_), Some(_)) => {
            return Err(refuse(
                "role and entry are both named: name one of them".to_owned(),
            ));
        }
        (None, None) => {
            return Err(refuse(
                "name a role (a [host.roles.NAME]) or an entry (a shared [host.agents.NAME])"
                    .to_owned(),
            ));
        }
        (Some(name), None) => {
            let Some(role) = roles.get(&name) else {
                return Err(refuse(format!(
                    "role names {name:?}, which is no [host.roles.{name}]"
                )));
            };
            for member in &role.members {
                shared_entry(entries, &member.agent).map_err(|_| {
                    refuse(format!(
                        "the role {name} has the member {}, whose entry {} is not a shared [host.agents.{}]: every member of the assistant's role needs shared = true",
                        member.id(),
                        member.agent,
                        member.agent
                    ))
                })?;
            }
            AssistantSource::Role(name)
        }
        (None, Some(name)) => {
            shared_entry(entries, &name)?;
            AssistantSource::Entry(name)
        }
    };
    if let Some(preset) = &raw.preset
        && preset != DEFAULT_PRESET
        && !presets.contains_key(preset)
    {
        return Err(refuse(format!(
            "preset names {preset:?}, which is no [profiles.{preset}]"
        )));
    }
    let folder = match raw.folder {
        None => AssistantConfig::DEFAULT_FOLDER.to_owned(),
        Some(folder) if folder.trim().is_empty() => {
            return Err(refuse("folder is blank".to_owned()));
        }
        Some(folder) => folder,
    };
    Ok(Some(AssistantConfig {
        source,
        preset: raw.preset,
        folder: PathBuf::from(folder),
    }))
}
