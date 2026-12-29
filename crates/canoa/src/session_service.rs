//! The `session_service` kind: something a library runs for the sessions of a host and hands to them.
//!
//! What a host gives its sessions beyond the agent itself (a knowledge index, the secrets an agent may use, a person's mail) is not
//! Canoa's to list: each is a provider of this kind. A provider describes itself (its id, what it gives a session) and the host asks
//! it three things: whether to give it to a connection's sessions now ([`SessionService::offered`]), to answer a call of one of its
//! tools ([`SessionService::call`], [`SessionService::resume`]), and to answer a control method of its own namespace
//! ([`SessionService::control`]). What a service gives a session is an open list:
//!
//! - an MCP server of `tools` the session is given, named `server`, with an optional skill that says when to use them;
//!
//! A change a tool would make that the person must allow is not asked by the provider: the call answers [`Outcome::asking`] with what
//! the person is shown, the host puts it to the person on the client the session belongs to, and answers the provider with
//! [`SessionService::resume`].
//!
//! A service keeps nothing of the host's: its settings are a table of canoa.cfg, its secrets rest where the host keeps secrets, and
//! the other providers it uses (a service's backends) are the host's registries. It reaches them through the [`ServiceHost`]
//! its [`Context`] names, so one process can run several hosts, each with its own files.
//!
//! The models are plain data, the same in every language; [`ServiceHost`] is for a provider in the host's own process.

use crate::reach::HostReach;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use coqui_acp_api::guatiao::library::{ProviderError, Registry};
use coqui_acp_api::guatiao::{FromValue, Schema, ToValue};

/// The name of the `session_service` kind.
pub const KIND: &str = "session_service";

/// The most bytes of one skill file, so a provider cannot make a session's skills large.
pub const MAX_SKILL_BYTES: usize = 64 * 1024;

/// One file of a skill a service delivers with its tools.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct SkillFile {
    /// Its path inside the skill, with `/` between folders (`SKILL.md`).
    pub path: String,
    /// What it holds, as text.
    pub text: String,
}

impl SkillFile {
    /// A skill file at `path` holding `text`.
    #[must_use]
    pub fn new(path: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            text: text.into(),
        }
    }
}

/// One tool of the MCP server a service gives a session.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct ToolInfo {
    /// The tool's name, as the agent calls it.
    pub name: String,
    /// What it does, for the agent.
    pub description: String,
    /// The JSON Schema of its arguments, as JSON text of an object.
    pub input_schema: String,
    /// Whether its answers hold text that others wrote (a message, a page): a session that has had such an answer is exposed, which
    /// the host keeps for the session's later calls ([`ToolCall::exposed`]).
    #[map(default)]
    pub untrusted: bool,
}

impl ToolInfo {
    /// A tool called `name` that `description` says, taking the arguments `input_schema` (JSON text) describes.
    #[must_use]
    pub fn new(
        name: impl Into<String>,
        description: impl Into<String>,
        input_schema: impl Into<String>,
    ) -> Self {
        Self {
            name: name.into(),
            description: description.into(),
            input_schema: input_schema.into(),
            untrusted: false,
        }
    }

    /// This tool marked as one whose answers hold text that others wrote.
    #[must_use]
    pub fn untrusted(mut self) -> Self {
        self.untrusted = true;
        self
    }

    /// A tool called `name` that `description` says, taking the arguments `A` holds: its JSON Schema is `A`'s, so the schema the
    /// agent is told and the struct [`ToolCall::arguments`] reads are one.
    ///
    /// # Errors
    ///
    /// When `A`'s schema cannot be written.
    pub fn taking<A: Schema>(
        name: impl Into<String>,
        description: impl Into<String>,
    ) -> Result<Self, String> {
        let tool = coqui_acp_api::mcp::ToolInfo::taking::<A>(name, description)?;
        let schema = serde_json::to_string(&tool.input_schema).map_err(|why| why.to_string())?;
        Ok(Self::new(tool.name, tool.description, schema))
    }
}

/// What a service is and what it gives a session, from [`SessionService::describe`].
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct ServiceInfo {
    /// The id it is found by: a word of lower-case letters, digits and `_`, 1 to 32. It is the key of the service's table in canoa.cfg
    /// (`[host.services.ID]`) and the namespace of its control methods (`ID/accounts`).
    pub id: String,
    /// Its name for people.
    pub title: String,
    /// The name of the MCP server a session is given, a word of lower-case letters, digits, `-` and `_`; none when the service gives
    /// no tools.
    pub server: Option<String>,
    /// The tools of that server.
    #[map(default)]
    pub tools: Vec<ToolInfo>,
    /// The name of the skill delivered with the tools, a word like `server`; none for no skill.
    pub skill: Option<String>,
    /// The files of that skill, `SKILL.md` among them.
    #[map(default)]
    pub skill_files: Vec<SkillFile>,
    /// A narrower control grant that lets a key call this service's control methods (`ID/*`) and receive its pushes, besides
    /// `services.setup`; `None` means `services.setup` alone.
    pub grant: Option<String>,
    /// Whether headless `canoa run` sessions (which hold no `services` grant) are still given this service's MCP server.
    #[map(default)]
    pub in_runs: bool,
}

impl ServiceInfo {
    /// A service that gives nothing yet.
    #[must_use]
    pub fn new(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            server: None,
            tools: Vec::new(),
            skill: None,
            skill_files: Vec::new(),
            grant: None,
            in_runs: false,
        }
    }

    /// Why this provider cannot be offered, or `None` when it can.
    #[must_use]
    pub fn problem(&self) -> Option<String> {
        if !is_id(&self.id) {
            return Some(alloc::format!(
                "the service id {:?} is not 1 to 32 lower-case letters, digits and _",
                self.id
            ));
        }
        if self.title.trim().is_empty() {
            return Some(alloc::format!("the service {:?} has no title", self.id));
        }
        if let Some(server) = &self.server
            && !is_name(server)
        {
            return Some(alloc::format!(
                "the server name {server:?} of the service {:?} is not 1 to 32 lower-case letters, digits, - and _",
                self.id
            ));
        }
        if self.server.is_none() && !self.tools.is_empty() {
            return Some(alloc::format!(
                "the service {:?} has tools and no server to carry them",
                self.id
            ));
        }
        let mut seen: Vec<&str> = Vec::new();
        for tool in &self.tools {
            if tool.name.trim().is_empty() || seen.contains(&tool.name.as_str()) {
                return Some(alloc::format!(
                    "the service {:?} names a tool twice or with no name",
                    self.id
                ));
            }
            seen.push(&tool.name);
            if serde_json::from_str::<serde_json::Value>(&tool.input_schema)
                .map_or(true, |schema| !schema.is_object())
            {
                return Some(alloc::format!(
                    "the input schema of the tool {:?} is not a JSON object",
                    tool.name
                ));
            }
        }
        if let Some(skill) = &self.skill {
            if !is_name(skill) {
                return Some(alloc::format!(
                    "the skill name {skill:?} of the service {:?} is not 1 to 32 lower-case letters, digits, - and _",
                    self.id
                ));
            }
            if !self.skill_files.iter().any(|file| file.path == "SKILL.md") {
                return Some(alloc::format!("the skill {skill:?} has no SKILL.md"));
            }
        }
        for file in &self.skill_files {
            if file.text.len() > MAX_SKILL_BYTES
                || file.path.is_empty()
                || file.path.starts_with('/')
                || file
                    .path
                    .split('/')
                    .any(|part| part.is_empty() || part == "..")
            {
                return Some(alloc::format!(
                    "the skill file {:?} of the service {:?} has a path that leaves the skill or is too large",
                    file.path,
                    self.id
                ));
            }
        }
        if let Some(grant) = &self.grant
            && !is_grant(grant)
        {
            return Some(alloc::format!(
                "the grant name {grant:?} of the service {:?} is not 1 to 64 lower-case letters, digits and dots",
                self.id
            ));
        }
        None
    }
}

fn is_grant(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 64
        && !text.starts_with('.')
        && !text.ends_with('.')
        && !text.contains("..")
        && text
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'.')
}

/// Whether `text` is a service id: 1 to 32 lower-case letters, digits and `_`.
#[must_use]
pub fn is_id(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 32
        && text
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}

fn is_name(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 32
        && text.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_' || byte == b'-'
        })
}

/// Which host a call is for: the name [`register`] gave its [`ServiceHost`].
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct Context {
    /// The host's handle, which [`host`] turns into its [`ServiceHost`].
    pub host: String,
}

impl Context {
    /// The context of the host registered as `host`.
    #[must_use]
    pub fn new(host: impl Into<String>) -> Self {
        Self { host: host.into() }
    }
}

/// A call of one tool.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct ToolCall {
    /// The tool's name.
    pub tool: String,
    /// Its arguments, as JSON text.
    pub arguments: String,
    /// The session the call is made in, as the host names it; none while the host does not know it yet.
    pub session: Option<String>,
    /// What that session has been exposed to so far: the sources the host and the services' earlier answers gave it
    /// ([`Outcome::exposes`]), such as `tool:canoa-mail/mail_read`.
    #[map(default)]
    pub exposed: Vec<String>,
    /// The folder the session was opened with (the `cwd` of its `session/new`, `session/load` or `session/resume`), as the client
    /// wrote it; none while the host does not know it. Two folders are two places, whatever repository they belong to.
    pub folder: Option<String>,
    /// The agent the session runs on, by the name the host gives it (the entry's name); none while the host does not know it.
    pub agent: Option<String>,
}

impl ToolCall {
    /// A call of `tool` with `arguments` (JSON text), in no known session.
    #[must_use]
    pub fn new(tool: impl Into<String>, arguments: impl Into<String>) -> Self {
        Self {
            tool: tool.into(),
            arguments: arguments.into(),
            session: None,
            exposed: Vec::new(),
            folder: None,
            agent: None,
        }
    }

    /// This call made in a session that runs on the agent `agent`.
    #[must_use]
    pub fn in_agent(mut self, agent: Option<String>) -> Self {
        self.agent = agent;
        self
    }

    /// This call made in `session`, whose exposure so far is `exposed`.
    #[must_use]
    pub fn in_session(mut self, session: Option<String>, exposed: Vec<String>) -> Self {
        self.session = session;
        self.exposed = exposed;
        self
    }

    /// This call made in a session opened with `folder`.
    #[must_use]
    pub fn in_folder(mut self, folder: Option<String>) -> Self {
        self.folder = folder;
        self
    }

    /// The arguments read as the struct `A` the tool takes; blank arguments are an object with no members.
    ///
    /// # Errors
    ///
    /// Why they do not fit, naming the member, in words the agent can act on.
    pub fn arguments<A: FromValue>(&self) -> Result<A, String> {
        crate::typed::from_object(&self.arguments)
            .map_err(|why| alloc::format!("the arguments of {}: {why}", self.tool))
    }
}

/// What the person answered to a question a tool put.
#[derive(ToValue, FromValue, Schema, Debug, Clone, Copy, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao, rename_all = "snake_case")]
pub enum Answer {
    /// The person said yes.
    Allowed,
    /// Nobody was asked: the person put the session in a mode that asks for nothing.
    Silent,
    /// The person said no.
    Declined,
}

/// Where a session is, as far as handing it a turn goes.
#[derive(ToValue, FromValue, Schema, Debug, Clone, Copy, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao, rename_all = "snake_case")]
pub enum Seat {
    /// The host holds the session open: a turn can be handed to it.
    Open,
    /// The host keeps this agent's sessions but this one is not open now: it can be opened ([`ServiceHost::open_session`]).
    Closed,
    /// The host cannot hand this session a turn, ever: the agent's sessions end with their connection, or the host does not serve it.
    Unkept,
}

/// What a service may know of a session before it hands it a turn.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct SessionStatus {
    /// Where the session is.
    pub seat: Seat,
    /// Whether a turn is running in it.
    pub turn_running: bool,
    /// How many messages of the clients' wait to start.
    pub queued: u32,
    /// How many permission questions wait for an answer.
    pub permissions: u32,
}

impl SessionStatus {
    /// A session in `seat` that is doing nothing.
    #[must_use]
    pub const fn at(seat: Seat) -> Self {
        Self {
            seat,
            turn_running: false,
            queued: 0,
            permissions: 0,
        }
    }

    /// Whether a turn can start now without going before or after anything of the person's.
    #[must_use]
    pub const fn free(&self) -> bool {
        matches!(self.seat, Seat::Open)
            && !self.turn_running
            && self.queued == 0
            && self.permissions == 0
    }
}

/// A message the host hands a session as a turn of its own.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct Turn {
    /// What the agent is sent, and what every client of the conversation shows.
    pub text: String,
    /// The service the turn is for (its id), which a client reads to say who sent it.
    pub service: String,
    /// What the turn is about, by the service's own names, so a client can link them.
    #[map(default)]
    pub refs: Vec<String>,
}

impl Turn {
    /// A turn saying `text` for `service`, about `refs`.
    #[must_use]
    pub fn new(text: impl Into<String>, service: impl Into<String>, refs: Vec<String>) -> Self {
        Self {
            text: text.into(),
            service: service.into(),
            refs,
        }
    }
}

/// Something a service holds that waits for the person, which the host tells them of ([`ServiceHost::waiting`]).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Waiting {
    /// The event of `[notifications]` that tells of it (`ask`).
    pub event: String,
    /// The session it came from.
    pub session: String,
    /// The host's name for that session's agent, when the service knows it.
    pub agent: Option<String>,
    /// The service's own id for it, which [`ServiceHost::waiting_over`] takes it back by.
    pub item: String,
    /// The query that brings it up on the host's web page (`ask=a12`).
    pub open: Option<String>,
    /// How long after the session's latest one the host tells, unless the turn ends first.
    pub quiet_ms: u64,
}

impl Waiting {
    /// `item` of the session `session`, told as `event` with no wait.
    #[must_use]
    pub fn new(
        event: impl Into<String>,
        session: impl Into<String>,
        item: impl Into<String>,
    ) -> Self {
        Self {
            event: event.into(),
            session: session.into(),
            agent: None,
            item: item.into(),
            open: None,
            quiet_ms: 0,
        }
    }
}

/// What became of a [`Turn`].
#[derive(ToValue, FromValue, Schema, Debug, Clone, Copy, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao, rename_all = "snake_case")]
pub enum TurnResult {
    /// The agent took it: it began the turn or answered it.
    Accepted,
    /// Nothing was sent: the session was not free (a turn, a queued message or a permission question came first).
    Busy,
    /// The agent or the host turned it down, and said why; the message did not take effect.
    Refused,
    /// It was sent and the link broke before the agent answered: whether the agent has it is not known.
    Unknown,
}

/// The answer to a [`Turn`].
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct TurnOutcome {
    /// What became of it.
    pub result: TurnResult,
    /// Why, for anything but `accepted`.
    pub why: Option<String>,
    /// When a turn turned down for a time may be tried again, in milliseconds since the Unix epoch.
    pub retry_at_ms: Option<i64>,
}

impl TurnOutcome {
    /// The agent took it.
    #[must_use]
    pub const fn accepted() -> Self {
        Self {
            result: TurnResult::Accepted,
            why: None,
            retry_at_ms: None,
        }
    }

    /// Nothing was sent, because of `why`.
    #[must_use]
    pub fn busy(why: impl Into<String>) -> Self {
        Self {
            result: TurnResult::Busy,
            why: Some(why.into()),
            retry_at_ms: None,
        }
    }

    /// It was turned down, because of `why`.
    #[must_use]
    pub fn refused(why: impl Into<String>) -> Self {
        Self {
            result: TurnResult::Refused,
            why: Some(why.into()),
            retry_at_ms: None,
        }
    }

    /// This outcome, not to be tried again before `at_ms`.
    #[must_use]
    pub fn not_before(mut self, at_ms: Option<i64>) -> Self {
        self.retry_at_ms = at_ms;
        self
    }

    /// It is not known whether the agent has it, because of `why`.
    #[must_use]
    pub fn unknown(why: impl Into<String>) -> Self {
        Self {
            result: TurnResult::Unknown,
            why: Some(why.into()),
            retry_at_ms: None,
        }
    }
}

/// A call that goes on once the person answered: [`SessionService::resume`].
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct Resume {
    /// The tool's name.
    pub tool: String,
    /// The `state` of the [`Question`] the person was asked.
    pub state: String,
    /// What they answered.
    pub answer: Answer,
}

impl Resume {
    /// The call of `tool` that `state` kept, answered with `answer`.
    #[must_use]
    pub fn new(tool: impl Into<String>, state: impl Into<String>, answer: Answer) -> Self {
        Self {
            tool: tool.into(),
            state: state.into(),
            answer,
        }
    }
}

/// What the person is asked before a tool goes on.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct Question {
    /// The change in a line.
    pub title: String,
    /// The change in plain words, as the person reads it.
    pub text: String,
    /// What the question is bound to (a digest of the change), so an answer cannot be taken for another's.
    pub digest: String,
    /// What the provider needs to go on, handed back by [`SessionService::resume`]; the host keeps it and reads none of it.
    pub state: String,
}

impl Question {
    /// A question titled `title`, saying `text`, bound to `digest`, which goes on from `state`.
    #[must_use]
    pub fn new(
        title: impl Into<String>,
        text: impl Into<String>,
        digest: impl Into<String>,
        state: impl Into<String>,
    ) -> Self {
        Self {
            title: title.into(),
            text: text.into(),
            digest: digest.into(),
            state: state.into(),
        }
    }
}

/// How a tool call went: the answer, or a question the person must answer first.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct Outcome {
    /// What `tools/call` answers, as JSON text (`{"content": [...], "isError": false}`); none while `ask` is set.
    pub result: Option<String>,
    /// What to say in the session, in the person's view, besides the result.
    pub note: Option<String>,
    /// A question to put to the person before the call goes on.
    pub ask: Option<Question>,
    /// Sources the answer exposes the session to, which the host keeps for the session and hands back on its later calls.
    #[map(default)]
    pub exposes: Vec<String>,
    /// What the service wants to hear of once the host has written `result` to the agent, or could not:
    /// [`SessionService::written`] is called with it.
    pub receipt: Option<String>,
}

impl Outcome {
    /// A finished call that answered `result` (JSON text).
    #[must_use]
    pub fn done(result: impl Into<String>) -> Self {
        Self {
            result: Some(result.into()),
            note: None,
            ask: None,
            exposes: Vec::new(),
            receipt: None,
        }
    }

    /// A finished call that answered `result`, an MCP tool result written as the JSON text the slot holds.
    #[must_use]
    pub fn answered(result: &coqui_acp_api::mcp::ToolResult) -> Self {
        Self::done(serde_json::to_string(result).unwrap_or_default())
    }

    /// This outcome, with `receipt` to be told of once its result was written to the agent.
    #[must_use]
    pub fn with_receipt(mut self, receipt: Option<String>) -> Self {
        self.receipt = receipt;
        self
    }

    /// A call that waits for the person to answer `question`.
    #[must_use]
    pub fn asking(question: Question) -> Self {
        Self {
            result: None,
            note: None,
            ask: Some(question),
            exposes: Vec::new(),
            receipt: None,
        }
    }

    /// This outcome exposing the session to `sources`.
    #[must_use]
    pub fn exposing(mut self, sources: Vec<String>) -> Self {
        self.exposes = sources;
        self
    }

    /// This outcome with `note` said in the session.
    #[must_use]
    pub fn noting(mut self, note: impl Into<String>) -> Self {
        self.note = Some(note.into());
        self
    }
}

/// A control method of the service's namespace.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct ControlCall {
    /// The method without the namespace (`accounts` for `ID/accounts`).
    pub method: String,
    /// Its parameters, as JSON text.
    pub params: String,
}

impl ControlCall {
    /// A call of `method` with `params` (JSON text).
    #[must_use]
    pub fn new(method: impl Into<String>, params: impl Into<String>) -> Self {
        Self {
            method: method.into(),
            params: params.into(),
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

/// A service a library runs for the sessions of a host.
///
/// `describe` answers the same on every call with nothing run. The other methods are asked of the host's own process, one call at a
/// time per tool call, and may take as long as a call to a server does.
#[coqui_acp_api::guatiao::kind(name = "session_service", crate = ::coqui_acp_api::guatiao)]
pub trait SessionService: Send + Sync {
    /// What this service is and what it gives a session.
    fn describe(&self) -> Result<ServiceInfo, ProviderError>;

    /// The host that keeps its home's state is serving, said once it can hand turns and tell the person, and again when a
    /// library that offers the service comes in: what a service does on its own starts here. A host that serves one run or
    /// one command and ends never says it.
    fn serving(&self, context: Context, reach: &dyn HostReach) -> Result<(), ProviderError> {
        let _ = (context, reach);
        Ok(())
    }

    /// Whether the sessions of a connection that may have it are given the service now: a service with nothing to read has
    /// nothing to give. `assistant` is true for the connection of the host's assistant, which a service may give what it gives
    /// no other session until the person turns it on.
    fn offered(
        &self,
        context: Context,
        reach: &dyn HostReach,
        assistant: bool,
    ) -> Result<bool, ProviderError>;

    /// Runs a tool, or says what the person must allow first.
    fn call(
        &self,
        context: Context,
        call: ToolCall,
        reach: &dyn HostReach,
    ) -> Result<Outcome, ProviderError>;

    /// Goes on with a tool the person was asked about.
    fn resume(
        &self,
        context: Context,
        resume: Resume,
        reach: &dyn HostReach,
    ) -> Result<Outcome, ProviderError>;

    /// Answers one control method of the service's namespace.
    fn control(
        &self,
        context: Context,
        call: ControlCall,
        reach: &dyn HostReach,
    ) -> Result<ControlReply, ProviderError>;

    /// What became of the result of a call whose [`Outcome::receipt`] was `receipt`: `written` when the host wrote it to the agent,
    /// else the agent did not get it or the host cannot say. Called once for each outcome that names a receipt.
    fn written(
        &self,
        context: Context,
        receipt: String,
        written: bool,
        reach: &dyn HostReach,
    ) -> Result<(), ProviderError> {
        let _ = (context, receipt, written, reach);
        Ok(())
    }
}

/// What a provider in the host's process reaches of its host: the host's own files, secrets and providers.
///
/// A provider is handed a [`Context`], not a host, so one process can run several (a test's, each with files of its own): [`host`]
/// finds the one the context names.
pub trait ServiceHost: Send + Sync {
    /// The table of canoa.cfg that is `service`'s own, as the text of a JSON object whose members keep the file's order; `{}` when
    /// the file has none.
    ///
    /// # Errors
    ///
    /// Why canoa.cfg cannot be read.
    fn config(&self, service: &str) -> Result<String, String>;

    /// Replaces the table `path` names inside `service`'s own table (the whole table when `path` is empty) with `table`, the text of
    /// a JSON object, or takes it out for `None`, after checking that the file would still be read. The rest of the file, its
    /// comments included, is left as it is.
    ///
    /// # Errors
    ///
    /// Why canoa.cfg cannot be changed; nothing is then.
    fn set_config(&self, service: &str, path: &[&str], table: Option<&str>) -> Result<(), String>;

    /// The table `[ext.EXTENSION]` of the person's own canoa.cfg, the settings an extension reads, as the text of a JSON object whose
    /// members keep the file's order; `{}` when the file has none. A service that manages what an extension's settings hold (the rows
    /// of its Settings section) reads it here and writes it with [`ServiceHost::set_ext_config`].
    ///
    /// # Errors
    ///
    /// Why canoa.cfg cannot be read, or that this host keeps no such tables for a service.
    fn ext_config(&self, _extension: &str) -> Result<String, String> {
        Err("this host keeps no extension tables for a service".to_owned())
    }

    /// Replaces the table `[ext.EXTENSION]` of the person's own canoa.cfg with `table`, the text of a JSON object, or takes it out for
    /// `None`, after checking that the file would still be read; a table an extension enforces is refused naming the extension. The
    /// rest of the file, its comments included, is left as it is.
    ///
    /// # Errors
    ///
    /// Why canoa.cfg cannot be changed (nothing is then), or that this host keeps no such tables for a service.
    fn set_ext_config(&self, _extension: &str, _table: Option<&str>) -> Result<(), String> {
        Err("this host keeps no extension tables for a service".to_owned())
    }

    /// The secret `id` of the host's store that an extension's settings name (`identity_secret`, `password_secret`): the value
    /// `{secret:ID}` and a daemon's secret variables read, or `None` when none is kept.
    ///
    /// # Errors
    ///
    /// Why the host's store cannot be read, or that this host keeps no such secrets for a service.
    fn ext_secret(&self, _id: &str) -> Result<Option<String>, String> {
        Err("this host keeps no extension secrets for a service".to_owned())
    }

    /// Keeps `value` as the secret `id` of the host's store that an extension's settings name, and has what waits for it read again.
    ///
    /// # Errors
    ///
    /// Why the host cannot keep it, or that this host keeps no such secrets for a service.
    fn put_ext_secret(&self, _id: &str, _value: &str) -> Result<(), String> {
        Err("this host keeps no extension secrets for a service".to_owned())
    }

    /// Forgets the secret `id` of the host's store that an extension's settings name.
    ///
    /// # Errors
    ///
    /// Why the host cannot forget it, or that this host keeps no such secrets for a service.
    fn forget_ext_secret(&self, _id: &str) -> Result<(), String> {
        Err("this host keeps no extension secrets for a service".to_owned())
    }

    /// The secret `key` the host keeps under `id`, or `None` when none is kept.
    ///
    /// # Errors
    ///
    /// Why the host's store cannot be read, or has none.
    fn secret(&self, id: &str, key: &str) -> Result<Option<String>, String>;

    /// Keeps `value` as the secret `key` under `id`.
    ///
    /// # Errors
    ///
    /// Why the host cannot keep it.
    fn put_secret(&self, id: &str, key: &str, value: &str) -> Result<(), String>;

    /// Forgets every secret kept under `id`.
    ///
    /// # Errors
    ///
    /// Why the host cannot forget them.
    fn forget_secrets(&self, id: &str) -> Result<(), String>;

    /// A line saying where secrets are kept when that is worth the person knowing (a file store, not the system's), or `None`.
    fn secrets_note(&self) -> Option<String>;

    /// The registries of providers this host loaded: the libraries it carries and the ones canoa.cfg adds.
    fn registries(&self) -> Vec<Arc<Registry>>;

    /// Whether canoa.cfg's `[host.disabled]` turns off the provider `id` of the kind `kind` (`speech_provider`, say): a service that
    /// loads providers of a kind itself leaves it out, and the library's other providers stay. None is off unless the host says so.
    fn is_off(&self, _kind: &str, _id: &str) -> bool {
        false
    }

    /// Whether this host owns the home's state (a standing host), rather than a run borrowing another host's store.
    fn owns_state(&self) -> bool {
        true
    }

    /// A reach of the host's own scope (`host`), for the calls a service makes of the providers it loads itself (the mail service's
    /// backends), which are lent one as every provider is. The default reaches nothing ([`NoReach`](crate::reach::NoReach)); the
    /// host answers its own.
    fn reach(&self) -> alloc::boxed::Box<dyn HostReach> {
        alloc::boxed::Box::new(crate::reach::NoReach)
    }

    /// The folder the host keeps `service`'s own files in, made when it is first needed; a host with no home to keep files in
    /// answers why not.
    ///
    /// # Errors
    ///
    /// Why this host has no such folder.
    fn state_dir(&self, _service: &str) -> Result<std::path::PathBuf, String> {
        Err("this host keeps no files for a service".to_owned())
    }

    /// Tells the clients of this host that may read what services give (the windows whose key holds the `services` grant) that
    /// `method` happened, as a notification of the control channel whose `params` are `params`, the text of a JSON object. A push
    /// carries what moved, not the data: the client asks the service's own methods for the rest.
    ///
    /// # Errors
    ///
    /// Why nobody can be told: this host keeps no window to tell, or `params` is not a JSON object.
    fn publish(&self, _method: &str, _params: &str) -> Result<(), String> {
        Err("this host keeps no window to tell".to_owned())
    }

    /// Tells the person that `waiting` waits for them, through the notifiers `[notifications]` names for its event. What one session
    /// reports during one turn is one notice, which says who has it and how many there are and nothing of what they hold; a session
    /// the person is looking at is not told of. The default tells nobody.
    fn waiting(&self, _waiting: &Waiting) {}

    /// Takes back what [`Self::waiting`] reported for `event` as `item`: it no longer waits, so a notice not yet sent leaves it
    /// out. The default has nothing to take back.
    fn waiting_over(&self, _event: &str, _item: &str) {}

    /// Where the session `session` of the agent `agent` (the host's name for it, when the service knows it) is, and what runs in it.
    /// The default says the host keeps no session a service could hand a turn to.
    fn session_status(&self, _agent: Option<&str>, _session: &str) -> SessionStatus {
        SessionStatus::at(Seat::Unkept)
    }

    /// Hands the open session `session` of `agent` `turn` as a turn of the host's, as if its person had written it: every client of the
    /// conversation is shown it, it is recorded with the conversation, and it counts for limits, usage, keep-awake and notices as any
    /// turn does. It waits until the agent has taken or turned it down, or the link broke, and never sends twice.
    ///
    /// A session that is running a turn, has a message of a client waiting or a permission question open is not disturbed: the answer is
    /// [`TurnResult::Busy`] and nothing is sent. The default refuses: this host hands no turns.
    fn start_turn(&self, _agent: Option<&str>, _session: &str, _turn: &Turn) -> TurnOutcome {
        TurnOutcome::refused("this host hands no turns to a session")
    }

    /// Opens the closed session `session` of `agent`, working in `folder`, so that it is [`Seat::Open`]: the host loads it as the
    /// person's own link would.
    ///
    /// # Errors
    ///
    /// Why it cannot be opened; the default says this host cannot.
    fn open_session(
        &self,
        _agent: &str,
        _session: &str,
        _folder: Option<&str>,
    ) -> Result<(), String> {
        Err("this host opens no session for a service".to_owned())
    }

    /// A new id for a secret: a random UUID in lower-case hex.
    ///
    /// # Errors
    ///
    /// When the system has no randomness.
    fn new_id(&self) -> Result<String, String>;
}

impl dyn ServiceHost + '_ {
    /// The table of canoa.cfg that is `service`'s own, read as the struct `C` that describes it (a member the file leaves out takes
    /// the field's default); the empty table when the file has none.
    ///
    /// # Errors
    ///
    /// Why canoa.cfg cannot be read, or the member of the table that does not fit `C`.
    pub fn config_as<C: FromValue>(&self, service: &str) -> Result<C, String> {
        crate::typed::from_object(&self.config(service)?)
            .map_err(|why| alloc::format!("[host.services.{service}]: {why}"))
    }

    /// [`ServiceHost::set_config`] with `table` written from the struct that describes it.
    ///
    /// # Errors
    ///
    /// Why `table` cannot be written, or canoa.cfg cannot be changed; nothing is then.
    pub fn set_config_as<C: ToValue>(
        &self,
        service: &str,
        path: &[&str],
        table: Option<&C>,
    ) -> Result<(), String> {
        let text = table.map(crate::typed::to_json).transpose()?;
        self.set_config(service, path, text.as_deref())
    }
}

/// A registered host, and what runs when it goes.
struct Known {
    host: Arc<dyn ServiceHost>,
    when_gone: alloc::vec::Vec<Gone>,
    /// When the host's end is to be over, once it has said.
    by: Option<std::time::Instant>,
}

/// What [`when_gone`] keeps.
type Gone = alloc::boxed::Box<dyn FnOnce(Option<std::time::Instant>) + Send>;

type Hosts = std::sync::Mutex<alloc::collections::BTreeMap<String, Known>>;

static HOSTS: Hosts = std::sync::Mutex::new(alloc::collections::BTreeMap::new());

fn hosts() -> std::sync::MutexGuard<'static, alloc::collections::BTreeMap<String, Known>> {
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

    /// Says when the host's end is to be over, which what [`when_gone`] runs is told: none of it waits past that.
    pub fn end_by(&self, by: std::time::Instant) {
        if let Some(known) = hosts().get_mut(&self.handle) {
            known.by = Some(by);
        }
    }
}

impl Drop for Registration {
    fn drop(&mut self) {
        let known = hosts().remove(&self.handle);
        // With the lock let go: what waits here may ask for this host while it ends.
        if let Some(known) = known {
            for then in known.when_gone {
                then(known.by);
            }
        }
    }
}

/// Makes `host` known to this process's providers under a handle of its own.
#[must_use]
pub fn register(host: Arc<dyn ServiceHost>) -> Registration {
    static NEXT: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(1);
    let handle = alloc::format!(
        "host-{}",
        NEXT.fetch_add(1, core::sync::atomic::Ordering::Relaxed)
    );
    let known = Known {
        host,
        when_gone: alloc::vec::Vec::new(),
        by: None,
    };
    hosts().insert(handle.clone(), known);
    Registration { handle }
}

/// The host `context` names, or `None` when it is gone.
#[must_use]
pub fn host(context: &Context) -> Option<Arc<dyn ServiceHost>> {
    hosts()
        .get(&context.host)
        .map(|known| Arc::clone(&known.host))
}

/// Has `then` run, on the thread that drops its [`Registration`], when the host `context` names goes: for a provider to end
/// what it keeps running for that host before the host's end is over, its database among it. `then` is given when that end is
/// to be over, when the host said ([`Registration::end_by`]), and must not wait past it, nor long with none.
/// `false` when the host is gone already, and `then` is dropped unrun.
pub fn when_gone(
    context: &Context,
    then: impl FnOnce(Option<std::time::Instant>) + Send + 'static,
) -> bool {
    hosts()
        .get_mut(&context.host)
        .map(|known| known.when_gone.push(alloc::boxed::Box::new(then)))
        .is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(ToValue, FromValue, Schema, Debug, PartialEq)]
    #[map(crate = ::coqui_acp_api::guatiao)]
    struct Find {
        /// What to look for.
        text: String,
        /// How many at most.
        limit: Option<u64>,
    }

    #[test]
    fn a_tool_takes_the_arguments_of_a_struct_and_reads_them_back() {
        let tool = ToolInfo::taking::<Find>("find", "Finds.").unwrap();
        let schema: serde_json::Value = serde_json::from_str(&tool.input_schema).unwrap();
        assert_eq!(schema["type"], "object");
        assert!(schema["properties"]["text"].is_object());
        let call = ToolCall::new("find", r#"{"text":"a","limit":3}"#);
        assert_eq!(
            call.arguments::<Find>().unwrap(),
            Find {
                text: "a".into(),
                limit: Some(3)
            }
        );
    }

    #[test]
    fn a_call_carries_the_folder_its_session_was_opened_with() {
        let call = ToolCall::new("find", "{}");
        assert_eq!(call.folder, None);
        let call = call.in_folder(Some("/work/app".into()));
        assert_eq!(call.folder.as_deref(), Some("/work/app"));
        // An older text with no folder still reads: the member is optional.
        let read =
            crate::typed::from_json::<ToolCall>(r#"{"tool":"t","arguments":"{}","session":null}"#)
                .unwrap();
        assert_eq!(read.folder, None);
    }

    #[test]
    fn arguments_that_do_not_fit_say_which_member() {
        let why = ToolCall::new("find", r#"{"text":"a","limit":"many"}"#)
            .arguments::<Find>()
            .unwrap_err();
        assert!(why.contains("find") && why.contains("limit"), "{why}");
    }

    #[test]
    fn a_control_call_and_reply_are_typed() {
        let call = ControlCall::new("find", r#"{"text":5}"#);
        let reply = call.params::<Find>().unwrap_err();
        assert_eq!(reply.refusal, Some(Refusal::BadParams));
        assert!(reply.message.unwrap().contains("text"));
        let ok = ControlReply::ok_with(&Find {
            text: "a".into(),
            limit: None,
        });
        assert!(ok.result.unwrap().contains("\"text\""));
    }

    fn tool() -> ToolInfo {
        ToolInfo::new("mail_list", "Lists.", "{\"type\":\"object\"}")
    }

    #[test]
    fn a_service_with_a_word_for_an_id_a_server_and_tools_is_usable() {
        let mut info = ServiceInfo::new("mail", "Mail");
        assert_eq!(info.problem(), None);
        info.server = Some("canoa-mail".into());
        info.tools.push(tool());
        info.skill = Some("canoa-mail".into());
        info.skill_files.push(SkillFile::new("SKILL.md", "text"));
        assert_eq!(info.problem(), None);
    }

    #[test]
    fn a_service_that_is_no_word_or_has_tools_without_a_server_a_repeated_tool_or_a_skill_that_leaves_its_folder_is_refused()
     {
        for id in ["", "Mail", "a b", &"a".repeat(33)] {
            assert!(ServiceInfo::new(id, "T").problem().is_some(), "{id:?}");
        }
        assert!(ServiceInfo::new("a", " ").problem().is_some());
        let mut info = ServiceInfo::new("a", "A");
        info.tools.push(tool());
        assert!(info.problem().is_some_and(|why| why.contains("no server")));
        info.server = Some("a".into());
        info.tools.push(tool());
        assert!(info.problem().is_some_and(|why| why.contains("twice")));
        info.tools.pop();
        info.tools[0].input_schema = "[]".into();
        assert!(
            info.problem()
                .is_some_and(|why| why.contains("not a JSON object"))
        );
        let mut info = ServiceInfo::new("a", "A");
        info.skill = Some("s".into());
        assert!(info.problem().is_some_and(|why| why.contains("SKILL.md")));
        info.skill_files.push(SkillFile::new("../SKILL.md", ""));
        assert!(info.problem().is_some());
    }

    #[test]
    fn a_host_that_hands_no_turns_says_so_and_a_session_is_free_only_when_nothing_runs() {
        struct Bare;
        impl ServiceHost for Bare {
            fn config(&self, _: &str) -> Result<String, String> {
                Ok("{}".into())
            }
            fn set_config(&self, _: &str, _: &[&str], _: Option<&str>) -> Result<(), String> {
                Ok(())
            }
            fn secret(&self, _: &str, _: &str) -> Result<Option<String>, String> {
                Ok(None)
            }
            fn put_secret(&self, _: &str, _: &str, _: &str) -> Result<(), String> {
                Ok(())
            }
            fn forget_secrets(&self, _: &str) -> Result<(), String> {
                Ok(())
            }
            fn secrets_note(&self) -> Option<String> {
                None
            }
            fn registries(&self) -> Vec<Arc<Registry>> {
                Vec::new()
            }
            fn new_id(&self) -> Result<String, String> {
                Ok("id".into())
            }
        }
        let host = Bare;
        assert_eq!(host.session_status(None, "s").seat, Seat::Unkept);
        let turn = Turn::new("hello", "asks", vec!["a1".into()]);
        assert_eq!(
            host.start_turn(None, "s", &turn).result,
            TurnResult::Refused
        );
        assert!(host.open_session("a", "s", None).is_err());
        let mut status = SessionStatus::at(Seat::Open);
        assert!(status.free());
        for busy in [
            |s: &mut SessionStatus| s.turn_running = true,
            |s: &mut SessionStatus| s.queued = 1,
            |s: &mut SessionStatus| s.permissions = 1,
        ] {
            busy(&mut status);
            assert!(!status.free());
            status = SessionStatus::at(Seat::Open);
        }
        assert!(!SessionStatus::at(Seat::Closed).free());
        let value = crate::typed::to_json(&turn).expect("a turn is a typed value");
        assert!(value.contains("\"refs\""), "{value}");
    }

    #[test]
    fn a_registered_host_is_found_by_its_context_and_gone_with_its_registration() {
        struct None_;
        impl ServiceHost for None_ {
            fn config(&self, _: &str) -> Result<String, String> {
                Ok("{}".into())
            }
            fn set_config(&self, _: &str, _: &[&str], _: Option<&str>) -> Result<(), String> {
                Ok(())
            }
            fn secret(&self, _: &str, _: &str) -> Result<Option<String>, String> {
                Ok(None)
            }
            fn put_secret(&self, _: &str, _: &str, _: &str) -> Result<(), String> {
                Ok(())
            }
            fn forget_secrets(&self, _: &str) -> Result<(), String> {
                Ok(())
            }
            fn secrets_note(&self) -> Option<String> {
                None
            }
            fn registries(&self) -> Vec<Arc<Registry>> {
                Vec::new()
            }
            fn new_id(&self) -> Result<String, String> {
                Ok("id".into())
            }
        }
        let registration = register(Arc::new(None_));
        let context = registration.context();
        let held = host(&context).expect("registered");
        // What a host that keeps no extension tables or secrets for a service says, not an empty answer.
        assert!(held.ext_config("proxy").is_err());
        assert!(held.set_ext_config("proxy", None).is_err());
        assert!(held.ext_secret("id").is_err());
        assert!(held.put_ext_secret("id", "x").is_err());
        assert!(held.forget_ext_secret("id").is_err());
        // A host with no window to tell says so, and does not pretend it did.
        assert!(held.publish("asks/changed", "{}").is_err());
        assert!(host(&context).is_some());
        let other = register(Arc::new(None_));
        assert_ne!(other.context(), context);
        drop(registration);
        assert!(host(&context).is_none());
        assert!(host(&other.context()).is_some());
    }
}
