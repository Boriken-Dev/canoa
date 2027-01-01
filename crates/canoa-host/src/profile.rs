//! Profiles: the environment, initial context, skills, MCP servers and defaults an agent is launched with, in layers.
//!
//! A profile document is TOML, the same in a file and under a table of canoa.cfg. Layers merge lowest first: a later layer
//! wins per key, named entries merge by name, and a layer can remove what a lower one set. The effective profile keeps the
//! layer of every value. The app reads the same schema; `tests/vectors/profile.json` holds both to it.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;
use std::path::{Path, PathBuf};

use coqui_acp_api::guatiao::{
    Alloc, FromValue, Map as Table, MapError, Schema, ToValue, Value as Document,
};
use coqui_acp_harness::{Access, Approvals, Sandbox};
use indexmap::IndexMap;
use serde_json::{Map, Value, json};

use crate::named::Named;

/// The longest skill, MCP server, header or overlay name.
pub const MAX_NAME: usize = 64;
/// The longest environment variable name.
pub const MAX_ENV_NAME: usize = 128;
/// The largest file a `from_file` reference reads, in bytes.
pub const MAX_SECRET_FILE: u64 = 1024 * 1024;

/// Where a layer comes from, lowest first. The order of a merge is the caller's; this is the order Canoa uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum LayerKind {
    /// What an extension contributes (`canoa::contribution`): its environment variables, below everything else, Canoa's own
    /// defaults included. The layer's name is the extension's id.
    Extension,
    /// Canoa's own defaults: standard access, and nothing else.
    BuiltIn,
    /// A named overlay, from a git source or a local directory.
    Overlay,
    /// The person's own, in canoa.cfg.
    User,
    /// A file in the working directory, used only once the person trusts that directory.
    Project,
    /// The agent's entry.
    Agent,
    /// The session being started.
    Session,
}

impl LayerKind {
    /// The kind as the view writes it: `extension`, `built-in`, `overlay`, `user`, `project`, `agent` or `session`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Extension => "extension",
            Self::BuiltIn => "built-in",
            Self::Overlay => "overlay",
            Self::User => "user",
            Self::Project => "project",
            Self::Agent => "agent",
            Self::Session => "session",
        }
    }

    /// Whether the layer comes from elsewhere, so its paths must stay inside its own directory.
    #[must_use]
    pub const fn is_confined(self) -> bool {
        matches!(self, Self::Overlay | Self::Project)
    }
}

/// One layer's name in the view: its kind, then `:` and its name for an overlay or an agent (`overlay:team`).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct LayerId {
    /// Its kind.
    pub kind: LayerKind,
    /// The overlay's or agent's name; empty for the other kinds.
    pub name: String,
}

impl LayerId {
    /// A layer of `kind` called `name`.
    #[must_use]
    pub fn new(kind: LayerKind, name: impl Into<String>) -> Self {
        Self {
            kind,
            name: name.into(),
        }
    }
}

impl fmt::Display for LayerId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.name.is_empty() {
            f.write_str(self.kind.as_str())
        } else {
            write!(f, "{}:{}", self.kind.as_str(), self.name)
        }
    }
}

/// A value an environment variable or a header takes. `from_env` and `from_file` are references, resolved only when a
/// session starts; a literal `value` is for what is not secret. The last four come only from an AOS overlay, as its
/// manifest or env file wrote them, and are worked out when a session starts, in the overlays' order of application.
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum EnvValue {
    /// Written in the profile.
    Value(String),
    /// The value of this process's environment variable of that name.
    FromEnv(String),
    /// The contents of a file, relative to its layer's directory, without one final line break.
    FromFile(String),
    /// AOS text, whose `${NAME}` placeholders are substituted when a session starts.
    Text(String),
    /// An AOS path, relative to the overlay's root, which becomes absolute.
    Path(String),
    /// An AOS secret reference, as `<provider>:<key>` or `secret:<name>`; an optional one is left unset when it cannot
    /// be resolved.
    Reference {
        /// What it reads.
        reference: String,
        /// Whether it may stay unset.
        optional: bool,
    },
    /// AOS path additions to a list variable: each directory, relative to the overlay's root, and whether it is
    /// appended rather than prepended.
    Paths(Vec<(String, bool)>),
    /// Text with `{secret:ID}` in it, each read from the host's store when a session starts: what an extension gives every
    /// session when it holds a credential. The report shows the text, which names secrets by id and holds none.
    Template(String),
}

impl fmt::Debug for EnvValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Value(_) => f.write_str("Value(..)"),
            Self::FromEnv(name) => write!(f, "FromEnv({name:?})"),
            Self::FromFile(path) => write!(f, "FromFile({path:?})"),
            Self::Text(_) => f.write_str("Text(..)"),
            Self::Path(path) => write!(f, "Path({path:?})"),
            Self::Reference { reference, .. } => write!(f, "Reference({reference:?})"),
            Self::Paths(paths) => write!(f, "Paths({paths:?})"),
            Self::Template(text) => write!(f, "Template({text:?})"),
        }
    }
}

/// The initial context: text, or a file relative to its layer's directory.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Context {
    /// The text itself.
    Text(String),
    /// A file holding it.
    File(String),
    /// A context file of an AOS overlay, relative to its root, whose `${NAME}` names are replaced when the context is
    /// assembled.
    Template(String),
    /// The body of an overlay's `OVERLAY.md` (its front matter is the manifest), whose `${NAME}` names are replaced when
    /// the context is assembled.
    TemplateBody(String),
}

/// A skill: a directory holding a `SKILL.md`, relative to its layer's directory.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Skill {
    /// The directory.
    pub path: String,
}

impl Skill {
    /// The skill in `path`.
    #[must_use]
    pub fn new(path: impl Into<String>) -> Self {
        Self { path: path.into() }
    }
}

/// An MCP server, in the forms ACP's `mcpServers` takes.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum McpServer {
    /// A program the agent starts, speaking MCP on its standard streams.
    Stdio {
        /// The program.
        command: String,
        /// Its arguments.
        args: Vec<String>,
        /// Its environment, beyond what the agent passes on.
        env: IndexMap<String, EnvValue>,
    },
    /// Streamable HTTP.
    Http {
        /// `http://` or `https://`.
        url: String,
        /// Headers sent with each request.
        headers: IndexMap<String, EnvValue>,
    },
    /// HTTP with server-sent events.
    Sse {
        /// `http://` or `https://`.
        url: String,
        /// Headers sent with each request.
        headers: IndexMap<String, EnvValue>,
    },
}

/// What a layer does to a named entry.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Change<T> {
    /// Sets it, replacing a lower layer's whole.
    Set(T),
    /// Removes a lower layer's.
    Remove,
}

/// A value a layer can take back with `unset`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Scalar {
    /// `model`.
    Model,
    /// `effort`.
    Effort,
    /// `mode`.
    Mode,
    /// `context`.
    Context,
}

impl Scalar {
    const ALL: [Self; 4] = [Self::Model, Self::Effort, Self::Mode, Self::Context];

    /// Its key.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Model => "model",
            Self::Effort => "effort",
            Self::Mode => "mode",
            Self::Context => "context",
        }
    }
}

/// What a layer suggests about delegation: where a task starts, which sources it may name and how many run at once. Only a
/// suggestion: the host applies each part where its own configuration and the connection allow it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Delegate {
    /// The source a task starts on when none is named.
    pub default: Option<String>,
    /// The sources a task may name; an empty list suggests none.
    pub sources: Option<Vec<String>>,
    /// The most tasks of a session running at once.
    pub max_running: Option<u32>,
}

impl Delegate {
    /// Whether it says nothing.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.default.is_none() && self.sources.is_none() && self.max_running.is_none()
    }
}

/// What a layer says of the access every harness is run with, part by part; a part it leaves out is a lower layer's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct AccessSetting {
    /// How much a command may reach: `none`, `workspace` or `read-only`.
    pub sandbox: Option<Sandbox>,
    /// Whether a command may use the network.
    pub network: Option<bool>,
    /// What is asked first: `ask`, `edits` or `never`.
    pub approvals: Option<Approvals>,
}

impl AccessSetting {
    /// Whether it says nothing.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.sandbox.is_none() && self.network.is_none() && self.approvals.is_none()
    }

    /// The standard access a built-in layer states: no sandbox, the network on, everything asked.
    #[must_use]
    pub const fn standard() -> Self {
        Self {
            sandbox: Some(Sandbox::Unrestricted),
            network: Some(true),
            approvals: Some(Approvals::Ask),
        }
    }
}

/// One profile document: what one layer sets and removes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Profile {
    /// The model the agent starts with.
    pub model: Option<String>,
    /// The effort, or thought level, it starts with.
    pub effort: Option<String>,
    /// The mode it starts in.
    pub mode: Option<String>,
    /// The initial context.
    pub context: Option<Context>,
    /// What it suggests about delegation, key by key.
    pub delegate: Delegate,
    /// The access the agent is run with. Only the person's own layers may set it: an overlay or a project may not set
    /// it, so neither sets any.
    pub access: AccessSetting,
    /// Values of lower layers this one takes back.
    pub unset: Vec<Scalar>,
    /// Environment variables, by name.
    pub env: IndexMap<String, Change<EnvValue>>,
    /// Skills, by name.
    pub skills: IndexMap<String, Change<Skill>>,
    /// MCP servers, by name.
    pub mcp: IndexMap<String, Change<McpServer>>,
    /// What an AOS overlay adds to the initial context, in order: its rules, routing lines, context files and the
    /// harness's own. Every layer's adds up, and `unset = ["context"]` takes them back with `context`.
    pub contexts: Vec<Context>,
}

/// One layer: a profile, where it comes from, and the directory its relative paths are read from.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Layer {
    /// Its name in the view.
    pub id: LayerId,
    /// The directory its relative paths are read from; `None` reads them from nowhere, and resolving one fails.
    pub dir: Option<PathBuf>,
    /// What it sets.
    pub profile: Profile,
    /// For an AOS overlay, what building its environment needs and what Canoa does not apply.
    pub aos: Option<Box<AosLayer>>,
}

impl Layer {
    /// A layer holding `profile`.
    #[must_use]
    pub fn new(id: LayerId, dir: Option<PathBuf>, profile: Profile) -> Self {
        Self {
            id,
            dir,
            profile,
            aos: None,
        }
    }
}

/// Why a profile document was refused, or a reference could not be resolved. Nothing here quotes a value: a profile may
/// hold one that should not be shown, and a reference resolves to a secret.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ProfileError {
    /// Not TOML, or a key given twice.
    Parse {
        /// 1-based line, when the parser gives one.
        line: usize,
        /// 1-based column.
        column: usize,
    },
    /// Not of a profile's shape: a key no profile has, or a value of the wrong type.
    Shape {
        /// The key of the wrong value, such as `mcp.files.args`, or the table holding a key no profile has; empty for the
        /// profile itself.
        key: String,
        /// What it needed, or the key a profile has that is nearest to the one it has not; never the text of either.
        what: String,
    },
    /// A setting the schema refuses.
    Invalid {
        /// The key, such as `env.GITHUB_TOKEN` or `mcp.files`; for a name the table holding it, since a refused name may
        /// hold anything.
        key: String,
        /// Which rule.
        rule: Rule,
    },
    /// A reference could not be resolved when a session started.
    Resolve {
        /// The variable or header.
        key: String,
        /// Why, never with the value.
        what: &'static str,
    },
}

/// The rule a setting broke.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Rule {
    /// A name outside its characters or length.
    Name,
    /// A path that is empty or holds NUL, or in an overlay or project layer one that is absolute or steps out of its
    /// directory.
    Path,
    /// Not exactly one of the forms a setting takes, or a value both set and unset.
    Form,
    /// A value that is empty or holds a control character, or an MCP URL that is not HTTP.
    Value,
    /// An environment variable the AOS specification reserves for the consumer (`AOS_*`, `*_OVERLAY_ROOT`,
    /// `*_OVERLAY_STATE`) in a layer from elsewhere, or the `access` setting, which only your own layers set.
    Reserved,
}

impl ProfileError {
    /// A stable code: `parse`, `name`, `path`, `form`, `value`, `reserved` or `resolve`.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Parse { .. } | Self::Shape { .. } => "parse",
            Self::Invalid { rule, .. } => match rule {
                Rule::Name => "name",
                Rule::Path => "path",
                Rule::Form => "form",
                Rule::Value => "value",
                Rule::Reserved => "reserved",
            },
            Self::Resolve { .. } => "resolve",
        }
    }
}

impl fmt::Display for ProfileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Parse { line, column } => {
                write!(f, "the profile is not TOML at line {line}, column {column}")
            }
            Self::Shape { key, what } if key.is_empty() => write!(f, "the profile: {what}"),
            Self::Shape { key, what } => write!(f, "profile {key}: {what}"),
            Self::Invalid { key, rule } => {
                let what = match rule {
                    Rule::Name => "a name has characters or a length the schema refuses",
                    Rule::Path => {
                        "a path is empty, or leaves the directory of a layer that comes from elsewhere"
                    }
                    Rule::Form => "takes exactly one of its forms",
                    Rule::Value => {
                        "a value is empty, holds a control character, or is not an HTTP URL"
                    }
                    Rule::Reserved => {
                        "a layer from elsewhere may not set a variable the AOS specification reserves for the host (AOS_*, *_OVERLAY_ROOT, *_OVERLAY_STATE), or the access"
                    }
                };
                write!(f, "profile {key}: {what}")
            }
            Self::Resolve { key, what } => write!(f, "profile {key}: {what}"),
        }
    }
}

impl core::error::Error for ProfileError {}

#[derive(ToValue, FromValue, Schema)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
struct RawProfile {
    model: Option<String>,
    effort: Option<String>,
    mode: Option<String>,
    context: Option<RawContext>,
    delegate: Option<RawDelegate>,
    access: Option<RawAccess>,
    #[map(default)]
    unset: Vec<String>,
    #[map(default)]
    env: Named<RawEnv>,
    #[map(default)]
    skills: Named<RawSkill>,
    #[map(default)]
    mcp: Named<RawMcp>,
}

#[derive(ToValue, FromValue, Schema)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
struct RawAccess {
    sandbox: Option<String>,
    network: Option<bool>,
    approvals: Option<String>,
}

#[derive(ToValue, FromValue, Schema)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
struct RawDelegate {
    default: Option<String>,
    sources: Option<Vec<String>>,
    max_running: Option<i64>,
}

#[derive(ToValue, FromValue, Schema)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
struct RawContext {
    text: Option<String>,
    file: Option<String>,
}

#[derive(ToValue, FromValue, Schema)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
struct RawEnv {
    value: Option<String>,
    from_env: Option<String>,
    from_file: Option<String>,
    remove: Option<bool>,
}

#[derive(ToValue, FromValue, Schema)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
struct RawSkill {
    path: Option<String>,
    remove: Option<bool>,
}

#[derive(ToValue, FromValue, Schema)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
struct RawMcp {
    #[map(rename = "type")]
    kind: Option<String>,
    command: Option<String>,
    args: Option<Vec<String>>,
    env: Option<Named<RawEnv>>,
    url: Option<String>,
    headers: Option<Named<RawEnv>>,
    remove: Option<bool>,
}

impl Profile {
    /// Parses a profile document for a layer of `kind`, whose kind decides whether its paths must stay in its directory.
    /// Touches no file and reads no variable.
    ///
    /// # Errors
    ///
    /// [`ProfileError::Parse`] for text that is not TOML; [`ProfileError::Shape`] for a key or a value that is not a profile's;
    /// [`ProfileError::Invalid`] for a setting the schema refuses.
    pub fn from_str(text: &str, kind: LayerKind) -> Result<Self, ProfileError> {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let document = guatiao_serde::text::toml::from_str(
            text,
            Alloc::rust(),
            guatiao_serde::Presentation::new(),
        )
        .map_err(|error| {
            let (line, column) = error
                .position()
                .map_or((1, 1), |place| (place.line, place.column));
            ProfileError::Parse { line, column }
        })?;
        let raw = RawProfile::from_value(&document).map_err(|error| shape(&error))?;
        Self::checked(raw, kind)
    }

    /// Reads a profile from a table already parsed, such as canoa.cfg's `[profile]`.
    ///
    /// # Errors
    ///
    /// As [`Profile::from_str`], bar [`ProfileError::Parse`].
    pub fn from_table(table: Table, kind: LayerKind) -> Result<Self, ProfileError> {
        let raw = RawProfile::from_value(&Document::from(table)).map_err(|error| shape(&error))?;
        Self::checked(raw, kind)
    }

    fn checked(raw: RawProfile, kind: LayerKind) -> Result<Self, ProfileError> {
        let confined = kind.is_confined();
        let mut profile = Self::default();
        for (key, value, slot) in [
            ("model", raw.model, &mut profile.model),
            ("effort", raw.effort, &mut profile.effort),
            ("mode", raw.mode, &mut profile.mode),
        ] {
            if let Some(value) = value {
                if !plain(&value) {
                    return Err(invalid(key, Rule::Value));
                }
                *slot = Some(value);
            }
        }
        if let Some(context) = raw.context {
            profile.context = Some(match (context.text, context.file) {
                (Some(text), None) => {
                    if text.is_empty() || text.contains('\0') {
                        return Err(invalid("context", Rule::Value));
                    }
                    Context::Text(text)
                }
                (None, Some(file)) => Context::File(checked_path("context", file, confined)?),
                _ => return Err(invalid("context", Rule::Form)),
            });
        }
        if let Some(delegate) = raw.delegate {
            profile.delegate = checked_delegate(delegate)?;
        }
        if let Some(access) = raw.access {
            // A layer from elsewhere could change it: only the person's own layers say how much a command may reach.
            if confined {
                return Err(invalid("access", Rule::Reserved));
            }
            profile.access = checked_access(access)?;
        }
        for name in raw.unset {
            let scalar = Scalar::ALL
                .into_iter()
                .find(|scalar| scalar.as_str() == name)
                .ok_or_else(|| invalid("unset", Rule::Form))?;
            let set = match scalar {
                Scalar::Model => profile.model.is_some(),
                Scalar::Effort => profile.effort.is_some(),
                Scalar::Mode => profile.mode.is_some(),
                Scalar::Context => profile.context.is_some(),
            };
            if set {
                return Err(invalid(scalar.as_str(), Rule::Form));
            }
            if !profile.unset.contains(&scalar) {
                profile.unset.push(scalar);
            }
        }
        for (name, raw) in raw.env {
            if !env_name(&name) {
                return Err(invalid("env", Rule::Name));
            }
            let key = format!("env.{name}");
            let change = if raw.remove.is_some() {
                removal(
                    &key,
                    raw.remove,
                    [
                        raw.value.is_some(),
                        raw.from_env.is_some(),
                        raw.from_file.is_some(),
                    ],
                )?
            } else {
                let value = env_value(&key, raw, confined)?;
                if confined && coqui_aos::is_reserved_variable(&name) {
                    return Err(invalid(&key, Rule::Reserved));
                }
                Change::Set(value)
            };
            profile.env.insert(name, change);
        }
        for (name, raw) in raw.skills {
            if !entry_name(&name) {
                return Err(invalid("skills", Rule::Name));
            }
            let key = format!("skills.{name}");
            let change = match (raw.remove, raw.path) {
                (Some(_), path) => removal(&key, raw.remove, [path.is_some()])?,
                (None, Some(path)) => Change::Set(Skill::new(checked_path(&key, path, confined)?)),
                (None, None) => return Err(invalid(&key, Rule::Form)),
            };
            profile.skills.insert(name, change);
        }
        for (name, raw) in raw.mcp {
            if !entry_name(&name) {
                return Err(invalid("mcp", Rule::Name));
            }
            let key = format!("mcp.{name}");
            let change = if raw.remove.is_some() {
                removal(
                    &key,
                    raw.remove,
                    [
                        raw.kind.is_some(),
                        raw.command.is_some(),
                        raw.args.is_some(),
                        raw.env.is_some(),
                        raw.url.is_some(),
                        raw.headers.is_some(),
                    ],
                )?
            } else {
                Change::Set(mcp_server(&key, raw, confined)?)
            };
            profile.mcp.insert(name, change);
        }
        Ok(profile)
    }
}

fn checked_access(raw: RawAccess) -> Result<AccessSetting, ProfileError> {
    let sandbox = raw
        .sandbox
        .map(|id| Sandbox::from_id(&id).ok_or_else(|| invalid("access.sandbox", Rule::Value)))
        .transpose()?;
    let approvals = raw
        .approvals
        .map(|id| Approvals::from_id(&id).ok_or_else(|| invalid("access.approvals", Rule::Value)))
        .transpose()?;
    Ok(AccessSetting {
        sandbox,
        network: raw.network,
        approvals,
    })
}

fn checked_delegate(raw: RawDelegate) -> Result<Delegate, ProfileError> {
    if let Some(default) = &raw.default
        && !plain(default)
    {
        return Err(invalid("delegate.default", Rule::Value));
    }
    if let Some(sources) = &raw.sources {
        for (at, name) in sources.iter().enumerate() {
            if !plain(name) || sources[..at].contains(name) {
                return Err(invalid("delegate.sources", Rule::Value));
            }
        }
    }
    let max_running = raw
        .max_running
        .map(|limit| {
            i32::try_from(limit)
                .ok()
                .and_then(|limit| u32::try_from(limit).ok())
                .ok_or_else(|| invalid("delegate.max_running", Rule::Value))
        })
        .transpose()?;
    Ok(Delegate {
        default: raw.default,
        sources: raw.sources,
        max_running,
    })
}

/// What a profile's reading refused. The path holds names the layer's author wrote, so one that is not plain is cut to the table
/// that holds it.
fn shape(error: &MapError) -> ProfileError {
    let (key, what) = crate::closest::refused(error, &|table, key| {
        crate::closest::unknown_with::<RawProfile>("a setting a profile does not have", table, key)
    });
    let plain = key.len() <= 4 * MAX_NAME && key.bytes().all(|byte| byte.is_ascii_graphic());
    let key = if plain {
        key
    } else {
        key.split('.').next().unwrap_or_default().to_owned()
    };
    ProfileError::Shape { key, what }
}

fn invalid(key: &str, rule: Rule) -> ProfileError {
    ProfileError::Invalid {
        key: key.to_owned(),
        rule,
    }
}

/// `remove = true` alone; `others` says which other settings the entry has.
fn removal<T, const N: usize>(
    key: &str,
    remove: Option<bool>,
    others: [bool; N],
) -> Result<Change<T>, ProfileError> {
    if remove == Some(true) && !others.contains(&true) {
        Ok(Change::Remove)
    } else {
        Err(invalid(key, Rule::Form))
    }
}

fn env_value(key: &str, raw: RawEnv, confined: bool) -> Result<EnvValue, ProfileError> {
    match (raw.value, raw.from_env, raw.from_file) {
        (Some(value), None, None) => {
            if value.contains('\0') {
                return Err(invalid(key, Rule::Value));
            }
            Ok(EnvValue::Value(value))
        }
        (None, Some(name), None) => {
            if !env_name(&name) {
                return Err(invalid(key, Rule::Name));
            }
            Ok(EnvValue::FromEnv(name))
        }
        (None, None, Some(path)) => Ok(EnvValue::FromFile(checked_path(key, path, confined)?)),
        _ => Err(invalid(key, Rule::Form)),
    }
}

/// A server's `env` (`variables`) or `headers`; a confined layer's variables may not be ones the specification reserves.
fn values(
    key: &str,
    table: Option<Named<RawEnv>>,
    variables: bool,
    confined: bool,
) -> Result<IndexMap<String, EnvValue>, ProfileError> {
    let names: fn(&str) -> bool = if variables { env_name } else { entry_name };
    let mut out = IndexMap::new();
    for (name, raw) in table.unwrap_or_default() {
        if !names(&name) {
            return Err(invalid(key, Rule::Name));
        }
        let entry = format!("{key}.{name}");
        if raw.remove.is_some() {
            return Err(invalid(&entry, Rule::Form));
        }
        let value = env_value(&entry, raw, confined)?;
        if variables && confined && coqui_aos::is_reserved_variable(&name) {
            return Err(invalid(&entry, Rule::Reserved));
        }
        out.insert(name, value);
    }
    Ok(out)
}

fn mcp_server(key: &str, raw: RawMcp, confined: bool) -> Result<McpServer, ProfileError> {
    let form = || invalid(key, Rule::Form);
    match raw.kind.as_deref() {
        Some("stdio") => {
            if raw.url.is_some() || raw.headers.is_some() {
                return Err(form());
            }
            let command = raw.command.ok_or_else(form)?;
            let args = raw.args.unwrap_or_default();
            if !plain(&command) || args.iter().any(|arg| arg.contains('\0')) {
                return Err(invalid(key, Rule::Value));
            }
            let env = values(&format!("{key}.env"), raw.env, true, confined)?;
            Ok(McpServer::Stdio { command, args, env })
        }
        Some(kind @ ("http" | "sse")) => {
            if raw.command.is_some() || raw.args.is_some() || raw.env.is_some() {
                return Err(form());
            }
            let url = raw.url.ok_or_else(form)?;
            if !(url.starts_with("https://") || url.starts_with("http://"))
                || url.chars().any(|c| c.is_control() || c.is_whitespace())
            {
                return Err(invalid(key, Rule::Value));
            }
            let headers = values(&format!("{key}.headers"), raw.headers, false, confined)?;
            Ok(if kind == "http" {
                McpServer::Http { url, headers }
            } else {
                McpServer::Sse { url, headers }
            })
        }
        _ => Err(form()),
    }
}

/// Not empty, with no control character.
fn plain(text: &str) -> bool {
    !text.is_empty() && !text.chars().any(char::is_control)
}

/// 1 to [`MAX_NAME`] letters, digits, `-` or `_`.
pub(crate) fn entry_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_NAME
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

/// A letter or `_`, then letters, digits or `_`, up to [`MAX_ENV_NAME`].
fn env_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == b'_')
        && name.len() <= MAX_ENV_NAME
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

fn checked_path(key: &str, path: String, confined: bool) -> Result<String, ProfileError> {
    if path_allowed(&path, confined) {
        Ok(path)
    } else {
        Err(invalid(key, Rule::Path))
    }
}

/// Judged on the text, the same on every platform. A confined path is relative and stays below its directory: no root,
/// drive, home or `..`, and no `:`, which on Windows names a drive or a file's stream.
pub(crate) fn path_allowed(path: &str, confined: bool) -> bool {
    if path.is_empty() || path.contains('\0') {
        return false;
    }
    if !confined {
        return true;
    }
    !path.starts_with(['/', '\\', '~'])
        && !path.contains(':')
        && !path.split(['/', '\\']).any(|segment| segment == "..")
}

/// A value and the layer it came from.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Sourced<T> {
    /// The value.
    pub value: T,
    /// The layer that set it.
    pub layer: LayerId,
    /// That layer's directory, which its relative paths are read from.
    pub dir: Option<PathBuf>,
}

/// An entry a layer removed.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Removed {
    /// `model`, `context`, `env.NAME`, `skills.NAME` or `mcp.NAME`.
    pub key: String,
    /// The layer that removed it.
    pub layer: LayerId,
    /// The layer that had set it.
    pub was: LayerId,
}

/// The delegation suggestions every layer adds up to, each with its layer: a later layer wins per key.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct EffectiveDelegate {
    /// The source a task starts on when none is named.
    pub default: Option<Sourced<String>>,
    /// The sources a task may name.
    pub sources: Option<Sourced<Vec<String>>>,
    /// The most tasks of a session running at once.
    pub max_running: Option<Sourced<u32>>,
}

/// The access every layer adds up to, each part with its layer; a part no layer set is [`Access::STANDARD`]'s.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct EffectiveAccess {
    /// How much a command may reach.
    pub sandbox: Option<Sourced<Sandbox>>,
    /// Whether a command may use the network.
    pub network: Option<Sourced<bool>>,
    /// What is asked first.
    pub approvals: Option<Sourced<Approvals>>,
}

impl EffectiveAccess {
    /// The access to run an agent with.
    #[must_use]
    pub fn resolved(&self) -> Access {
        let mut access = Access::STANDARD;
        if let Some(sandbox) = &self.sandbox {
            access.sandbox = sandbox.value;
        }
        if let Some(network) = &self.network {
            access.network = network.value;
        }
        if let Some(approvals) = &self.approvals {
            access.approvals = approvals.value;
        }
        access
    }
}

/// The profile every layer adds up to, each value with its layer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Effective {
    /// The model.
    pub model: Option<Sourced<String>>,
    /// The effort.
    pub effort: Option<Sourced<String>>,
    /// The mode.
    pub mode: Option<Sourced<String>>,
    /// The initial context.
    pub context: Option<Sourced<Context>>,
    /// What the layers suggest about delegation, each part with the layer that set it.
    pub delegate: EffectiveDelegate,
    /// The access, each part with the layer that set it.
    pub access: EffectiveAccess,
    /// Environment variables, in the order they were first set.
    pub env: IndexMap<String, Sourced<EnvValue>>,
    /// Skills, likewise.
    pub skills: IndexMap<String, Sourced<Skill>>,
    /// MCP servers, likewise.
    pub mcp: IndexMap<String, Sourced<McpServer>>,
    /// What layers removed, in the order they did.
    pub removed: Vec<Removed>,
    /// What AOS overlays add to the initial context, in their order, each with its layer.
    pub contexts: Vec<Sourced<Context>>,
    /// Each AOS overlay's report: what Canoa does not apply, what is not granted, and its non-default settings.
    pub overlays: Vec<OverlayReport>,
    /// The AOS overlays, lowest first, whose environment is built when a session starts.
    pub aos: Vec<AosLayer>,
}

/// Merges `layers`, lowest first. A later layer's value replaces a lower one's; a named entry is replaced whole and keeps
/// its place; an entry removed and set again later comes last.
#[must_use]
pub fn merge(layers: &[Layer]) -> Effective {
    let mut out = Effective::default();
    for layer in layers {
        let sourced = |value| Sourced {
            value,
            layer: layer.id.clone(),
            dir: layer.dir.clone(),
        };
        let profile = &layer.profile;
        for scalar in &profile.unset {
            let was = match scalar {
                Scalar::Model => out.model.take().map(|value| value.layer),
                Scalar::Effort => out.effort.take().map(|value| value.layer),
                Scalar::Mode => out.mode.take().map(|value| value.layer),
                Scalar::Context => out.context.take().map(|value| value.layer),
            };
            let mut taken: Vec<LayerId> = was.into_iter().collect();
            if *scalar == Scalar::Context {
                taken.extend(out.contexts.drain(..).map(|value| value.layer));
            }
            for was in taken {
                out.removed.push(Removed {
                    key: scalar.as_str().to_owned(),
                    layer: layer.id.clone(),
                    was,
                });
            }
        }
        out.contexts
            .extend(profile.contexts.iter().map(|context| Sourced {
                value: context.clone(),
                layer: layer.id.clone(),
                dir: layer.dir.clone(),
            }));
        if let Some(model) = &profile.model {
            out.model = Some(sourced(model.clone()));
        }
        if let Some(effort) = &profile.effort {
            out.effort = Some(sourced(effort.clone()));
        }
        if let Some(mode) = &profile.mode {
            out.mode = Some(sourced(mode.clone()));
        }
        if let Some(context) = &profile.context {
            out.context = Some(Sourced {
                value: context.clone(),
                layer: layer.id.clone(),
                dir: layer.dir.clone(),
            });
        }
        let from_here = |layer: &Layer| (layer.id.clone(), layer.dir.clone());
        if let Some(value) = profile.access.sandbox {
            out.access.sandbox = Some(Sourced {
                value,
                layer: layer.id.clone(),
                dir: layer.dir.clone(),
            });
        }
        if let Some(value) = profile.access.network {
            out.access.network = Some(Sourced {
                value,
                layer: layer.id.clone(),
                dir: layer.dir.clone(),
            });
        }
        if let Some(value) = profile.access.approvals {
            out.access.approvals = Some(Sourced {
                value,
                layer: layer.id.clone(),
                dir: layer.dir.clone(),
            });
        }
        if let Some(default) = &profile.delegate.default {
            let (layer, dir) = from_here(layer);
            out.delegate.default = Some(Sourced {
                value: default.clone(),
                layer,
                dir,
            });
        }
        if let Some(sources) = &profile.delegate.sources {
            let (layer, dir) = from_here(layer);
            out.delegate.sources = Some(Sourced {
                value: sources.clone(),
                layer,
                dir,
            });
        }
        if let Some(limit) = profile.delegate.max_running {
            let (layer, dir) = from_here(layer);
            out.delegate.max_running = Some(Sourced {
                value: limit,
                layer,
                dir,
            });
        }
        let mut log = Log {
            layer,
            removed: &mut out.removed,
        };
        merge_entries(&mut out.env, &profile.env, "env", &mut log);
        merge_entries(&mut out.skills, &profile.skills, "skills", &mut log);
        merge_entries(&mut out.mcp, &profile.mcp, "mcp", &mut log);
    }
    for layer in layers {
        if let Some(aos) = &layer.aos {
            out.overlays.push(overlay::report(&layer.id, aos));
            out.aos.push((**aos).clone());
        }
    }
    out
}

/// What one layer's merge records.
struct Log<'a> {
    layer: &'a Layer,
    removed: &'a mut Vec<Removed>,
}

fn merge_entries<T: Clone>(
    into: &mut IndexMap<String, Sourced<T>>,
    changes: &IndexMap<String, Change<T>>,
    table: &str,
    log: &mut Log<'_>,
) {
    let layer = log.layer;
    let removed = &mut *log.removed;
    for (name, change) in changes {
        match change {
            Change::Set(value) => {
                let value = Sourced {
                    value: value.clone(),
                    layer: layer.id.clone(),
                    dir: layer.dir.clone(),
                };
                if let Some(slot) = into.get_mut(name) {
                    *slot = value;
                } else {
                    into.insert(name.clone(), value);
                }
            }
            Change::Remove => {
                if let Some(was) = into.shift_remove(name) {
                    removed.push(Removed {
                        key: format!("{table}.{name}"),
                        layer: layer.id.clone(),
                        was: was.layer,
                    });
                }
            }
        }
    }
}

impl Effective {
    /// The view the app shows and `tests/vectors/profile.json` holds: every value with its layer, references as written
    /// and never resolved.
    #[must_use]
    pub fn view(&self) -> Value {
        let mut out = Map::new();
        for (key, value) in [
            ("model", &self.model),
            ("effort", &self.effort),
            ("mode", &self.mode),
        ] {
            if let Some(value) = value {
                out.insert(
                    key.to_owned(),
                    json!({"value": value.value, "layer": value.layer.to_string()}),
                );
            }
        }
        if let Some(context) = &self.context {
            out.insert(
                "context".to_owned(),
                json!({"value": context_json(&context.value), "layer": context.layer.to_string()}),
            );
        }
        let delegate = &self.delegate;
        let mut hint = Map::new();
        if let Some(default) = &delegate.default {
            hint.insert(
                "default".to_owned(),
                json!({"value": default.value, "layer": default.layer.to_string()}),
            );
        }
        if let Some(sources) = &delegate.sources {
            hint.insert(
                "sources".to_owned(),
                json!({"value": sources.value, "layer": sources.layer.to_string()}),
            );
        }
        if let Some(limit) = &delegate.max_running {
            hint.insert(
                "max_running".to_owned(),
                json!({"value": limit.value, "layer": limit.layer.to_string()}),
            );
        }
        if !hint.is_empty() {
            out.insert("delegate".to_owned(), Value::Object(hint));
        }
        let mut access = Map::new();
        if let Some(sandbox) = &self.access.sandbox {
            access.insert(
                "sandbox".to_owned(),
                json!({"value": sandbox.value.id(), "layer": sandbox.layer.to_string()}),
            );
        }
        if let Some(network) = &self.access.network {
            access.insert(
                "network".to_owned(),
                json!({"value": network.value, "layer": network.layer.to_string()}),
            );
        }
        if let Some(approvals) = &self.access.approvals {
            access.insert(
                "approvals".to_owned(),
                json!({"value": approvals.value.id(), "layer": approvals.layer.to_string()}),
            );
        }
        if !access.is_empty() {
            out.insert("access".to_owned(), Value::Object(access));
        }
        out.insert("env".to_owned(), entries(&self.env, env_json));
        out.insert(
            "skills".to_owned(),
            entries(&self.skills, |skill| json!({"path": skill.path})),
        );
        out.insert("mcp".to_owned(), entries(&self.mcp, mcp_json));
        out.insert(
            "removed".to_owned(),
            Value::Array(
                self.removed
                    .iter()
                    .map(|removed| {
                        json!({"key": removed.key, "layer": removed.layer.to_string(), "was": removed.was.to_string()})
                    })
                    .collect(),
            ),
        );
        if !self.contexts.is_empty() {
            out.insert(
                "contexts".to_owned(),
                Value::Array(
                    self.contexts
                        .iter()
                        .map(|context| json!({"value": context_json(&context.value), "layer": context.layer.to_string()}))
                        .collect(),
                ),
            );
        }
        if !self.overlays.is_empty() {
            out.insert(
                "overlays".to_owned(),
                Value::Array(self.overlays.iter().map(OverlayReport::view).collect()),
            );
        }
        Value::Object(out)
    }

    /// The environment variables, each reference resolved: what a session starts with. `lookup` reads this process's
    /// environment, or what stands for it. Call it only when a session starts, and keep the result out of every log.
    ///
    /// # Errors
    ///
    /// [`ProfileError::Resolve`] for a variable that is not set, or a file that cannot be read as UTF-8 or whose layer
    /// has no directory for a relative path.
    pub fn environment(
        &self,
        lookup: impl Fn(&str) -> Option<String>,
    ) -> Result<Vec<(String, Secret)>, ProfileError> {
        self.environment_with(
            &lookup,
            &BTreeMap::new(),
            &overlay::ScriptRuns::default(),
            &[],
        )
        .map(|resolved| resolved.env)
    }

    /// As [`Effective::environment`], with the runs of the overlays' `pre-env` hooks (by identity) and the output of their env
    /// scripts applied where the specification puts them, and what those hooks reported. `exported` names the variables the
    /// hooks and scripts set, besides those an overlay declares.
    pub(crate) fn environment_with(
        &self,
        lookup: &dyn Fn(&str) -> Option<String>,
        pre_env: &BTreeMap<String, coqui_aos::HookRun>,
        scripts: &overlay::ScriptRuns,
        exported: &[String],
    ) -> Result<Resolved, ProfileError> {
        let built = overlay::build(&self.aos, lookup, pre_env, scripts)?;
        let mut out = Vec::new();
        let mut left_set = BTreeSet::new();
        for (name, value) in &self.env {
            let from_overlay = value.layer.kind == LayerKind::Overlay
                && self.aos.iter().any(|aos| aos.identity == value.layer.name);
            if from_overlay {
                // An optional reference that could not be resolved leaves its variable unset.
                // One an overlay left because it was already set keeps this process's value.
                if let Some(found) = built.owned(name) {
                    out.push((name.clone(), Secret(found.to_owned())));
                } else if let Some(found) = built.left_as(name) {
                    left_set.insert(name.clone());
                    out.push((name.clone(), Secret(found.to_owned())));
                }
                continue;
            }
            let key = format!("env.{name}");
            let secret = resolve(
                &key,
                &value.value,
                value.dir.as_deref(),
                value.layer.kind.is_confined(),
                lookup,
            )?;
            out.push((name.clone(), secret));
        }
        // Variables a `pre-env` hook or an env script set, besides those an overlay declares.
        for name in exported {
            if out.iter().any(|(each, _)| each == name) {
                continue;
            }
            if let Some(found) = built.owned(name) {
                out.push((name.clone(), Secret(found.to_owned())));
            }
        }
        Ok(Resolved {
            env: out,
            hook_reports: built.hook_reports,
            left_set,
        })
    }
}

/// An environment resolved, and what the `pre-env` hooks that shaped it reported.
#[derive(Debug)]
pub(crate) struct Resolved {
    pub(crate) env: Vec<(String, Secret)>,
    pub(crate) hook_reports: Vec<coqui_aos::HookReport>,
    /// Variables an overlay left because they were already set.
    pub(crate) left_set: BTreeSet<String>,
}

fn context_json(context: &Context) -> Value {
    match context {
        Context::Text(text) | Context::TemplateBody(text) => json!({"text": text}),
        Context::File(file) | Context::Template(file) => json!({"file": file}),
    }
}

fn entries<T>(map: &IndexMap<String, Sourced<T>>, value: impl Fn(&T) -> Value) -> Value {
    Value::Array(
        map.iter()
            .map(|(name, entry)| json!({"name": name, "value": value(&entry.value), "layer": entry.layer.to_string()}))
            .collect(),
    )
}

fn env_json(value: &EnvValue) -> Value {
    match value {
        EnvValue::Value(text) => json!({"value": text}),
        EnvValue::FromEnv(name) => json!({"from_env": name}),
        EnvValue::FromFile(path) => json!({"from_file": path}),
        EnvValue::Text(text) => json!({"text": text}),
        EnvValue::Path(path) => json!({"path": path}),
        EnvValue::Reference {
            reference,
            optional,
        } => json!({"reference": reference, "optional": optional}),
        EnvValue::Template(text) => json!({"template": text}),
        EnvValue::Paths(paths) => json!({
            "paths": paths
                .iter()
                .map(|(path, append)| json!({"path": path, "position": if *append { "append" } else { "prepend" }}))
                .collect::<Vec<_>>()
        }),
    }
}

fn env_map(map: &IndexMap<String, EnvValue>) -> Value {
    Value::Object(
        map.iter()
            .map(|(name, value)| (name.clone(), env_json(value)))
            .collect(),
    )
}

pub(crate) fn mcp_json(server: &McpServer) -> Value {
    match server {
        McpServer::Stdio { command, args, env } => {
            json!({"type": "stdio", "command": command, "args": args, "env": env_map(env)})
        }
        McpServer::Http { url, headers } => {
            json!({"type": "http", "url": url, "headers": env_map(headers)})
        }
        McpServer::Sse { url, headers } => {
            json!({"type": "sse", "url": url, "headers": env_map(headers)})
        }
    }
}

/// A resolved value. `Debug` and `Display` never show it.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    /// The value, for the process being started and nothing else.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(..)")
    }
}

impl fmt::Display for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("(hidden)")
    }
}

/// Resolves one value: a literal as written, a variable through `lookup`, a file from `dir` without one final line break.
/// A `confined` layer's file must stay inside `dir` once its links are followed.
///
/// # Errors
///
/// [`ProfileError::Resolve`], naming `key` and never the value.
pub fn resolve(
    key: &str,
    value: &EnvValue,
    dir: Option<&Path>,
    confined: bool,
    lookup: impl Fn(&str) -> Option<String>,
) -> Result<Secret, ProfileError> {
    let fail = |what| ProfileError::Resolve {
        key: key.to_owned(),
        what,
    };
    match value {
        EnvValue::Value(text) => Ok(Secret(text.clone())),
        EnvValue::Template(text) => canoa::contribution::render(text, None, &mut |id| {
            crate::stored_secrets::get(id).map(|held| held.to_string())
        })
        .map(Secret)
        .map_err(|_| fail("a secret it names is not in the host's store")),
        EnvValue::FromEnv(name) => lookup(name)
            .map(Secret)
            .ok_or_else(|| fail("the variable it names is not set")),
        EnvValue::FromFile(path) => {
            let path = Path::new(path);
            let path = if path.is_absolute() && !confined {
                path.to_owned()
            } else {
                dir.ok_or_else(|| fail("a relative file in a layer with no directory"))?
                    .join(path)
            };
            let unreadable = || {
                fail(
                    "the file it names cannot be read as UTF-8 text of at most MAX_SECRET_FILE bytes",
                )
            };
            let path = path.canonicalize().map_err(|_| unreadable())?;
            if confined
                && !dir
                    .and_then(|dir| dir.canonicalize().ok())
                    .is_some_and(|dir| path.starts_with(dir))
            {
                return Err(fail(
                    "the file it names is outside its layer's directory once links are followed",
                ));
            }
            if !std::fs::metadata(&path).is_ok_and(|meta| meta.is_file()) {
                return Err(unreadable());
            }
            let mut bytes = Vec::new();
            std::fs::File::open(&path)
                .and_then(|file| {
                    std::io::Read::read_to_end(
                        &mut std::io::Read::take(file, MAX_SECRET_FILE + 1),
                        &mut bytes,
                    )
                })
                .map_err(|_| unreadable())?;
            if bytes.len() as u64 > MAX_SECRET_FILE {
                return Err(unreadable());
            }
            let text = String::from_utf8(bytes).map_err(|_| unreadable())?;
            let text = text.strip_suffix('\n').map_or(text.as_str(), |rest| {
                rest.strip_suffix('\r').unwrap_or(rest)
            });
            Ok(Secret(text.to_owned()))
        }
        EnvValue::Text(_) | EnvValue::Path(_) | EnvValue::Reference { .. } | EnvValue::Paths(_) => {
            Err(fail("only an AOS overlay's environment gives this value"))
        }
    }
}

/// Where a named overlay comes from: `<repository>@<ref>#<path>`, as dotagents writes it, or a local directory.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum OverlaySource {
    /// A git repository at a ref, and the overlay's directory inside it (empty for its root).
    Git {
        /// A URL (`https`, `http`, `ssh`, `git`, `file`), an scp-like `user@host:path`, or a local path.
        repo: String,
        /// A branch, a tag or a commit.
        reference: String,
        /// The directory, `/`-separated, relative.
        path: String,
    },
    /// A directory on this computer, read in place.
    Dir(PathBuf),
}

impl OverlaySource {
    /// Parses an AOS source string, `[git+]<repository>@<ref>[#<path>]`, as [`coqui_aos::Source::parse`] does, and holds
    /// it to what Canoa fetches: a Git repository at a named ref. The path is what follows the first `#`, without
    /// leading or trailing `/`.
    ///
    /// # Errors
    ///
    /// [`ProfileError::Invalid`] with key `overlays` for what the specification refuses, a source that is not Git or
    /// names no ref; a repository that holds a space or control character, names a scheme other than those above in
    /// lowercase, another host's share (`file://host/`, `\\host\`, `//host/`), or a plaintext `http` or `git` transport
    /// at anything but a [`full_commit_id`]; and a ref git would refuse.
    pub fn parse_git(source: &str) -> Result<Self, ProfileError> {
        let refused = || invalid("overlays", Rule::Value);
        let parsed = coqui_aos::Source::parse(source).map_err(|_| refused())?;
        let (coqui_aos::SourceKind::Git, Some(reference)) = (parsed.kind, parsed.reference) else {
            return Err(refused());
        };
        let repo = parsed.location;
        if repo.chars().any(|c| c.is_control() || c.is_whitespace()) {
            return Err(refused());
        }
        if let Some((scheme, rest)) = repo.split_once("://")
            && (!["https", "http", "ssh", "git", "file"].contains(&scheme)
                || (scheme == "file" && !rest.starts_with('/'))
                || (["http", "git"].contains(&scheme) && !full_commit_id(&reference)))
        {
            return Err(refused());
        }
        if repo.starts_with("\\\\") || repo.starts_with("//") || !git_ref(&reference) {
            return Err(refused());
        }
        Ok(Self::Git {
            repo,
            reference,
            path: parsed.path.unwrap_or_default(),
        })
    }
}

/// A whole commit id, SHA-1 or SHA-256, in lower-case hex: what a plaintext transport needs, since only the id checks
/// what arrives.
#[must_use]
pub fn full_commit_id(reference: &str) -> bool {
    matches!(reference.len(), 40 | 64)
        && reference
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// The ref names `git check-ref-format` takes, without its options, plus a commit id; never one that opens with `-`.
pub(crate) fn git_ref(reference: &str) -> bool {
    !reference.is_empty()
        && !reference.starts_with(['-', '/', '.'])
        && !reference.ends_with(['/', '.'])
        && !reference.ends_with(".lock")
        && !reference.contains("..")
        && !reference.contains("//")
        && !reference.contains("@{")
        && !reference.chars().any(|c| {
            c.is_control()
                || c.is_whitespace()
                || matches!(c, ':' | '~' | '^' | '?' | '*' | '[' | '\\')
        })
}

mod bundled;
pub(crate) mod commands;
pub(crate) mod hosted;
pub(crate) mod items;
mod launch;
pub(crate) mod needs;
#[cfg(test)]
mod npm_registry;
mod overlay;
pub(crate) mod prepare;
mod session;

pub(crate) use hosted::{APPROVALS_AT_START, forward_hook};
pub use hosted::{
    APPROVE_META, APPROVE_METHOD, LINK_META, OVERLAYS_META, PRESET_META, PROFILE_META,
};
pub use items::ItemSet;
pub use launch::launch;
pub(crate) use launch::plain_launch_line;
#[cfg(unix)]
pub(crate) use launch::{found_on_own_path, sets_path};
pub(crate) use needs::{Finder, Line as NeedLine, of_installed};
pub(crate) use overlay::active_facts;
pub use overlay::{AosLayer, OverlayInput, OverlayRefusal, OverlayReport, overlay_layer};
pub(crate) use session::{Session, Who, account_words, starting};

#[cfg(test)]
mod tests;
