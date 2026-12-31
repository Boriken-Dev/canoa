//! The `connection_layer` kind: something a library puts between a client and the agent of a connection the host serves.
//!
//! What a host does for a connection beyond forwarding it (the secrets an agent may ask the person for, a recording, a filter) is
//! not Canoa's to list: each is a provider of this kind. The host asks every provider, once for each connection, whether it stands on
//! that connection ([`ConnectionLayer::open`]); from then on it hands the provider that connection's messages, and only that
//! connection's, by the id it minted for it:
//!
//! - [`ConnectionLayer::client_raw`]: what the client sent, as it came off the wire, before the scope removes the `_meta` of
//!   `initialize`. A message it says it *took* is an answer to a request of its own and goes no further.
//! - [`ConnectionLayer::client_said`]: what the client may say to the agent, after the scope. It answers the message to forward, so a
//!   layer adds an MCP server to a `session/new` by returning the request with its entry in `mcpServers`.
//! - [`ConnectionLayer::agent_said`]: what the agent says, before it reaches the client. A layer reads it; it can neither change it
//!   nor drop it.
//! - [`ConnectionLayer::outbox`]: messages of the layer's own for the client, sent as they are. A request among them carries an id
//!   that starts with [`LayerInfo::request_prefix`], or the host drops it; an answer to one is never forwarded to the agent.
//!
//! Layers are ordered by [`LayerInfo::order`] (lower is nearer the client) and then by id: a client's message passes them in that
//! order, an agent's in the reverse.
//!
//! What only a library in the host's own process may reach (the keys that bind a connection to its person, the vault, a form put to
//! the person, a process started) is behind [`LayerHost`], which a call's [`Context`] names, so one process can run several hosts.
//! The models are plain data, the same in every language; [`LayerHost`] is for a provider in the host's own process.

pub mod knowledge;

use crate::reach::HostReach;
use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::time::Duration;

use coqui_acp::secret::{IdentityId, Prover, Verifier};
use coqui_acp_api::guatiao::library::ProviderError;
use coqui_acp_api::guatiao::{FromValue, Schema, ToValue};
use zeroize::Zeroizing;

/// The name of the `connection_layer` kind.
pub const KIND: &str = "connection_layer";

/// What a layer is and where it stands, from [`ConnectionLayer::describe`].
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct LayerInfo {
    /// The id it is found by: 1 to 32 lower-case letters, digits and `_`. It is the namespace of its control methods (`ID/list`).
    pub id: String,
    /// Its name for people.
    pub title: String,
    /// Where it stands among the layers of a host: lower is nearer the client.
    #[map(default)]
    pub order: i32,
    /// What the ids of its requests to the client start with, so an answer is told from any other message. At least four
    /// characters, and not an id another layer uses.
    pub request_prefix: String,
    /// The control grant a key needs to call its methods (`secrets`); none asks for `services.setup`.
    pub grant: Option<String>,
    /// Its control methods (without the namespace) that put a form to the person: the host gives such a call a [`Person`].
    #[map(default)]
    pub asking: Vec<String>,
}

impl LayerInfo {
    /// A layer with an id and a title, that stands nearest the client and asks for nothing.
    #[must_use]
    pub fn new(
        id: impl Into<String>,
        title: impl Into<String>,
        request_prefix: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            order: 0,
            request_prefix: request_prefix.into(),
            grant: None,
            asking: Vec::new(),
        }
    }

    /// Why this layer cannot be offered, or `None` when it can.
    #[must_use]
    pub fn problem(&self) -> Option<String> {
        if !is_id(&self.id) {
            return Some(alloc::format!(
                "the layer id {:?} is not 1 to 32 lower-case letters, digits and _",
                self.id
            ));
        }
        if self.title.trim().is_empty() {
            return Some(alloc::format!("the layer {:?} has no title", self.id));
        }
        if self.request_prefix.len() < 4 {
            return Some(alloc::format!(
                "the layer {:?} names a request prefix shorter than 4 characters",
                self.id
            ));
        }
        None
    }
}

fn is_id(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 32
        && text
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}

/// Which host a call is for: the name [`register`] gave its [`LayerHost`].
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct Context {
    /// The host's handle, which [`host`] turns into its [`LayerHost`].
    pub host: String,
}

impl Context {
    /// The context of the host registered as `host`.
    #[must_use]
    pub fn new(host: impl Into<String>) -> Self {
        Self { host: host.into() }
    }
}

/// A connection, as a layer is told of it when it opens.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct Connection {
    /// The id the host minted for this connection: random, and what every later call names it by.
    pub id: String,
    /// The peer's id: the key that connected, or the host's own for the application in this process.
    pub peer: String,
    /// The connection is the application in the host's own process.
    pub in_process: bool,
    /// The connection is a task's: no person is at its other end.
    pub task: bool,
}

impl Connection {
    /// A connection of `peer` called `id`.
    #[must_use]
    pub fn new(
        id: impl Into<String>,
        peer: impl Into<String>,
        in_process: bool,
        task: bool,
    ) -> Self {
        Self {
            id: id.into(),
            peer: peer.into(),
            in_process,
            task,
        }
    }
}

/// One message and the connection it belongs to.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct Frame {
    /// The connection's id.
    pub connection: String,
    /// The message: one JSON-RPC message as text.
    pub message: String,
}

impl Frame {
    /// `message` of the connection `connection`.
    #[must_use]
    pub fn new(connection: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            connection: connection.into(),
            message: message.into(),
        }
    }
}

/// A control method of the layer's namespace.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct ControlCall {
    /// The method without the namespace (`list` for `ID/list`).
    pub method: String,
    /// Its parameters, as JSON text.
    pub params: String,
    /// What [`LayerHost::person`] turns into the person a form is put to; only a method [`LayerInfo::asking`] names has one.
    pub person: Option<String>,
}

impl ControlCall {
    /// A call of `method` with `params` (JSON text) and no person.
    #[must_use]
    pub fn new(method: impl Into<String>, params: impl Into<String>) -> Self {
        Self {
            method: method.into(),
            params: params.into(),
            person: None,
        }
    }

    /// The parameters read as the struct `P` the method takes; blank parameters are an object with no members.
    ///
    /// # Errors
    ///
    /// A [`Refusal::BadParams`] reply that names the member that does not fit, to answer the call with.
    pub fn params<P: FromValue>(&self) -> Result<P, ControlReply> {
        crate::typed::from_object(&self.params).map_err(|why| {
            ControlReply::refused(
                Refusal::BadParams,
                alloc::format!("the parameters of {}: {why}", self.method),
            )
        })
    }
}

/// Why a control method did not answer.
#[derive(ToValue, FromValue, Schema, Debug, Clone, Copy, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao, rename_all = "snake_case")]
pub enum Refusal {
    /// The method is not the layer's.
    NoMethod,
    /// The parameters are not what the method takes.
    BadParams,
    /// What the method names is not there.
    NotFound,
    /// The method understood and would not.
    Refused,
}

/// A control method's answer: a result as JSON text, or why there is none.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct ControlReply {
    /// The result, as JSON text.
    pub result: Option<String>,
    /// Why there is none.
    pub refusal: Option<Refusal>,
    /// What to tell the person when there is none.
    pub message: Option<String>,
}

impl ControlReply {
    /// An answer, `result` being JSON text.
    #[must_use]
    pub fn ok(result: impl Into<String>) -> Self {
        Self {
            result: Some(result.into()),
            refusal: None,
            message: None,
        }
    }

    /// An answer, `result` written as JSON; a result that cannot be written is a [`Refusal::Refused`] that says so.
    #[must_use]
    pub fn ok_with<R: ToValue>(result: &R) -> Self {
        match crate::typed::to_json(result) {
            Ok(text) => Self::ok(text),
            Err(why) => Self::refused(
                Refusal::Refused,
                alloc::format!("the answer cannot be written: {why}"),
            ),
        }
    }

    /// A refusal for `why`, said as `message`.
    #[must_use]
    pub fn refused(why: Refusal, message: impl Into<String>) -> Self {
        Self {
            result: None,
            refusal: Some(why),
            message: Some(message.into()),
        }
    }
}

/// A layer a library puts on the connections of a host.
///
/// `describe` answers the same on every call with nothing run. The other methods are asked of the host's own process; those that
/// take a connection are given only that connection's messages. A failing call leaves the message as it was and the host asks that
/// layer nothing more of that connection.
#[coqui_acp_api::guatiao::kind(name = "connection_layer", crate = ::coqui_acp_api::guatiao)]
pub trait ConnectionLayer: Send + Sync {
    /// What this layer is and where it stands.
    fn describe(&self) -> Result<LayerInfo, ProviderError>;

    /// Whether the layer stands on `connection`. A layer that does not is asked nothing more of it.
    fn open(
        &self,
        context: Context,
        connection: Connection,
        reach: &dyn HostReach,
    ) -> Result<bool, ProviderError>;

    /// A message the client sent, off the wire. Whether it was the answer to a request of the layer's, which then goes no further.
    fn client_raw(
        &self,
        context: Context,
        frame: Frame,
        reach: &dyn HostReach,
    ) -> Result<bool, ProviderError>;

    /// A message the client may say to the agent, after the scope: the message to forward (the one it was handed, or that with
    /// the layer's additions).
    fn client_said(
        &self,
        context: Context,
        frame: Frame,
        reach: &dyn HostReach,
    ) -> Result<String, ProviderError>;

    /// A message the agent said, before it reaches the client.
    fn agent_said(
        &self,
        context: Context,
        frame: Frame,
        reach: &dyn HostReach,
    ) -> Result<(), ProviderError>;

    /// The messages the layer has for the client of `connection` now, oldest first.
    fn outbox(
        &self,
        context: Context,
        connection: String,
        reach: &dyn HostReach,
    ) -> Result<Vec<String>, ProviderError>;

    /// The connection ended: the layer lets go of what it held for it.
    fn close(
        &self,
        context: Context,
        connection: String,
        reach: &dyn HostReach,
    ) -> Result<(), ProviderError>;

    /// Answers one control method of the layer's namespace.
    fn control(
        &self,
        context: Context,
        call: ControlCall,
        reach: &dyn HostReach,
    ) -> Result<ControlReply, ProviderError>;
}

/// The modes an agent's session lists, read from a `session/new` or `session/set_config_option` answer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Modes {
    /// The mode now.
    pub current: Option<String>,
    /// The modes it lists.
    pub available: Vec<String>,
    /// The configuration option that carries the mode, when the agent lists one (category `mode`).
    pub option: Option<String>,
    /// Whether the agent has ACP's `modes`, set with `session/set_mode`, rather than only the option.
    pub set_mode: bool,
}

/// What `result` says of the session's modes, from `modes` and from a configuration option of category `mode`.
pub fn modes_of(result: &serde_json::Value) -> Modes {
    let mut modes = Modes::default();
    if let Some(listed) = result
        .pointer("/modes/availableModes")
        .and_then(serde_json::Value::as_array)
    {
        modes.available = listed
            .iter()
            .filter_map(|mode| mode.get("id").and_then(serde_json::Value::as_str))
            .map(str::to_owned)
            .collect();
        modes.current = result
            .pointer("/modes/currentModeId")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned);
        modes.set_mode = true;
    }
    let option = result
        .get("configOptions")
        .and_then(serde_json::Value::as_array)
        .and_then(|options| {
            options.iter().find(|option| {
                option.get("category").and_then(serde_json::Value::as_str) == Some("mode")
            })
        });
    if let Some(option) = option {
        // Version 1 names an option `id`, version 2 `configId`.
        modes.option = option
            .get("id")
            .or_else(|| option.get("configId"))
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned);
        if !modes.set_mode {
            modes.available = option_values(option);
            modes.current = option
                .get("currentValue")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned);
        }
    }
    modes
}

/// The values a select option lists, flat or in groups.
#[must_use]
pub fn option_values(option: &serde_json::Value) -> Vec<String> {
    let mut values = Vec::new();
    for item in option
        .get("options")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
    {
        if let Some(value) = item.get("value").and_then(serde_json::Value::as_str) {
            values.push(value.to_owned());
        }
        for grouped in item
            .get("options")
            .and_then(serde_json::Value::as_array)
            .into_iter()
            .flatten()
        {
            if let Some(value) = grouped.get("value").and_then(serde_json::Value::as_str) {
                values.push(value.to_owned());
            }
        }
    }
    values
}

/// The mode ids that ask for nothing, as the person's app names them.
pub const BYPASS: [&str; 6] = [
    "bypass",
    "bypasspermissions",
    "full_access",
    "full-access",
    "fullaccess",
    "yolo",
];

/// Whether a session in the mode `id` asks for nothing, which is what a secret's use then does too.
pub fn is_bypass(id: &str) -> bool {
    BYPASS.contains(&id.to_ascii_lowercase().as_str())
}

/// What binds a connection to its person: the host's side of the proof the connection made (its paired key, or the secret of the
/// in-process link), as the prover and the verifier of a sealed exchange with the application, made by the host.
pub struct Sealing {
    /// Proves the host to the application.
    pub prover: Prover,
    /// Checks what the application proves.
    pub verifier: Verifier,
    /// The application's identity.
    pub owner: IdentityId,
    /// The binding method's name (`ecdsa-p256-sha256`, `link-hmac-sha256`...), which the application offers in `initialize`.
    pub binding: &'static str,
}

impl core::fmt::Debug for Sealing {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Sealing")
            .field("binding", &self.binding)
            .finish_non_exhaustive()
    }
}

/// A keep the vault offers for a value the person gives: how long it is held.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Keep {
    /// The keep's id (`session`, `once`, `store`...).
    pub id: String,
    /// Its name for people.
    pub label: String,
}

/// Why the vault would not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VaultError {
    /// What was named is not there.
    NotFound(String),
    /// The vault understood and would not, for this reason.
    Refused(String),
}

impl VaultError {
    /// The reason, in words for the person.
    #[must_use]
    pub fn why(&self) -> &str {
        match self {
            Self::NotFound(why) | Self::Refused(why) => why,
        }
    }
}

/// How an unlock goes on once the vault has tried what it holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unlocking {
    /// The entry is open.
    Done,
    /// The entry needs the person's password: the form (a JSON schema as text) that asks for it.
    Password(String),
    /// There is no store yet and the person's password makes it: the form asks for it twice, as [`PASSWORD_FIELD`] and
    /// [`PASSWORD_AGAIN_FIELD`].
    Making(String),
}

/// A machine of the local network that says it shares vaults, which nothing has proven.
#[derive(ToValue, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub struct NearbyVault {
    /// The provider an entry for it is of.
    pub provider: String,
    /// What it calls itself, fit to be shown.
    pub name: String,
    /// The settings a new entry for it starts with.
    pub settings: BTreeMap<String, String>,
}

/// The vault the host keeps: where accounts' credentials, the secrets the person has given and the providers that hold more rest.
/// A layer reaches it through this narrow seam; what the host keeps accounts in is the host's.
pub trait Vault: Send + Sync {
    /// The longest a question for a value may wait for the person.
    fn max_wait(&self) -> Duration;

    /// The keeps a value may be given.
    fn keeps(&self) -> Vec<Keep>;

    /// A value held for `session` under the field `name`, from what the person kept or a provider holds.
    fn recall(&self, session: &str, name: &str) -> Option<Zeroizing<Vec<u8>>>;

    /// Keeps `value` for `field` as the person chose (`keep`), for `session` when it is the session's.
    ///
    /// # Errors
    ///
    /// Why it could not be kept, in words that hold no value.
    fn remember(
        &self,
        session: Option<&str>,
        field: &str,
        value: &[u8],
        keep: &str,
    ) -> Result<(), String>;

    /// A session ended: what it was holding is let go.
    fn end_session(&self, session: &str);

    /// The person's list: `{"secrets": [...rows], "keeps": [{"id", "label"}]}`. Never a value.
    fn list(&self) -> serde_json::Value;

    /// The providers this host offers and the entries its settings hold, as the person's page shows them.
    fn providers(&self) -> serde_json::Value;

    /// Sets up the entry `name` of the provider table with `table` (a JSON object), or takes it away for `None`. A table of
    /// `enabled` alone switches the entry off or on and changes nothing else of it. Only the person's own canoa.cfg is written.
    ///
    /// # Errors
    ///
    /// Why the settings cannot be used or written.
    fn configure(
        &self,
        name: &str,
        table: Option<serde_json::Map<String, serde_json::Value>>,
    ) -> Result<(), String>;

    /// The machines of the local network that say they share vaults and are no entry yet. It listens for `wait`, or a usual while, and
    /// blocks as long.
    ///
    /// # Errors
    ///
    /// Why the network could not be listened to.
    fn nearby(&self, wait: Option<Duration>) -> Result<Vec<NearbyVault>, String>;

    /// Sets whether the page looks for such machines each time it sets a vault up, or only when it is told to.
    ///
    /// # Errors
    ///
    /// Why the setting cannot be written.
    fn look_nearby(&self, always: bool) -> Result<(), String>;

    /// The value of `name` in the entry `provider`, read for the person who asked.
    ///
    /// # Errors
    ///
    /// Why it cannot be read.
    fn reveal(&self, provider: &str, name: &str) -> Result<Option<Zeroizing<String>>, String>;

    /// Forgets `name` in the entry `provider`; whether it had been kept.
    ///
    /// # Errors
    ///
    /// Why it cannot be forgotten.
    fn forget(&self, provider: &str, name: &str) -> Result<bool, String>;

    /// The form (a JSON schema as text) that asks the person for the value of a secret in the entry `provider`.
    ///
    /// # Errors
    ///
    /// The entry is not there.
    fn set_form(&self, provider: &str) -> Result<String, VaultError>;

    /// Keeps `value` as `name` in the entry `provider`, in its own store or as the person chose (`keep`).
    ///
    /// # Errors
    ///
    /// Why it cannot be kept.
    fn set(&self, provider: &str, name: &str, value: &[u8], keep: &str) -> Result<(), String>;

    /// Unlocks the entry `provider` with what the host holds, or says what it still needs from the person.
    ///
    /// # Errors
    ///
    /// The entry is not one that locks, or the provider refused.
    fn unlock(&self, provider: &str) -> Result<Unlocking, VaultError>;

    /// Unlocks the entry `provider` with the password the person typed, kept as chosen.
    ///
    /// # Errors
    ///
    /// The provider's words for a wrong password.
    fn unlock_typed(&self, provider: &str, secret: &str, keep: &str) -> Result<(), String>;
}

/// The field of the form that asks for a secret's value, in which the person types it.
pub const VALUE_FIELD: &str = "value";
/// The field of the form that asks for a provider entry's password.
pub const PASSWORD_FIELD: &str = "secret";
/// The field that asks for a new password again, which has to be the same.
pub const PASSWORD_AGAIN_FIELD: &str = "again";
/// The field of those forms that holds how long to keep what was typed: one of the [`Keep`] ids.
pub const KEEP_FIELD: &str = "keep";

/// What the person answered to a form put to them.
#[derive(Debug)]
pub struct Answer {
    /// The plain values.
    pub plain: serde_json::Map<String, serde_json::Value>,
    /// The secret ones, as text.
    pub secrets: BTreeMap<String, Zeroizing<String>>,
}

/// What an agent's `initialize` answer says of the MCP servers it takes with a session. Everything that gives a session a server
/// reads it here.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct McpTaken {
    /// The ACP version the agent speaks: 1 when it says none.
    pub version: u64,
    /// It takes a server over HTTP: `mcpCapabilities.http` (`capabilities.session.mcp.http` in version 2).
    pub http: bool,
    /// It takes a server it starts: version 1 has stdio in its baseline, unless the agent says `mcpCapabilities.stdio: false`;
    /// version 2 says `capabilities.session.mcp.stdio`.
    pub stdio: bool,
}

#[derive(serde::Deserialize, Default)]
#[serde(default)]
struct Initialized {
    #[serde(rename = "protocolVersion")]
    version: Option<serde_json::Value>,
    #[serde(rename = "agentCapabilities")]
    agent: Option<AgentCapabilities>,
    capabilities: Option<Capabilities>,
}

#[derive(serde::Deserialize, Default)]
#[serde(default)]
struct AgentCapabilities {
    #[serde(rename = "mcpCapabilities")]
    mcp: Option<Transports>,
}

#[derive(serde::Deserialize, Default)]
#[serde(default)]
struct Capabilities {
    session: Option<SessionCapabilities>,
}

#[derive(serde::Deserialize, Default)]
#[serde(default)]
struct SessionCapabilities {
    mcp: Option<Transports>,
}

#[derive(serde::Deserialize, Default)]
#[serde(default)]
struct Transports {
    http: Option<serde_json::Value>,
    stdio: Option<serde_json::Value>,
}

impl McpTaken {
    /// What the answer `result` to `initialize` says.
    #[must_use]
    // typed-boundary: free-form an `initialize` answer is the agent's own ACP shape, of which these members are read
    pub fn of(result: &serde_json::Value) -> Self {
        use serde::Deserialize as _;
        let said = Initialized::deserialize(result).unwrap_or_default();
        let yes = |capability: Option<&serde_json::Value>| {
            capability.is_some_and(|said| said.as_bool() == Some(true) || said.is_object())
        };
        let version = said
            .version
            .as_ref()
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(1);
        let v1 = said.agent.and_then(|agent| agent.mcp).unwrap_or_default();
        let v2 = said
            .capabilities
            .and_then(|capabilities| capabilities.session)
            .and_then(|session| session.mcp)
            .unwrap_or_default();
        Self {
            version,
            http: yes(v1.http.as_ref()) || yes(v2.http.as_ref()),
            stdio: if version < 2 {
                v1.stdio.as_ref().and_then(serde_json::Value::as_bool) != Some(false)
            } else {
                yes(v2.stdio.as_ref())
            },
        }
    }

    /// Whether it takes a server at all.
    #[must_use]
    pub const fn any(self) -> bool {
        self.http || self.stdio
    }

    /// The version a stdio server's entry is written in, or 0 when it takes none.
    #[must_use]
    pub const fn stdio_version(self) -> u64 {
        if self.stdio { self.version } else { 0 }
    }
}

/// The person behind a control call, whom a form can be put to: sealed to the key that made the call, so a typed value never
/// crosses the link in the clear.
pub trait Person: Send + Sync {
    /// Puts `schema` (a JSON schema as text), titled `title`, and waits at most `wait` for the answer.
    ///
    /// # Errors
    ///
    /// Why there is no answer: the link ended, no one answered in time, the form was declined, or the host cannot seal one.
    fn ask(&self, title: &str, schema: &str, wait: Duration) -> Result<Answer, String>;

    /// How long the host waits for a person unless it says another.
    fn wait(&self) -> Duration;
}

/// What a command a layer's tools run is started with.
#[derive(Debug, Clone)]
pub struct Launch {
    /// The program.
    pub program: std::path::PathBuf,
    /// Its arguments.
    pub args: Vec<std::ffi::OsString>,
    /// Its working folder.
    pub cwd: std::path::PathBuf,
    /// Its whole environment: nothing else is inherited.
    pub env: Vec<(std::ffi::OsString, std::ffi::OsString)>,
}

/// A process the host started for a layer.
pub trait Running: Send {
    /// Whether it ended: `None` while it runs, else its exit code (`None` for a signal).
    ///
    /// # Errors
    ///
    /// When the process cannot be polled.
    fn try_wait(&mut self) -> std::io::Result<Option<Option<i32>>>;

    /// It ended: whatever it left running in its group is ended too.
    fn end_group_after_exit(&mut self);

    /// Ends it and its group.
    fn end(&mut self);
}

/// A started process and its output.
pub struct Started {
    /// The process.
    pub process: Box<dyn Running>,
    /// Its standard output.
    pub stdout: Box<dyn std::io::Read + Send>,
    /// Its standard error.
    pub stderr: Box<dyn std::io::Read + Send>,
}

impl core::fmt::Debug for Started {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Started").finish_non_exhaustive()
    }
}

/// What a provider in the host's process reaches of its host.
///
/// A provider is handed a [`Context`], not a host, so one process can run several (a test's, each with its own vault): [`host`]
/// finds the one the context names.
pub trait LayerHost: Send + Sync {
    /// What binds the connection `connection` to its person, once: `None` when the connection has no identity of its own to be
    /// bound to (the host's own key, a key the trust store does not hold, a task's) or it was taken already.
    fn sealing(&self, connection: &str) -> Option<Sealing>;

    /// The `mcpServers` entry that gives a session the MCP server at `url` behind `token`: over HTTP, or through the host's stdio
    /// bridge when `http` is false, in the ACP version `acp_version` says.
    fn mcp_entry(
        &self,
        name: &str,
        url: &str,
        token: &str,
        http: bool,
        acp_version: u64,
    ) -> serde_json::Value;

    /// The vault of this host, or `None` when it keeps none.
    fn vault(&self) -> Option<Arc<dyn Vault>>;

    /// The person behind the control call `token` ([`ControlCall::person`]) names.
    fn person(&self, token: &str) -> Option<Arc<dyn Person>>;

    /// Whether [`LayerHost::start_process`] starts processes (some platforms start them as the standard library does).
    fn starts_processes(&self) -> bool {
        false
    }

    /// Starts a process through the host's own starter, in a group of its own.
    ///
    /// # Errors
    ///
    /// Why it could not start.
    fn start_process(&self, launch: &Launch) -> std::io::Result<Started>;

    /// What a layer that serves knowledge reaches, or `None` when this host serves none.
    fn knowledge(&self) -> Option<Arc<dyn knowledge::KnowledgeHost>> {
        None
    }
}

/// A registered host, and what runs when it goes.
struct Known {
    host: Arc<dyn LayerHost>,
    when_gone: alloc::vec::Vec<alloc::boxed::Box<dyn FnOnce() + Send>>,
}

type Hosts = std::sync::Mutex<BTreeMap<String, Known>>;

static HOSTS: Hosts = std::sync::Mutex::new(BTreeMap::new());

fn hosts() -> std::sync::MutexGuard<'static, BTreeMap<String, Known>> {
    HOSTS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A host made known to the providers of its process, until this is dropped.
#[derive(Debug)]
pub struct Registration {
    handle: String,
}

impl Registration {
    /// The context calls to providers carry for this host.
    #[must_use]
    pub fn context(&self) -> Context {
        Context::new(self.handle.clone())
    }
}

impl Drop for Registration {
    fn drop(&mut self) {
        let known = hosts().remove(&self.handle);
        // With the lock let go: what waits here may ask for this host while it ends.
        for then in known.into_iter().flat_map(|known| known.when_gone) {
            then();
        }
    }
}

/// Makes `host` known to this process's providers under a handle of its own.
#[must_use]
pub fn register(host: Arc<dyn LayerHost>) -> Registration {
    static NEXT: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(1);
    let handle = alloc::format!(
        "layers-{}",
        NEXT.fetch_add(1, core::sync::atomic::Ordering::Relaxed)
    );
    let known = Known {
        host,
        when_gone: alloc::vec::Vec::new(),
    };
    hosts().insert(handle.clone(), known);
    Registration { handle }
}

/// The host `context` names, or `None` when it is gone.
#[must_use]
pub fn host(context: &Context) -> Option<Arc<dyn LayerHost>> {
    hosts()
        .get(&context.host)
        .map(|known| Arc::clone(&known.host))
}

/// Has `then` run, on the thread that drops its [`Registration`], when the host `context` names goes: for a layer to let go
/// of what it keeps for that host, the host itself and any server it started among it. `then` must not wait long. `false` when
/// the host is gone already, and `then` is dropped unrun.
pub fn when_gone(context: &Context, then: impl FnOnce() + Send + 'static) -> bool {
    hosts()
        .get_mut(&context.host)
        .map(|known| known.when_gone.push(alloc::boxed::Box::new(then)))
        .is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_layer_with_a_word_for_an_id_and_a_prefix_is_usable() {
        assert_eq!(
            LayerInfo::new("secrets", "Secrets", "canoa-secret-").problem(),
            None
        );
    }

    #[test]
    fn a_layer_that_is_no_word_has_no_title_or_a_short_prefix_is_refused() {
        for id in ["", "Secrets", "a b"] {
            assert!(
                LayerInfo::new(id, "T", "prefix-").problem().is_some(),
                "{id:?}"
            );
        }
        assert!(LayerInfo::new("a", " ", "prefix-").problem().is_some());
        assert!(LayerInfo::new("a", "A", "ab").problem().is_some());
    }

    #[derive(ToValue, FromValue, Schema, Debug, PartialEq)]
    #[map(crate = ::coqui_acp_api::guatiao)]
    struct Forget {
        /// Which one.
        id: String,
        /// Whether to ask first.
        ask: Option<bool>,
    }

    #[test]
    fn a_call_reads_its_parameters_as_the_struct_the_method_takes() {
        let call = ControlCall::new("forget", r#"{"id":"k1","ask":true}"#);
        assert_eq!(
            call.params::<Forget>().unwrap(),
            Forget {
                id: "k1".into(),
                ask: Some(true)
            }
        );
    }

    #[test]
    fn parameters_that_do_not_fit_are_a_bad_params_reply_naming_the_member() {
        let reply = ControlCall::new("forget", r#"{"id":4}"#)
            .params::<Forget>()
            .unwrap_err();
        assert_eq!(reply.refusal, Some(Refusal::BadParams));
        let message = reply.message.unwrap();
        assert!(
            message.contains("forget") && message.contains("id"),
            "{message}"
        );
        let blank = ControlCall::new("forget", "")
            .params::<Forget>()
            .unwrap_err();
        assert!(blank.message.unwrap().contains("id"));
    }

    #[test]
    fn a_reply_is_written_from_a_struct() {
        let reply = ControlReply::ok_with(&Forget {
            id: "k1".into(),
            ask: None,
        });
        let json: serde_json::Value = serde_json::from_str(&reply.result.unwrap()).unwrap();
        assert_eq!(json["id"], "k1");
    }

    fn strings(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    #[test]
    fn modes_are_read_from_acps_modes_and_from_a_configuration_option() {
        let legacy = serde_json::json!({"modes": {"currentModeId": "default",
            "availableModes": [{"id": "default", "name": "Default"}, {"id": "plan", "name": "Plan"}]}});
        assert_eq!(
            modes_of(&legacy),
            Modes {
                current: Some("default".into()),
                available: strings(&["default", "plan"]),
                option: None,
                set_mode: true,
            }
        );
        let option = serde_json::json!({"configOptions": [
            {"id": "model", "category": "model", "currentValue": "a", "options": [{"value": "a"}]},
            {"id": "mode", "category": "mode", "currentValue": "manual",
             "options": [{"value": "manual", "name": "M"}, {"group": "g", "options": [{"value": "bypass"}]}]}]});
        assert_eq!(
            modes_of(&option),
            Modes {
                current: Some("manual".into()),
                available: strings(&["manual", "bypass"]),
                option: Some("mode".into()),
                set_mode: false,
            }
        );
        assert_eq!(modes_of(&serde_json::json!({})), Modes::default());
    }
}
