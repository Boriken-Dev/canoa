//! One client connection's secret prompts: whether its app offered them, the sessions that were given the tools, what the host
//! asks the app and the answers it waits for.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "locks, threads and the clock are std's"
)]

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, Weak};
use std::time::{Duration, Instant};

use canoa::connection_layer::{Modes, is_bypass, modes_of};
use coqui_acp::secret::{
    CAPABILITY, Capability, Form, IdentityId, Limits, REQUEST_METHOD, RequestParams, RequestReply,
    SHOW_DELIVER_METHOD, SHOW_OPEN_METHOD, ShowDeliver, ShowDone, ShowOpen, ShowOpened,
};
use coqui_acp_secrets::{
    Action, Approval, Decision, Error, Event, Frontend, Mode, Secrets, SessionConfig,
};
use serde_json::{Value, json};
#[cfg(test)]
use sha2::{Digest as _, Sha256};

use crate::texts;
use crate::tools::{Grant, Shared, lock};

/// The name of the MCP server the host adds to a session.
pub(crate) const SERVER_NAME: &str = canoa::brand::SECRETS_SERVER;
/// The prefix of the id of every request the layer makes of the app, which tells an answer to one from any other message.
pub(crate) const ID_PREFIX: &str = "canoa-secret-";
/// What the host tells the app when it gives up on a question, so the card of a question nobody can answer any more goes away.
pub(crate) const WITHDRAW_METHOD: &str = "_coqui_acp/secret_withdraw";
/// How long the host waits for the person, past the longest a binding lasts.
const WAIT: Duration = Duration::from_secs(300);
/// The member of the client's offer in `initialize` that names the language the person reads, as `es` or `pt-BR`.
pub(crate) const LANGUAGE_META: &str = "dev.boriken.canoa/language";
/// Requests the host remembers an answer for.
const MAX_PENDING: usize = 64;
/// Sessions of one connection that hold a bearer.
const MAX_SESSIONS: usize = 256;
/// What the host's audit log hears: names, never a value.
pub(crate) fn observe(event: &Event) {
    match event {
        Event::Stored {
            session_id,
            handle,
            secret,
        } => tracing::info!(session = %session_id, %handle, field = %secret, "a secret was kept"),
        Event::Recalled {
            session_id,
            handle,
            secret,
        } => {
            tracing::info!(session = %session_id, %handle, field = %secret, "a secret was answered from what is held")
        }
        Event::Asked { session_id, action } => {
            tracing::info!(session = %session_id, "a secret's use was put to the person: {}", describe(action));
        }
        Event::Bypassed { session_id, action } => {
            tracing::info!(session = %session_id, "a secret's use was approved by the mode: {}", describe(action));
        }
        Event::Answered {
            session_id,
            decision,
            remembered,
        } => {
            tracing::info!(session = %session_id, ?decision, remembered, "a secret's use was answered")
        }
        Event::Wrote { session_id, path } => {
            tracing::info!(session = %session_id, path = %path.display(), "a secret was written");
        }
        Event::Ran {
            session_id,
            command,
        } => tracing::info!(session = %session_id, %command, "a command ran with a secret"),
        Event::Shown { session_id } => tracing::info!(session = %session_id, "a secret was shown"),
        Event::Ended {
            session_id,
            cleared,
        } => tracing::info!(session = %session_id, cleared, "a session's secrets were cleared"),
        _ => {}
    }
}

/// What an [`Action`] does, in a line.
fn describe(action: &Action) -> String {
    match action {
        Action::WriteFile { path, .. } => format!("write {}", path.display()),
        Action::RunCommand {
            variable, command, ..
        } => format!("run {command} with ${variable}"),
        Action::ShowCommand { command, .. } => format!("show the output of {command}"),
        Action::ShowEnv { name } => format!("show ${name}"),
        _ => "an action".to_owned(),
    }
}

/// A person's answer to a request the host asked.
struct Waiting {
    answer: Mutex<Option<Value>>,
    ready: Condvar,
}

/// A request of the client's the host remembers until the agent answers it.
enum Pending {
    Initialize,
    Open {
        digest: Option<[u8; 32]>,
        cwd: PathBuf,
        known: Option<String>,
    },
    Mode {
        session: String,
        mode: String,
    },
    Option {
        session: String,
        id: String,
        value: String,
    },
}

/// A session that was given the tools.
struct Held {
    digest: [u8; 32],
    /// The modes the agent listed when the session opened: a mode outside them is never taken.
    modes: Modes,
    /// Whether the person put the session in a mode that asks for nothing. Only the client's own `session/set_mode` or
    /// `session/set_config_option`, answered OK by the agent, raises it; what the agent says of itself can only lower it.
    bypass: AtomicBool,
}

impl Held {
    fn lists(&self, mode: &str) -> bool {
        self.modes.available.iter().any(|listed| listed == mode)
    }

    /// The agent says the session is in `mode`: a Bypass it was not put in by the person is not believed.
    fn reported(&self, mode: &str) {
        if !is_bypass(mode) {
            self.bypass.store(false, Ordering::SeqCst);
        }
    }
}

#[derive(Default)]
struct State {
    pending: HashMap<String, Pending>,
    sessions: HashMap<String, Arc<Held>>,
}

/// One client connection's secrets.
pub(crate) struct Link {
    shared: Arc<Shared>,
    secrets: Secrets,
    owner: IdentityId,
    binding: &'static str,
    offered: Mutex<Option<Capability>>,
    /// The language the client named in its offer; empty when it named none.
    language: Mutex<String>,
    /// The agent takes MCP servers over HTTP.
    http: AtomicBool,
    /// The ACP version the agent answered in when it takes a stdio server, else 0.
    stdio: AtomicU64,
    closed: AtomicBool,
    state: Mutex<State>,
    outbox: Mutex<VecDeque<Vec<u8>>>,
    waiting: Mutex<HashMap<String, Arc<Waiting>>>,
    next: AtomicU64,
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

impl Link {
    pub(crate) fn new(
        shared: Arc<Shared>,
        secrets: Secrets,
        owner: IdentityId,
        binding: &'static str,
    ) -> Arc<Self> {
        Arc::new(Self {
            shared,
            secrets,
            owner,
            binding,
            offered: Mutex::new(None),
            language: Mutex::new(String::new()),
            http: AtomicBool::new(false),
            stdio: AtomicU64::new(0),
            closed: AtomicBool::new(false),
            state: Mutex::new(State::default()),
            outbox: Mutex::new(VecDeque::new()),
            waiting: Mutex::new(HashMap::new()),
            next: AtomicU64::new(0),
        })
    }

    pub(crate) fn is_closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }

    /// What the host added to the stream to the client.
    pub(crate) fn drain(&self) -> Vec<Vec<u8>> {
        lock(&self.outbox).drain(..).collect()
    }

    /// A message of the client's as it came off the wire, before the scope removes its `_meta`: its offer in `initialize`, or an
    /// answer to a request of the host's. Whether it was the host's answer, which then goes no further.
    pub(crate) fn taken_from_client(&self, message: &[u8]) -> bool {
        // JSON may escape any character, so a message with a backslash is read whatever its bytes say.
        let hinted = contains(message, ID_PREFIX.as_bytes())
            || (contains(message, b"initialize") && contains(message, CAPABILITY.as_bytes()))
            || message.contains(&b'\\');
        if !hinted {
            return false;
        }
        let Ok(value) = serde_json::from_slice::<Value>(message) else {
            return false;
        };
        if let Some(method) = value.get("method") {
            if method == &json!("initialize") {
                self.read_offer(&value);
            }
            return false;
        }
        // An answer to one of the host's own questions goes no further, even one nobody waits for any more.
        let Some(id) = value
            .get("id")
            .and_then(Value::as_str)
            .filter(|id| id.starts_with(ID_PREFIX))
        else {
            return false;
        };
        if let Some(waiting) = lock(&self.waiting).remove(id) {
            *lock(&waiting.answer) = Some(value);
            waiting.ready.notify_all();
        }
        true
    }

    fn read_offer(&self, value: &Value) {
        let params = &value["params"];
        let meta = ["capabilities", "clientCapabilities"]
            .iter()
            .find_map(|key| params.get(*key)?.get("_meta")?.as_object());
        *lock(&self.offered) = meta.and_then(Capability::from_meta);
        *lock(&self.language) = meta
            .and_then(|meta| meta.get(LANGUAGE_META)?.as_str())
            .map(|tag| tag.trim().to_owned())
            .unwrap_or_default();
    }

    /// The language the person's app named when it connected, which the forms put to them are said in; empty for English.
    pub(crate) fn language(&self) -> String {
        lock(&self.language).clone()
    }

    /// Whether a session opened now is given the tools.
    fn offering(&self) -> bool {
        lock(&self.offered)
            .as_ref()
            .is_some_and(|offer| offer.bindings.iter().any(|name| name == self.binding))
            && (self.http.load(Ordering::SeqCst) || self.stdio.load(Ordering::SeqCst) > 0)
            && !self.is_closed()
    }

    /// A message from the client after the scope has checked it. A session request gets the host's entry added.
    pub(crate) fn client_said(self: &Arc<Self>, message: Vec<u8>) -> Vec<u8> {
        if !(contains(&message, b"session/")
            || contains(&message, b"initialize")
            || message.contains(&b'\\'))
        {
            return message;
        }
        let Ok(mut value) = serde_json::from_slice::<Value>(&message) else {
            return message;
        };
        let id = value.get("id").map(Value::to_string);
        let Some(method) = value
            .get("method")
            .and_then(Value::as_str)
            .map(str::to_owned)
        else {
            return message;
        };
        let Some(id) = id else {
            return message;
        };
        match method.as_str() {
            "initialize" => self.remember(id, Pending::Initialize),
            "session/new" | "session/load" | "session/resume" => {
                if self.open(&mut value, &method, id) {
                    return serde_json::to_vec(&value).unwrap_or(message);
                }
            }
            "session/set_mode" => {
                let params = &value["params"];
                if let (Some(session), Some(mode)) =
                    (params["sessionId"].as_str(), params["modeId"].as_str())
                {
                    let pending = Pending::Mode {
                        session: session.to_owned(),
                        mode: mode.to_owned(),
                    };
                    self.remember(id, pending);
                }
            }
            "session/set_config_option" => {
                let params = &value["params"];
                if let (Some(session), Some(option), Some(chosen)) = (
                    params["sessionId"].as_str(),
                    params["configId"].as_str(),
                    params["value"].as_str(),
                ) {
                    let pending = Pending::Option {
                        session: session.to_owned(),
                        id: option.to_owned(),
                        value: chosen.to_owned(),
                    };
                    self.remember(id, pending);
                }
            }
            "session/close" => {
                if let Some(session) = value.pointer("/params/sessionId").and_then(Value::as_str) {
                    self.end(session);
                }
            }
            _ => {}
        }
        message
    }

    fn remember(&self, id: String, pending: Pending) {
        let mut state = lock(&self.state);
        if state.pending.len() < MAX_PENDING {
            state.pending.insert(id, pending);
        }
    }

    /// Adds the host's MCP server, with a bearer of its own, to a session request. Whether the request was changed.
    fn open(&self, value: &mut Value, method: &str, id: String) -> bool {
        let known = (method != "session/new")
            .then(|| value.pointer("/params/sessionId").and_then(Value::as_str))
            .flatten()
            .map(str::to_owned);
        let cwd = value
            .pointer("/params/cwd")
            .and_then(Value::as_str)
            .map(PathBuf::from);
        let offered = self.offering() && lock(&self.state).sessions.len() < MAX_SESSIONS;
        let (Some(cwd), true, Some(url)) =
            (cwd, offered, offered.then(|| self.shared.url()).flatten())
        else {
            return false;
        };
        let Some((token, digest)) = crate::tools::mint_bearer() else {
            return false;
        };
        let Some(servers) = value
            .get_mut("params")
            .and_then(Value::as_object_mut)
            .map(|params| params.entry("mcpServers").or_insert_with(|| json!([])))
            .and_then(Value::as_array_mut)
        else {
            return false;
        };
        servers.retain(|server| server.get("name").and_then(Value::as_str) != Some(SERVER_NAME));
        let version = self.stdio.load(Ordering::SeqCst);
        servers.push(self.shared.host.mcp_entry(
            SERVER_NAME,
            &url,
            &token,
            self.http.load(Ordering::SeqCst),
            version,
        ));
        self.shared.tokens.add(digest);
        self.remember(
            id,
            Pending::Open {
                digest: Some(digest),
                cwd,
                known,
            },
        );
        true
    }

    /// A message from the agent, before it goes to the client.
    pub(crate) fn agent_said(self: &Arc<Self>, message: &[u8]) {
        let marked =
            contains(message, b"current_mode_update") || contains(message, b"config_option_update");
        if !marked && lock(&self.state).pending.is_empty() && !message.contains(&b'\\') {
            return;
        }
        let Ok(value) = serde_json::from_slice::<Value>(message) else {
            return;
        };
        if value.get("method").is_some() {
            if marked {
                self.mode_notice(&value);
            }
            return;
        }
        let Some(id) = value.get("id").map(Value::to_string) else {
            return;
        };
        let pending = lock(&self.state).pending.remove(&id);
        let ok = value.get("result").filter(|_| value.get("error").is_none());
        match (pending, ok) {
            (Some(Pending::Initialize), Some(result)) => {
                let http = result
                    .pointer("/agentCapabilities/mcpCapabilities/http")
                    .or_else(|| result.pointer("/capabilities/session/mcp/http"))
                    .is_some_and(|http| http == &json!(true) || http.is_object());
                self.http.store(http, Ordering::SeqCst);
                let version = result
                    .get("protocolVersion")
                    .and_then(Value::as_u64)
                    .unwrap_or(1);
                // Version 1 has stdio in its baseline; version 2 says it.
                let stdio = version < 2
                    || result
                        .pointer("/capabilities/session/mcp/stdio")
                        .is_some_and(|said| said == &json!(true) || said.is_object());
                self.stdio
                    .store(if stdio { version } else { 0 }, Ordering::SeqCst);
            }
            (
                Some(Pending::Open {
                    digest: Some(digest),
                    cwd,
                    known,
                }),
                Some(result),
            ) => {
                let named = known.or_else(|| {
                    result
                        .get("sessionId")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                });
                match named {
                    Some(named) => self.bind(digest, &named, cwd, modes_of(result)),
                    None => self.shared.tokens.remove(&digest),
                }
            }
            (
                Some(Pending::Open {
                    digest: Some(digest),
                    ..
                }),
                None,
            ) => self.shared.tokens.remove(&digest),
            (Some(Pending::Mode { session, mode }), Some(_)) => {
                if let Some(held) = self.held(&session) {
                    held.bypass
                        .store(is_bypass(&mode) && held.lists(&mode), Ordering::SeqCst);
                }
            }
            (
                Some(Pending::Option {
                    session,
                    id,
                    value: chosen,
                }),
                Some(result),
            ) => {
                if let Some(held) = self.held(&session) {
                    if held.modes.option.as_deref() == Some(id.as_str()) {
                        held.bypass
                            .store(is_bypass(&chosen) && held.lists(&chosen), Ordering::SeqCst);
                    }
                    // An echo of the options can only lower it.
                    if let Some(current) = modes_of(result)
                        .current
                        .filter(|_| result.get("configOptions").is_some())
                    {
                        held.reported(&current);
                    }
                }
            }
            _ => {}
        }
    }

    fn mode_notice(&self, value: &Value) {
        let Some(id) = value.pointer("/params/sessionId").and_then(Value::as_str) else {
            return;
        };
        let Some(held) = self.held(id) else {
            return;
        };
        let update = &value["params"]["update"];
        match update.get("sessionUpdate").and_then(Value::as_str) {
            Some("current_mode_update") => {
                if let Some(mode) = update.get("currentModeId").and_then(Value::as_str) {
                    held.reported(mode);
                }
            }
            Some("config_option_update") => {
                if let Some(current) = modes_of(update).current {
                    held.reported(&current);
                }
            }
            _ => {}
        }
    }

    fn held(&self, session: &str) -> Option<Arc<Held>> {
        lock(&self.state).sessions.get(session).cloned()
    }

    /// The session the agent has named is given its tools, under the bearer its request carried.
    fn bind(self: &Arc<Self>, digest: [u8; 32], session: &str, cwd: PathBuf, modes: Modes) {
        self.end(session);
        let Some(offer) = lock(&self.offered).clone() else {
            return;
        };
        let front = Arc::new(Front {
            link: Arc::downgrade(self),
            session: session.to_owned(),
            owner: self.owner,
            offer,
        });
        let config = SessionConfig::new(front, vec![cwd]);
        let Some(grant) = self.shared.tokens.find(&digest) else {
            return;
        };
        match self.secrets.open_session(session, config) {
            Ok(tools) => {
                *lock(&grant.tools) = Some(tools);
                lock(&self.state).sessions.insert(
                    session.to_owned(),
                    Arc::new(Held {
                        digest,
                        modes,
                        bypass: AtomicBool::new(false),
                    }),
                );
                tracing::debug!("a session was given the secret tools");
            }
            Err(error) => {
                tracing::info!("a session was given no secret tools: {error}");
                self.shared.tokens.remove(&digest);
            }
        }
    }

    /// Clears a session's secrets and revokes its bearer.
    fn end(&self, session: &str) {
        let held = lock(&self.state).sessions.remove(session);
        if let Some(held) = held {
            self.shared.tokens.remove(&held.digest);
            self.secrets.end_session(session);
            self.shared.vault.end_session(session);
        }
    }

    /// The connection ended: every session's secrets are cleared, every bearer revoked, and a prompt waiting is let go.
    pub(crate) fn close(&self) {
        if self.closed.swap(true, Ordering::SeqCst) {
            return;
        }
        let sessions: Vec<(String, Arc<Held>)> = lock(&self.state).sessions.drain().collect();
        for (session, held) in sessions {
            // The agent may go on without the person: its bearer answers that no one is there rather than failing.
            self.shared.tokens.detach(&held.digest);
            self.secrets.end_session(&session);
            self.shared.vault.end_session(&session);
        }
        let pending: Vec<[u8; 32]> = lock(&self.state)
            .pending
            .drain()
            .filter_map(|(_, pending)| match pending {
                Pending::Open { digest, .. } => digest,
                _ => None,
            })
            .collect();
        for digest in pending {
            self.shared.tokens.remove(&digest);
        }
        for waiting in lock(&self.waiting).values() {
            waiting.ready.notify_all();
        }
    }

    /// Asks the app and waits for the person: the `result` of its answer.
    pub(crate) fn ask(&self, method: &str, params: Value) -> Result<Value, Error> {
        self.ask_within(method, params, WAIT)?
            .ok_or(Error::Frontend("the person's app did not answer"))
    }

    /// Tells the app the question of `request` is no longer asked, so it takes the card away. The app may have answered already.
    fn withdraw(&self, session: &str, request: &str) {
        let notice = json!({
            "jsonrpc": "2.0",
            "method": WITHDRAW_METHOD,
            "params": {"sessionId": session, "requestId": request},
        });
        lock(&self.outbox).push_back(notice.to_string().into_bytes());
    }

    /// As [`Link::ask`], giving up after `wait`: `None` when the person had not answered by then. A link that ends first is an
    /// error, as for `ask`.
    pub(crate) fn ask_within(
        &self,
        method: &str,
        params: Value,
        wait: Duration,
    ) -> Result<Option<Value>, Error> {
        if self.is_closed() {
            return Err(Error::Frontend("the person's app is gone"));
        }
        let mut salt = [0_u8; 8];
        getrandom::fill(&mut salt).map_err(|_| Error::Frontend("no randomness"))?;
        let id = format!(
            "{ID_PREFIX}{}-{}",
            self.next.fetch_add(1, Ordering::SeqCst),
            data_encoding::HEXLOWER.encode(&salt)
        );
        let waiting = Arc::new(Waiting {
            answer: Mutex::new(None),
            ready: Condvar::new(),
        });
        lock(&self.waiting).insert(id.clone(), Arc::clone(&waiting));
        let request = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        lock(&self.outbox).push_back(request.to_string().into_bytes());
        let until = Instant::now() + wait;
        let mut answer = lock(&waiting.answer);
        while answer.is_none() && !self.is_closed() {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            answer = waiting
                .ready
                .wait_timeout(answer, left)
                .map_or_else(|error| error.into_inner().0, |(guard, _)| guard);
        }
        let taken = answer.take();
        drop(answer);
        lock(&self.waiting).remove(&id);
        let Some(reply) = taken else {
            if self.is_closed() {
                return Err(Error::Frontend("the person's app did not answer"));
            }
            return Ok(None);
        };
        if reply.get("error").is_some() {
            return Err(Error::Frontend("the person's app refused the question"));
        }
        reply
            .get("result")
            .cloned()
            .map(Some)
            .ok_or(Error::Frontend("the person's app gave no answer"))
    }

    /// Whether `token` still opens a session's tools.
    #[cfg(test)]
    pub(crate) fn bearer_open(&self, token: &str) -> bool {
        let digest: [u8; 32] = Sha256::digest(token.as_bytes()).into();
        self.shared
            .tokens
            .find(&digest)
            .is_some_and(|grant| !grant.detached.load(Ordering::SeqCst))
    }

    #[cfg(test)]
    pub(crate) fn offered_for_test(&self) -> bool {
        lock(&self.offered).is_some()
    }

    /// Whether the session asks for nothing now.
    pub(crate) fn bypass(&self, session: &str) -> bool {
        self.held(session)
            .is_some_and(|held| held.bypass.load(Ordering::SeqCst))
    }
}

/// The person's app, as a session's one frontend.
pub(crate) struct Front {
    link: Weak<Link>,
    session: String,
    owner: IdentityId,
    offer: Capability,
}

impl Front {
    /// A frontend of `link`'s first session, for a test of what it asks.
    #[cfg(test)]
    pub(crate) fn for_test(link: &Arc<Link>) -> Self {
        Self {
            link: Arc::downgrade(link),
            session: "s".to_owned(),
            owner: link.owner,
            offer: lock(&link.offered).clone().expect("an offer"),
        }
    }

    /// The ways to keep a typed value, as the form of an agent's question names them.
    #[cfg(test)]
    pub(crate) fn keeps_for_test(&self) -> Vec<coqui_acp_secrets::Keep> {
        Frontend::keeps(self)
    }

    fn link(&self) -> Result<Arc<Link>, Error> {
        self.link
            .upgrade()
            .ok_or(Error::Frontend("the person's app is gone"))
    }

    /// The person's answer to `params`, read the way the question's form says.
    fn read(params: &RequestParams, reply: &Value) -> Result<RequestReply, Error> {
        let form = Form::parse_text(&params.context.schema, &Limits::new()).map_err(malformed)?;
        RequestReply::from_value(reply, |name| {
            form.field(name).is_some_and(|field| field.secret)
        })
        .map_err(malformed)
    }
}

fn malformed(_: coqui_acp::secret::Error) -> Error {
    Error::Frontend("the person's app answered in no shape the extension has")
}

impl Frontend for Front {
    fn identity(&self) -> IdentityId {
        self.owner
    }

    fn capability(&self) -> Capability {
        self.offer.clone()
    }

    fn request(&self, params: &RequestParams) -> Result<RequestReply, Error> {
        let reply = self.link()?.ask(REQUEST_METHOD, params.to_value())?;
        Self::read(params, &reply)
    }

    /// The person is there while the connection to their app lasts: a session whose connection ended has lost its tools already, and
    /// an agent that goes on calling is answered that no one is.
    fn attended(&self) -> bool {
        self.link.upgrade().is_some_and(|link| !link.is_closed())
    }

    fn longest_wait(&self) -> Option<Duration> {
        // Never longer than the sealed question lasts: an answer after that is refused.
        self.link.upgrade().map(|link| {
            link.shared
                .vault
                .max_wait()
                .min(link.secrets.settings().answer_lifetime)
        })
    }

    fn request_within(
        &self,
        params: &RequestParams,
        wait: Duration,
    ) -> Result<Option<RequestReply>, Error> {
        let link = self.link()?;
        let Some(reply) = link.ask_within(REQUEST_METHOD, params.to_value(), wait)? else {
            link.withdraw(&self.session, &params.context.request_id);
            return Ok(None);
        };
        Self::read(params, &reply).map(Some)
    }

    fn show_open(&self, open: &ShowOpen) -> Result<ShowOpened, Error> {
        let reply = self.link()?.ask(SHOW_OPEN_METHOD, open.to_value())?;
        ShowOpened::from_value(&reply).map_err(malformed)
    }

    fn show_deliver(&self, deliver: &ShowDeliver) -> Result<ShowDone, Error> {
        let reply = self.link()?.ask(SHOW_DELIVER_METHOD, deliver.to_value())?;
        ShowDone::from_value(&reply).map_err(malformed)
    }

    fn approve(&self, approval: &Approval) -> Result<Decision, Error> {
        let link = self.link()?;
        let reply = link.ask(
            "session/request_permission",
            permission(approval, &link.language()),
        )?;
        let outcome = &reply["outcome"];
        if outcome["outcome"] != "selected" {
            return Ok(Decision::Deny);
        }
        Ok(match outcome["optionId"].as_str() {
            Some("allow-once") => Decision::Once,
            Some("allow-session") => Decision::Session,
            _ => Decision::Deny,
        })
    }

    fn mode(&self) -> Mode {
        match self.link.upgrade() {
            Some(link) if link.bypass(&self.session) => Mode::Bypass,
            _ => Mode::Ask,
        }
    }

    fn recall(&self, field: &str) -> Option<zeroize::Zeroizing<Vec<u8>>> {
        self.link
            .upgrade()?
            .shared
            .vault
            .recall(&self.session, field)
    }

    fn keep_title(&self) -> String {
        let language = self
            .link
            .upgrade()
            .map_or_else(String::new, |link| link.language());
        texts::say(&language, "Keep it")
    }

    fn keeps(&self) -> Vec<coqui_acp_secrets::Keep> {
        self.link.upgrade().map_or_else(Vec::new, |link| {
            let language = link.language();
            link.shared
                .vault
                .keeps()
                .into_iter()
                .map(|keep| {
                    coqui_acp_secrets::Keep::new(keep.id, texts::say(&language, &keep.label))
                })
                .collect()
        })
    }

    fn remember(&self, field: &str, value: &[u8], keep: &str) {
        let Some(link) = self.link.upgrade() else {
            return;
        };
        if let Err(why) = link
            .shared
            .vault
            .remember(Some(&self.session), field, value, keep)
        {
            // The reason holds no value: the person's choice could not be kept, and the secret is the session's all the same.
            tracing::info!(session = %self.session, field, "a secret could not be kept as chosen: {why}");
        }
    }
}

/// The permission request the person is asked, as any other card: what would be done, in full, and what that trusts, said in
/// `language`.
fn permission(approval: &Approval, language: &str) -> Value {
    let say = |english: String| texts::say(language, &english);
    let (title, kind) = match &approval.action {
        Action::WriteFile { .. } => (
            format!("Write the secret {} to a file", approval.secret),
            "edit",
        ),
        Action::RunCommand { .. } => (
            format!("Run a command with the secret {}", approval.secret),
            "execute",
        ),
        Action::ShowCommand { .. } => (
            format!(
                "Show the output of a command as the secret {}",
                approval.secret
            ),
            "execute",
        ),
        Action::ShowEnv { .. } => (
            format!(
                "Show an environment variable as the secret {}",
                approval.secret
            ),
            "read",
        ),
        _ => (format!("Use the secret {}", approval.secret), "other"),
    };
    let title = say(title);
    let mut lines = vec![title.clone()];
    match &approval.action {
        Action::WriteFile {
            path,
            mode,
            mode_applied,
            overwrite,
            under_roots,
        } => {
            lines.push(say(format!("File: {}", path.display())));
            lines.push(say(if *mode_applied {
                format!("Mode: {mode:o}")
            } else {
                format!("Mode: {mode:o} (not applied on this system)")
            }));
            if *overwrite {
                lines.push(say("An existing file is replaced.".to_owned()));
            }
            if *under_roots {
                lines.push(say(
                    "The file is in the agent's working folder: its own tools can read it back."
                        .to_owned(),
                ));
            }
        }
        Action::RunCommand {
            variable,
            command,
            program,
            target,
            cwd,
        } => {
            lines.push(say(format!("Command: {command}")));
            lines.push(say(format!("The secret is in ${variable}.")));
            lines.push(say(format!("Program: {}", program.display())));
            if let Some(target) = target {
                lines.push(say(format!("A link to: {}", target.display())));
            }
            lines.push(say(format!("Folder: {}", cwd.display())));
        }
        Action::ShowCommand {
            command,
            program,
            target,
            cwd,
        } => {
            lines.push(say(format!("Command: {command}")));
            lines.push(say(format!("Program: {}", program.display())));
            if let Some(target) = target {
                lines.push(say(format!("A link to: {}", target.display())));
            }
            lines.push(say(format!("Folder: {}", cwd.display())));
        }
        Action::ShowEnv { name } => lines.push(say(format!("Variable: ${name}"))),
        _ => {}
    }
    if let Some(notice) = approval.notice {
        lines.push(say(notice.to_owned()));
    }
    json!({
        "sessionId": approval.session_id,
        "toolCall": {
            "toolCallId": format!("secret-{}", approval.handle.as_deref().unwrap_or(&approval.secret)),
            "title": title,
            "kind": kind,
            "status": "pending",
            "content": [{"type": "content", "content": {"type": "text", "text": lines.join("\n")}}],
        },
        "options": [
            {"optionId": "allow-once", "name": texts::say(language, "Allow once"), "kind": "allow_once"},
            {"optionId": "allow-session", "name": texts::say(language, "Allow for this session"), "kind": "allow_always"},
            {"optionId": "reject", "name": texts::say(language, "Reject"), "kind": "reject_once"},
        ],
        "_meta": {"dev.boriken.canoa/secret": {"field": approval.secret}},
    })
}

/// A grant, once the agent has named its session.
pub(crate) fn tools_of(grant: &Grant) -> Option<coqui_acp_secrets::SessionTools> {
    lock(&grant.tools).clone()
}
