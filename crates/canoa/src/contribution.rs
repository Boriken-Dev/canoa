//! The `extension_contribution` kind: what an extension gives the host besides its providers, as plain data.
//!
//! A provider of this kind answers, for one extension, the environment variables every program the host starts gets (`env`), the
//! settings that sit below the person's canoa.cfg (`defaults`) or above it (`enforced`), values other providers read (`shared`, kept
//! under `[ext.ID]`) and the host services it declares (`services`: a provider of any kind, made once per host and looked up by
//! name). The host reads them once its libraries are loaded and again when the set of libraries or the person's `[ext.ID]` changes.
//!
//! The kind is flat data, so a library written in Python or JavaScript can serve it. The rules every host applies to what it
//! answers are functions here ([`apply_env`], [`strip_protected`], [`enforced_paths`], [`conflicts`]), so they are the same wherever
//! the kind is read.
//!
//! The models are plain data, the same in every language.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use coqui_acp_api::guatiao::library::ProviderError;
use coqui_acp_api::guatiao::{FromValue, Schema, ToValue, Value};
use serde_json::{Map, Value as Json};

use crate::config_store::value_of;
use crate::reach::HostReach;

/// The name of the `extension_contribution` kind.
pub const KIND: &str = "extension_contribution";

/// The longest extension id and service name.
pub const MAX_ID: usize = 32;
/// The longest service name.
pub const MAX_SERVICE: usize = 64;

/// What an extension is, from [`ExtensionContribution::describe`].
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct ContributionInfo {
    /// The key of its `[ext.ID]` table and the name Settings and a variable's layer show: 1 to 32 of `a-z`, `0-9` and `_`.
    pub id: String,
    /// What a person calls it.
    pub title: String,
}

impl ContributionInfo {
    /// An extension called `id` and titled `title`.
    #[must_use]
    pub fn new(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
        }
    }

    /// Why this description cannot be used, or `None` when it can.
    #[must_use]
    pub fn problem(&self) -> Option<String> {
        let word = !self.id.is_empty()
            && self.id.len() <= MAX_ID
            && self
                .id
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_');
        if !word {
            return Some(alloc::format!(
                "the extension id {:?} is not 1 to {MAX_ID} lower-case letters, digits and _",
                self.id
            ));
        }
        self.title
            .trim()
            .is_empty()
            .then(|| alloc::format!("the extension {:?} has no title", self.id))
    }
}

/// What a contribution is asked for.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct ContributeRequest {
    /// The operating system the host runs on (`windows`, `linux`, `macos`).
    pub os: String,
    /// The processor architecture (`x86_64`, `aarch64`).
    pub arch: String,
    /// The person's own `[ext.ID]` table, from the files alone, as a map.
    pub settings: Value,
}

impl ContributeRequest {
    /// A request on `os` and `arch` with the person's `settings`.
    #[must_use]
    pub fn new(os: impl Into<String>, arch: impl Into<String>, settings: Value) -> Self {
        Self {
            os: os.into(),
            arch: arch.into(),
            settings,
        }
    }
}

/// What an environment operation does to a variable.
#[derive(ToValue, FromValue, Schema, Debug, Clone, Copy, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao, rename_all = "snake_case")]
pub enum EnvAction {
    /// Sets it, replacing what is there.
    Set,
    /// Sets it only when nothing above has it set, the process's own environment included.
    SetDefault,
    /// Puts the value's entries first in the variable, read as a list of paths; an entry already in it is not added twice.
    Prepend,
    /// Puts the value's entries last in the variable, read as a list of paths; an entry already in it is not added twice.
    Append,
    /// Takes it out of the environment.
    Remove,
}

/// One operation on an environment variable.
///
/// Its value is exactly one of `value` (text), `secret` (the id of a secret of the host's store) and `template` (text with
/// `{secret:ID}` and, for what a daemon publishes, `{port}`), for every action but [`EnvAction::Remove`]. A secret is read when a
/// process starts and never held in a layer, a document, a log or a report: [`EnvOp`]'s `Debug` leaves `value` out.
#[derive(ToValue, FromValue, Schema, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct EnvOp {
    /// The variable's name.
    pub name: String,
    /// What to do to it.
    pub action: EnvAction,
    /// The value as text. Never a credential: a credential is a `secret` or in a `template`.
    pub value: Option<String>,
    /// The id of a secret of the host's store, whose content is the value.
    pub secret: Option<String>,
    /// The value as text with `{secret:ID}` (a secret of the host's store) and `{port}` (the port a daemon announced) in it.
    pub template: Option<String>,
    /// Who sees it: `all` (every program the host starts and every agent session), `agents` (every agent session), `harness:ID`
    /// (only a session of that harness, the id profile items use) or `reach` (only processes a script starts through the host's
    /// reach). None given is `all`.
    #[map(default)]
    pub scope: Vec<String>,
    /// The places it applies in: `here` (this computer), an environment's name, or `*`. None given is `here`.
    #[map(default)]
    pub places: Vec<String>,
}

impl EnvOp {
    /// `action` on `name` with `value`, for every scope, here.
    #[must_use]
    pub fn new(name: impl Into<String>, action: EnvAction, value: Option<String>) -> Self {
        Self {
            name: name.into(),
            action,
            value,
            secret: None,
            template: None,
            scope: Vec::new(),
            places: Vec::new(),
        }
    }

    /// `action` on `name` with the content of the secret `secret` as its value.
    #[must_use]
    pub fn from_secret(
        name: impl Into<String>,
        action: EnvAction,
        secret: impl Into<String>,
    ) -> Self {
        let mut op = Self::new(name, action, None);
        op.secret = Some(secret.into());
        op
    }

    /// `action` on `name` with `template` as its value.
    #[must_use]
    pub fn from_template(
        name: impl Into<String>,
        action: EnvAction,
        template: impl Into<String>,
    ) -> Self {
        let mut op = Self::new(name, action, None);
        op.template = Some(template.into());
        op
    }

    /// This operation, for the scopes `scope` names (`all`, `agents`, `harness:ID`, `reach`).
    #[must_use]
    pub fn scoped(mut self, scope: &[&str]) -> Self {
        self.scope = scope.iter().map(|each| (*each).to_owned()).collect();
        self
    }

    /// Whether its value is read from a secret or a template when a process starts, not taken as it stands.
    #[must_use]
    pub fn is_resolved_at_start(&self) -> bool {
        self.secret.is_some() || self.template.is_some()
    }

    /// Why this operation cannot be applied, or `None` when it can.
    #[must_use]
    pub fn problem(&self) -> Option<String> {
        if self.name.is_empty()
            || self.name.len() > 128
            || self.name.contains(['=', '\0'])
            || self.name.chars().any(char::is_whitespace)
        {
            return Some(alloc::format!(
                "the variable name {:?} is not a name",
                self.name
            ));
        }
        let given = [
            self.value.is_some(),
            self.secret.is_some(),
            self.template.is_some(),
        ]
        .into_iter()
        .filter(|set| *set)
        .count();
        let own = match (self.action, given) {
            (EnvAction::Remove, 0) => None,
            (EnvAction::Remove, _) => Some(alloc::format!("removing {} takes no value", self.name)),
            (_, 0) => Some(alloc::format!("{} has no value", self.name)),
            (_, 1) => self.checked_value(),
            (_, _) => Some(alloc::format!(
                "{} gives more than one of value, secret and template",
                self.name
            )),
        };
        own.or_else(|| {
            self.scope
                .iter()
                .find(|scope| Scope::parse(scope).is_none())
                .map(|scope| {
                    alloc::format!("{} names the scope {scope:?}, which is none", self.name)
                })
        })
    }

    /// What is wrong with the one value this operation gives, or `None`.
    fn checked_value(&self) -> Option<String> {
        if let Some(value) = &self.value {
            return value
                .contains('\0')
                .then(|| alloc::format!("the value of {} holds a NUL", self.name));
        }
        if let Some(secret) = &self.secret {
            return (!crate::setup::word(secret, MAX_SERVICE)).then(|| {
                alloc::format!("{} names the secret {secret:?}, which is no id", self.name)
            });
        }
        let template = self.template.as_deref()?;
        if template.contains('\0') {
            return Some(alloc::format!("the template of {} holds a NUL", self.name));
        }
        secret_ids(template)
            .into_iter()
            .find(|id| !crate::setup::word(id, MAX_SERVICE))
            .map(|id| {
                alloc::format!(
                    "the template of {} names the secret {id:?}, which is no id",
                    self.name
                )
            })
    }
}

/// The value of an operation is never in `Debug`: it may be what a secret held when a process started.
impl core::fmt::Debug for EnvOp {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("EnvOp")
            .field("name", &self.name)
            .field("action", &self.action)
            .field("value", &self.value.as_ref().map(|_| ".."))
            .field("secret", &self.secret)
            .field("template", &self.template)
            .field("scope", &self.scope)
            .field("places", &self.places)
            .finish()
    }
}

/// The ids of the secrets `{secret:ID}` names in `text`.
#[must_use]
pub fn secret_ids(text: &str) -> Vec<String> {
    let mut ids = Vec::new();
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else { break };
        if let Some(id) = after[..close].strip_prefix("secret:") {
            ids.push(id.to_owned());
        }
        rest = &after[close + 1..];
    }
    ids
}

/// `text` with `{port}` made `port` (left as it is when none is given) and each `{secret:ID}` made what `secret` answers for `ID`.
/// Anything else in braces stays as it is.
///
/// # Errors
///
/// The id of the first secret `secret` has no value for.
pub fn render(
    text: &str,
    port: Option<u16>,
    secret: &mut dyn FnMut(&str) -> Option<String>,
) -> Result<String, String> {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else {
            out.push_str(&rest[open..]);
            return Ok(out);
        };
        let inner = &after[..close];
        if inner == "port" {
            match port {
                Some(port) => out.push_str(&alloc::string::ToString::to_string(&port)),
                None => out.push_str("{port}"),
            }
        } else if let Some(id) = inner.strip_prefix("secret:") {
            out.push_str(&secret(id).ok_or_else(|| id.to_owned())?);
        } else {
            out.push('{');
            out.push_str(inner);
            out.push('}');
        }
        rest = &after[close + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

/// `value` with `{port}` made `port` in every text of it, recursively.
pub fn fill_port(value: &mut Json, port: u16) {
    match value {
        Json::String(text) => {
            if text.contains("{port}") {
                *text = text.replace("{port}", &alloc::string::ToString::to_string(&port));
            }
        }
        Json::Array(items) => items.iter_mut().for_each(|item| fill_port(item, port)),
        Json::Object(table) => table.values_mut().for_each(|item| fill_port(item, port)),
        _ => {}
    }
}

/// A process an extension has the host keep for as long as the host runs: a provider of the `host_daemon` kind of its library says
/// how to run it ([`crate::host_daemon`]).
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct DaemonDecl {
    /// Its name, unique among the host's daemons of this extension: 1 to 64 of `a-z`, `0-9`, `_`, `.` and `-`.
    pub name: String,
    /// The provider's id in this library, of the `host_daemon` kind.
    pub provider: String,
    /// What a person calls it.
    pub title: Option<String>,
    /// What must be in place before it starts. It stays stopped, with the first need not met as its reason, until all are.
    #[map(default)]
    pub needs: Vec<crate::setup::Need>,
    /// Whether the host waits for it to be ready (at most `[host] daemon_wait_seconds`) before it serves, so the first session never
    /// runs around it.
    #[map(default)]
    pub required: bool,
}

impl DaemonDecl {
    /// The daemon `name`, which `provider` plans.
    #[must_use]
    pub fn new(name: impl Into<String>, provider: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            provider: provider.into(),
            title: None,
            needs: Vec::new(),
            required: false,
        }
    }

    /// This daemon, with `need` in place before it starts.
    #[must_use]
    pub fn needing(mut self, need: crate::setup::Need) -> Self {
        self.needs.push(need);
        self
    }

    /// This daemon, which the host waits for before it serves.
    #[must_use]
    pub fn required(mut self) -> Self {
        self.required = true;
        self
    }

    /// Why this declaration cannot be used, or `None` when it can.
    #[must_use]
    pub fn problem(&self) -> Option<String> {
        if !crate::setup::word(&self.name, MAX_SERVICE) {
            return Some(alloc::format!(
                "the daemon name {:?} is not 1 to {MAX_SERVICE} of a-z, 0-9, _, . and -",
                self.name
            ));
        }
        if self.provider.is_empty() {
            return Some(alloc::format!("the daemon {} names no provider", self.name));
        }
        if let Some(id) = crate::setup::repeated(&self.needs).first() {
            return Some(alloc::format!(
                "the daemon {} lists the need {id} twice",
                self.name
            ));
        }
        self.needs.iter().find_map(crate::setup::Need::problem)
    }
}

/// A host service an extension declares: a provider of its library, of any kind, made once per host.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct ServiceDecl {
    /// The name callers look it up by: 1 to 64 of `a-z`, `0-9`, `_`, `.` and `-`.
    pub name: String,
    /// The kind the provider serves.
    pub kind: String,
    /// The provider's id in this library.
    pub provider: String,
    /// What a person calls it.
    pub title: Option<String>,
}

impl ServiceDecl {
    /// The service `name`, which `provider` of `kind` answers.
    #[must_use]
    pub fn new(
        name: impl Into<String>,
        kind: impl Into<String>,
        provider: impl Into<String>,
    ) -> Self {
        Self {
            name: name.into(),
            kind: kind.into(),
            provider: provider.into(),
            title: None,
        }
    }

    /// Why this declaration cannot be used, or `None` when it can.
    #[must_use]
    pub fn problem(&self) -> Option<String> {
        let word = !self.name.is_empty()
            && self.name.len() <= MAX_SERVICE
            && self.name.bytes().all(|byte| {
                byte.is_ascii_lowercase()
                    || byte.is_ascii_digit()
                    || matches!(byte, b'_' | b'.' | b'-')
            });
        if !word {
            return Some(alloc::format!(
                "the service name {:?} is not 1 to {MAX_SERVICE} of a-z, 0-9, _, . and -",
                self.name
            ));
        }
        (self.kind.is_empty() || self.provider.is_empty())
            .then(|| alloc::format!("the service {} names no kind or provider", self.name))
    }
}

/// What an extension contributes, from [`ExtensionContribution::contribute`].
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct Contribution {
    /// The operations on environment variables.
    #[map(default)]
    pub env: Vec<EnvOp>,
    /// Settings below the person's canoa.cfg, as a map of tables merged as a canoa.cfg layer is.
    pub defaults: Value,
    /// Settings above the person's canoa.cfg, in the same shape: shown read-only, and a change that touches one is refused.
    pub enforced: Value,
    /// Values other providers read, as a map: they are kept under `[ext.ID]`, in `defaults`' layer.
    pub shared: Value,
    /// The host services it declares.
    #[map(default)]
    pub services: Vec<ServiceDecl>,
    /// The processes it has the host keep running.
    #[map(default)]
    pub daemons: Vec<DaemonDecl>,
    /// What must be in place for the extension as a whole (a daemon lists its own on its declaration). The host asks again
    /// whenever the extension's `[ext.ID]` or the host's state changes, so the answer follows the settings in the request.
    #[map(default)]
    pub needs: Vec<crate::setup::Need>,
}

impl Contribution {
    /// A contribution of nothing.
    #[must_use]
    pub fn new() -> Self {
        let empty = value_of(&Json::Object(Map::new()));
        Self {
            env: Vec::new(),
            defaults: empty.clone(),
            enforced: empty.clone(),
            shared: empty,
            services: Vec::new(),
            daemons: Vec::new(),
            needs: Vec::new(),
        }
    }
}

impl Default for Contribution {
    fn default() -> Self {
        Self::new()
    }
}

/// What an extension gives the host besides providers.
///
/// `describe` answers the same on every call with nothing run. `contribute` is a data call: it may read through `reach` (an
/// extension computes a path rather than receive it), starts no process that outlives it and reaches no network.
#[coqui_acp_api::guatiao::kind(name = "extension_contribution", crate = ::coqui_acp_api::guatiao)]
pub trait ExtensionContribution: Send + Sync {
    /// Who this is.
    fn describe(&self) -> Result<ContributionInfo, ProviderError>;

    /// What it contributes now.
    fn contribute(
        &self,
        request: ContributeRequest,
        reach: &dyn HostReach,
    ) -> Result<Contribution, ProviderError>;
}

/// Where an environment is made: it decides which operations apply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Surface<'a> {
    /// A program the host starts on this computer.
    Program,
    /// An agent session (`harness` is its AOS harness id, when known).
    Agent {
        /// The AOS harness id.
        harness: Option<&'a str>,
    },
    /// A process a script starts through the host's reach, in `place`.
    Reach {
        /// The place's name (`here`, or an environment's).
        place: &'a str,
    },
    /// A program the host starts in the environment `place` for itself (an agent or a tool of an entry that runs there): the
    /// operations of scope `all` whose `places` name it.
    Environment {
        /// The environment's name.
        place: &'a str,
    },
}

/// A scope an operation names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scope {
    /// `all`
    All,
    /// `agents`
    Agents,
    /// `harness:ID`
    Harness(String),
    /// `reach`
    Reach,
}

impl Scope {
    /// The scope `text` names, or `None`.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "all" => Some(Self::All),
            "agents" => Some(Self::Agents),
            "reach" => Some(Self::Reach),
            other => other
                .strip_prefix("harness:")
                .filter(|id| !id.is_empty())
                .map(|id| Self::Harness(id.into())),
        }
    }

    fn covers(&self, surface: Surface<'_>) -> bool {
        match (self, surface) {
            (Self::All, _) => true,
            (Self::Agents, Surface::Agent { .. }) => true,
            (Self::Harness(id), Surface::Agent { harness }) => harness == Some(id.as_str()),
            (Self::Reach, Surface::Reach { .. }) => true,
            _ => false,
        }
    }
}

impl EnvOp {
    /// Whether this operation applies on `surface`: its scope covers it and its places include where it is.
    #[must_use]
    pub fn applies(&self, surface: Surface<'_>) -> bool {
        let scoped = if self.scope.is_empty() {
            true
        } else {
            self.scope
                .iter()
                .filter_map(|scope| Scope::parse(scope))
                .any(|scope| scope.covers(surface))
        };
        let place = match surface {
            Surface::Reach { place } | Surface::Environment { place } => place,
            _ => crate::reach::HERE,
        };
        let placed = if self.places.is_empty() {
            place == crate::reach::HERE
        } else {
            self.places.iter().any(|each| each == "*" || each == place)
        };
        scoped && placed
    }
}

/// One variable an extension's operations left set (`Some`) or removed (`None`), with the value after every earlier extension's
/// operations and its own.
#[derive(Clone, PartialEq, Eq)]
pub struct Applied {
    /// The extension whose operations ended in this value.
    pub extension: String,
    /// The variable.
    pub name: String,
    /// Its value, or `None` when removed.
    pub value: Option<String>,
}

/// The value may be what a secret held: `Debug` leaves it out.
impl core::fmt::Debug for Applied {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Applied")
            .field("extension", &self.extension)
            .field("name", &self.name)
            .field("value", &self.value.as_ref().map(|_| ".."))
            .finish()
    }
}

/// Applies the operations of `groups` (an extension's id and its operations, in the order the host loaded them) that apply on
/// `surface`, over `base` (the environment the process would otherwise have). `windows` says paths are written the Windows way:
/// entries of a list are separated by `;` and names compare without regard to case.
///
/// Each extension's result holds the variables its operations touched, with the value that stands after all the operations up to
/// and including its own: a later extension's `prepend` goes in front of an earlier one's, and a layer that holds an extension's
/// value holds the whole list.
#[must_use]
pub fn apply_env(
    groups: &[(String, Vec<EnvOp>)],
    surface: Surface<'_>,
    windows: bool,
    base: &dyn Fn(&str) -> Option<String>,
) -> Vec<Applied> {
    let key = |name: &str| {
        if windows {
            name.to_ascii_uppercase()
        } else {
            name.to_owned()
        }
    };
    let separator = if windows { ';' } else { ':' };
    // What stands now, by the key of the name: its spelling and its value.
    let mut state: BTreeMap<String, (String, Option<String>)> = BTreeMap::new();
    let mut out = Vec::new();
    for (extension, ops) in groups {
        let mut touched: Vec<String> = Vec::new();
        for op in ops.iter().filter(|op| op.applies(surface)) {
            let at = key(&op.name);
            let current = match state.get(&at) {
                Some((_, value)) => value.clone(),
                None => base(&op.name),
            };
            let value = op.value.clone().unwrap_or_default();
            let next = match op.action {
                EnvAction::Set => Some(value),
                EnvAction::SetDefault => match current {
                    Some(held) => Some(held),
                    None => Some(value),
                },
                EnvAction::Remove => None,
                EnvAction::Prepend | EnvAction::Append => {
                    let held = current.unwrap_or_default();
                    let mut list: Vec<&str> = held
                        .split(separator)
                        .filter(|entry| !entry.is_empty())
                        .collect();
                    let added: Vec<&str> = value
                        .split(separator)
                        .filter(|entry| !entry.is_empty() && !list.contains(entry))
                        .collect();
                    if op.action == EnvAction::Prepend {
                        list.splice(0..0, added);
                    } else {
                        list.extend(added);
                    }
                    Some(list.join(alloc::string::ToString::to_string(&separator).as_str()))
                }
            };
            state.insert(at.clone(), (op.name.clone(), next));
            if !touched.contains(&at) {
                touched.push(at);
            }
        }
        for at in touched {
            if let Some((name, value)) = state.get(&at) {
                out.push(Applied {
                    extension: extension.clone(),
                    name: name.clone(),
                    value: value.clone(),
                });
            }
        }
    }
    out
}

/// The tables and the keys of entries a contribution may not set, because they decide which libraries load and a contribution is
/// read from those libraries.
const PROTECTED_TABLES: [&[&str]; 5] = [
    &["host", "extensions"],
    &["host", "allow_extensions"],
    &["host", "overlay_python"],
    &["host", "providers"],
    &["host", "disabled"],
];
/// The tables whose entries name a library or a source.
const ENTRY_TABLES: [&[&str]; 4] = [
    &["host", "agents"],
    &["host", "tools"],
    &["host", "history", "stores"],
    &["notifications", "notifiers"],
];
/// The keys of an entry that name where its code comes from.
const ENTRY_KEYS: [&str; 4] = ["library", "source", "source_settings", "import_search"];

/// Takes provider selection, overlay extension allowances and sources, and provider entry code origins out of `document`.
/// Returns the dotted paths it took out.
pub fn strip_protected(document: &mut Json) -> Vec<String> {
    let mut dropped = Vec::new();
    for path in PROTECTED_TABLES {
        if remove_at(document, path) {
            dropped.push(path.join("."));
        }
    }
    for table in ENTRY_TABLES {
        let Some(entries) = at_mut(document, table).and_then(Json::as_object_mut) else {
            continue;
        };
        for (name, entry) in entries.iter_mut() {
            let Some(entry) = entry.as_object_mut() else {
                continue;
            };
            for key in ENTRY_KEYS {
                if entry.remove(key).is_some() {
                    dropped.push(alloc::format!("{}.{name}.{key}", table.join(".")));
                }
            }
        }
    }
    dropped
}

fn at_mut<'a>(document: &'a mut Json, path: &[&str]) -> Option<&'a mut Json> {
    path.iter()
        .try_fold(document, |here, key| here.as_object_mut()?.get_mut(*key))
}

fn remove_at(document: &mut Json, path: &[&str]) -> bool {
    let Some((last, parents)) = path.split_last() else {
        return false;
    };
    at_mut(document, parents)
        .and_then(Json::as_object_mut)
        .is_some_and(|table| table.remove(*last).is_some())
}

/// The paths of `document` an enforced layer fixes: every value that is not a table, and every empty table, as the keys from the
/// top.
#[must_use]
pub fn enforced_paths(document: &Json) -> Vec<Vec<String>> {
    fn walk(at: &mut Vec<String>, value: &Json, out: &mut Vec<Vec<String>>) {
        match value {
            Json::Object(table) if !table.is_empty() => {
                for (key, child) in table {
                    at.push(key.clone());
                    walk(at, child, out);
                    at.pop();
                }
            }
            _ if at.is_empty() => {}
            _ => out.push(at.clone()),
        }
    }
    let mut out = Vec::new();
    walk(&mut Vec::new(), document, &mut out);
    out
}

/// The enforced path that a change at `path` touches: the same path, one under it (the change would write inside what is fixed),
/// or one above it (the change would replace or remove what is fixed). `None` when the change leaves every enforced value alone.
#[must_use]
pub fn conflicts<'a>(path: &[String], enforced: &'a [Vec<String>]) -> Option<&'a [String]> {
    enforced
        .iter()
        .find(|fixed| fixed.starts_with(path) || path.starts_with(fixed))
        .map(Vec::as_slice)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn op(name: &str, action: EnvAction, value: Option<&str>) -> EnvOp {
        EnvOp::new(name, action, value.map(str::to_owned))
    }

    fn group(id: &str, ops: Vec<EnvOp>) -> (String, Vec<EnvOp>) {
        (id.to_owned(), ops)
    }

    fn base_of<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        |name| {
            pairs
                .iter()
                .find(|(each, _)| each.eq_ignore_ascii_case(name))
                .map(|(_, value)| (*value).to_owned())
        }
    }

    #[test]
    fn an_id_is_a_word_and_a_title_is_not_empty() {
        assert_eq!(ContributionInfo::new("proxy", "Proxy").problem(), None);
        for id in ["", "Proxy", "a-b", &"a".repeat(33)] {
            assert!(ContributionInfo::new(id, "T").problem().is_some(), "{id:?}");
        }
        assert!(ContributionInfo::new("a", " ").problem().is_some());
    }

    #[test]
    fn a_service_name_is_a_word_and_names_a_kind_and_a_provider() {
        assert_eq!(ServiceDecl::new("mail.dir", "x", "y").problem(), None);
        for name in ["", "Mail", "a b", &"a".repeat(65)] {
            assert!(
                ServiceDecl::new(name, "x", "y").problem().is_some(),
                "{name:?}"
            );
        }
        assert!(ServiceDecl::new("a", "", "y").problem().is_some());
    }

    #[test]
    fn an_operation_needs_a_value_unless_it_removes_and_names_scopes_that_exist() {
        assert_eq!(op("A", EnvAction::Set, Some("1")).problem(), None);
        assert_eq!(op("A", EnvAction::Remove, None).problem(), None);
        assert!(op("A", EnvAction::Set, None).problem().is_some());
        assert!(op("A", EnvAction::Remove, Some("1")).problem().is_some());
        assert!(op("A=B", EnvAction::Set, Some("1")).problem().is_some());
        let mut scoped = op("A", EnvAction::Set, Some("1"));
        scoped.scope = vec!["harness:claude-code".into(), "reach".into()];
        assert_eq!(scoped.problem(), None);
        scoped.scope = vec!["everyone".into()];
        assert!(scoped.problem().is_some());
    }

    #[test]
    fn a_scope_and_a_place_decide_where_an_operation_applies() {
        let mut one = op("A", EnvAction::Set, Some("1"));
        let agent = Surface::Agent {
            harness: Some("claude-code"),
        };
        assert!(one.applies(Surface::Program) && one.applies(agent));
        assert!(
            !one.applies(Surface::Reach { place: "box" }),
            "no place named is here only"
        );
        assert!(one.applies(Surface::Reach { place: "here" }));
        one.scope = vec!["agents".into()];
        assert!(!one.applies(Surface::Program) && one.applies(agent));
        one.scope = vec!["harness:codex".into()];
        assert!(!one.applies(agent));
        one.scope = vec!["harness:claude-code".into()];
        assert!(one.applies(agent));
        one.scope = vec!["reach".into()];
        one.places = vec!["*".into()];
        assert!(one.applies(Surface::Reach { place: "box" }) && !one.applies(Surface::Program));
    }

    #[test]
    fn prepend_and_append_make_a_list_with_each_separator_and_add_an_entry_once() {
        let groups = [group(
            "a",
            vec![
                op("PATH", EnvAction::Prepend, Some("/x")),
                op("PATH", EnvAction::Append, Some("/z:/y")),
                op("PATH", EnvAction::Prepend, Some("/y")),
            ],
        )];
        let posix = apply_env(
            &groups,
            Surface::Program,
            false,
            &base_of(&[("PATH", "/y:/bin")]),
        );
        assert_eq!(posix.len(), 1);
        assert_eq!(posix[0].value.as_deref(), Some("/x:/y:/bin:/z"));
        let windows = apply_env(
            &[group(
                "a",
                vec![op("Path", EnvAction::Prepend, Some("C:\\x;C:\\bin"))],
            )],
            Surface::Program,
            true,
            &base_of(&[("PATH", "C:\\bin;C:\\y")]),
        );
        assert_eq!(windows[0].value.as_deref(), Some("C:\\x;C:\\bin;C:\\y"));
    }

    #[test]
    fn a_default_yields_to_what_is_set_and_two_extensions_stack_in_order() {
        let groups = [
            group(
                "one",
                vec![
                    op("HOME_X", EnvAction::SetDefault, Some("one")),
                    op("LIST", EnvAction::Prepend, Some("/one")),
                ],
            ),
            group(
                "two",
                vec![
                    op("HOME_X", EnvAction::SetDefault, Some("two")),
                    op("LIST", EnvAction::Prepend, Some("/two")),
                    op("GONE", EnvAction::Remove, None),
                    op("SET", EnvAction::SetDefault, Some("late")),
                ],
            ),
        ];
        let out = apply_env(
            &groups,
            Surface::Program,
            false,
            &base_of(&[("GONE", "x"), ("SET", "mine")]),
        );
        let value = |who: &str, name: &str| {
            out.iter()
                .find(|each| each.extension == who && each.name == name)
                .map(|each| each.value.clone())
        };
        assert_eq!(value("one", "HOME_X"), Some(Some("one".into())));
        assert_eq!(
            value("two", "HOME_X"),
            Some(Some("one".into())),
            "the first default stands"
        );
        assert_eq!(value("one", "LIST"), Some(Some("/one".into())));
        assert_eq!(value("two", "LIST"), Some(Some("/two:/one".into())));
        assert_eq!(value("two", "GONE"), Some(None));
        assert_eq!(
            value("two", "SET"),
            Some(Some("mine".into())),
            "the process's own value stands"
        );
    }

    #[test]
    fn an_operation_gives_exactly_one_of_a_value_a_secret_and_a_template() {
        assert_eq!(
            EnvOp::from_secret("A", EnvAction::Set, "proxy_credential").problem(),
            None
        );
        assert_eq!(
            EnvOp::from_template("A", EnvAction::Set, "http://u:{secret:pw}@h:{port}").problem(),
            None
        );
        let mut both = EnvOp::from_secret("A", EnvAction::Set, "pw");
        both.value = Some("x".into());
        assert!(both.problem().is_some());
        let mut removing = EnvOp::from_secret("A", EnvAction::Remove, "pw");
        assert!(removing.problem().is_some());
        removing.secret = None;
        assert_eq!(removing.problem(), None);
        assert!(
            EnvOp::from_secret("A", EnvAction::Set, "Not An Id")
                .problem()
                .is_some()
        );
        assert!(
            EnvOp::from_template("A", EnvAction::Set, "{secret:Bad Id}")
                .problem()
                .is_some()
        );
    }

    #[test]
    fn a_value_is_never_in_debug() {
        let op = EnvOp::new("A", EnvAction::Set, Some("hunter2".into()));
        assert!(!format!("{op:?}").contains("hunter2"));
        let applied = Applied {
            extension: "x".into(),
            name: "A".into(),
            value: Some("hunter2".into()),
        };
        assert!(!format!("{applied:?}").contains("hunter2"));
    }

    #[test]
    fn a_template_fills_the_port_and_the_secrets_it_names_and_leaves_other_braces() {
        let mut lookup = |id: &str| (id == "pw").then(|| "s3cret".to_owned());
        assert_eq!(
            render(
                "http://u:{secret:pw}@127.0.0.1:{port}/{x}",
                Some(80),
                &mut lookup
            ),
            Ok("http://u:s3cret@127.0.0.1:80/{x}".to_owned())
        );
        assert_eq!(
            render("{secret:none}", Some(1), &mut lookup),
            Err("none".to_owned())
        );
        assert_eq!(render("{port}", None, &mut lookup), Ok("{port}".to_owned()));
        assert_eq!(render("a {b", None, &mut lookup), Ok("a {b".to_owned()));
        assert_eq!(
            secret_ids("{secret:a} and {port} and {secret:b}"),
            ["a", "b"]
        );
    }

    #[test]
    fn the_port_fills_every_text_of_a_document() {
        let mut document = json!({"a": "127.0.0.1:{port}", "b": ["{port}", 1], "c": {"d": "x"}});
        fill_port(&mut document, 8080);
        assert_eq!(
            document,
            json!({"a": "127.0.0.1:8080", "b": ["8080", 1], "c": {"d": "x"}})
        );
    }

    #[test]
    fn a_daemon_names_a_word_a_provider_and_needs_that_are_whole() {
        assert_eq!(DaemonDecl::new("proxy", "proxy").problem(), None);
        assert!(DaemonDecl::new("Proxy", "p").problem().is_some());
        assert!(DaemonDecl::new("proxy", "").problem().is_some());
        let twice = DaemonDecl::new("proxy", "p")
            .needing(crate::setup::Need::secret("a", "A", "x"))
            .needing(crate::setup::Need::secret("a", "A", "x"));
        assert!(twice.problem().is_some());
        let broken =
            DaemonDecl::new("proxy", "p").needing(crate::setup::Need::secret("", "A", "x"));
        assert!(broken.problem().is_some());
    }

    #[test]
    fn an_operation_out_of_scope_changes_nothing() {
        let mut only_agents = op("A", EnvAction::Set, Some("1"));
        only_agents.scope = vec!["agents".into()];
        let out = apply_env(
            &[group("a", vec![only_agents])],
            Surface::Program,
            false,
            &|_| None,
        );
        assert!(out.is_empty());
    }

    #[test]
    fn what_decides_which_libraries_load_is_taken_out_of_a_contribution() {
        let mut document = json!({
            "host": {
                "extensions": {"x": {"library": "x.dll"}},
                "allow_extensions": {"team": "sha256:abcd"},
                "overlay_python": {"source": "python.dll"},
                "providers": {"p": {}},
                "disabled": {"notifier": ["a"]},
                "agents": {"a": {"program": "p", "library": "l.dll", "source": "s", "model": "m"}},
                "store": {"protected": true},
            },
            "notifications": {"notifiers": {"n": {"source": "s", "title": "t"}}},
        });
        let dropped = strip_protected(&mut document);
        assert_eq!(
            document,
            json!({
                "host": {
                    "agents": {"a": {"program": "p", "model": "m"}},
                    "store": {"protected": true},
                },
                "notifications": {"notifiers": {"n": {"title": "t"}}},
            })
        );
        for path in [
            "host.extensions",
            "host.allow_extensions",
            "host.overlay_python",
            "host.providers",
            "host.disabled",
            "host.agents.a.library",
            "host.agents.a.source",
            "notifications.notifiers.n.source",
        ] {
            assert!(
                dropped.iter().any(|each| each == path),
                "{path}: {dropped:?}"
            );
        }
    }

    #[test]
    fn a_change_that_is_on_under_or_above_an_enforced_path_conflicts_and_a_sibling_does_not() {
        let fixed = enforced_paths(
            &json!({"host": {"store": {"protected": true}}, "a": {"b": [1]}, "empty": {}}),
        );
        let path = |text: &str| -> Vec<String> { text.split('.').map(str::to_owned).collect() };
        let hit = |text: &str| conflicts(&path(text), &fixed).map(|found| found.join("."));
        assert_eq!(
            hit("host.store.protected").as_deref(),
            Some("host.store.protected")
        );
        assert_eq!(
            hit("host.store").as_deref(),
            Some("host.store.protected"),
            "a parent"
        );
        assert_eq!(
            hit("host").as_deref(),
            Some("host.store.protected"),
            "a grandparent"
        );
        assert_eq!(
            hit("host.store.protected.x").as_deref(),
            Some("host.store.protected"),
            "a child"
        );
        assert_eq!(hit("a.b").as_deref(), Some("a.b"));
        assert_eq!(hit("empty").as_deref(), Some("empty"));
        assert_eq!(hit("host.store.other"), None);
        assert_eq!(hit("host.web"), None);
        assert_eq!(hit("desktop.start_hidden"), None);
    }
}
