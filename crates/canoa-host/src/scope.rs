//! What a client may send a stdio agent through this host. ACP lets `session/new` name a stdio MCP server, which the agent then
//! starts as a program on this machine with no question asked; `_meta` may carry an agent's private launch options. Neither
//! reaches the agent: the program the host was told to run is the only one a client gets started.
//!
//! The two `_meta` entries that do are rebuilt by the host: the usage extension's opt-in on `initialize` (the client's wish for
//! notifications and the host's own account id, never an account the client names; the agent's usage reports leave with that
//! account too) and the host-stamped record of who answered a permission request (`dev.boriken.canoa/answered`, written where
//! the connection enters the host by [`crate::answers::Stamped`]), which the history reads.

use alloc::borrow::{Cow, ToOwned};
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering};
use core::time::Duration;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::Instant;

use coqui_acp_api::{USAGE_CAPABILITY, USAGE_NOTIFICATION};
use coqui_transport::{Channel, Failure};
use serde_json::{Map, Value, json};

use crate::config::plain_absolute;
use crate::host_turns::{self, TURN_META};
use crate::share;
use crate::site::Sites;
use crate::telemetry::Telemetry;
use crate::usage_log::UsageLog;
use crate::usage_splice::{Client, Ends, Inference, Launch, Splice};
use crate::worktree::Worktrees;

/// JSON-RPC's code for a message that is not JSON.
const PARSE_ERROR: i64 = -32700;
/// JSON-RPC's code for JSON that is not one request, notification or response.
const INVALID_REQUEST: i64 = -32600;
/// JSON-RPC's code for parameters the receiver will not take.
const INVALID_PARAMS: i64 = -32602;
/// How long a refusal may wait on a peer that is not taking messages.
const REPLY_LIMIT: Duration = Duration::from_secs(30);
const REPLY_POLL: Duration = Duration::from_millis(10);

/// The rule for one entry's clients.
#[derive(Clone, Debug, Default)]
pub(crate) struct Scope {
    roots: Vec<PathBuf>,
    /// The host's id for the account this entry's agent runs on, which it tells the agent and puts on every usage report.
    account: Option<String>,
    /// What the entry's failed turns have shown of its limits, for an agent that reports none; shared by its connections.
    usage: Arc<Inference>,
    /// The Documents folder a webpage session's scratch folder is made in; `None` asks the system.
    documents: Option<PathBuf>,
    /// The host's usage log and the harness this entry runs, which its connections record the agent's spend in.
    log: Option<(Arc<UsageLog>, String)>,
    /// The harness this entry runs, which its connections tell the host's telemetry.
    harness: Option<String>,
    /// The telemetry of the host this entry is served by.
    telemetry: Option<Arc<Telemetry>>,
    /// The session a delegated task's connection was started from.
    parent: Option<String>,
    /// Who hears each turn of this entry's sessions end.
    ends: Option<Arc<dyn Ends>>,
    /// The name of the entry in canoa.cfg, which those who hear a turn end are told it under.
    entry: Option<String>,
    /// The policy the entry's clients' requests are judged by; the process's own when none is set.
    policy: Option<Arc<canoa::policy::Policy>>,
    /// The session services, which a web page sent with a prompt is told to as something its session was exposed to.
    services: Option<Arc<crate::services::Services>>,
    /// Which sessions one connection may open, by whether it is a website's.
    openings: Option<crate::site::Openings>,
}

/// A request that has the parameters of a prompt.
#[derive(serde::Deserialize)]
struct PromptRequest {
    method: String,
    params: PromptSent,
}

/// What a `session/prompt` carries that tells where its content came from: the session and each block's address.
#[derive(serde::Deserialize)]
struct PromptSent {
    #[serde(rename = "sessionId")]
    session: String,
    #[serde(default)]
    prompt: Vec<PromptBlock>,
}

/// One block of a prompt: a link names its address, an embedded resource its own.
#[derive(serde::Deserialize)]
struct PromptBlock {
    #[serde(rename = "type", default)]
    kind: String,
    uri: Option<String>,
    resource: Option<EmbeddedResource>,
}

#[derive(serde::Deserialize)]
struct EmbeddedResource {
    uri: Option<String>,
}

/// The origins of the web pages `prompt` links or embeds, each as the mark `page:ORIGIN`, once each.
fn page_marks(prompt: &[PromptBlock]) -> Vec<String> {
    let mut marks: Vec<String> = Vec::new();
    for block in prompt {
        let uri = match block.kind.as_str() {
            "resource_link" => block.uri.as_deref(),
            "resource" => block.resource.as_ref().and_then(|each| each.uri.as_deref()),
            _ => None,
        };
        let Some(url) = uri
            .and_then(|uri| url::Url::parse(uri).ok())
            .filter(|url| matches!(url.scheme(), "http" | "https") && url.host().is_some())
        else {
            continue;
        };
        let mark = alloc::format!("page:{}", url.origin().ascii_serialization());
        if !marks.contains(&mark) {
            marks.push(mark);
        }
    }
    marks
}

/// What becomes of one message from the client.
#[derive(Debug, PartialEq)]
pub(crate) enum Verdict {
    /// Passes, as this serialization of what was parsed.
    Forward(Vec<u8>),
    /// Stops here, answered with this when it was a request.
    Refuse(Option<Vec<u8>>),
}

impl Scope {
    /// The directories this scope confines a client to; none leaves it unconfined.
    pub(crate) fn roots(&self) -> &[PathBuf] {
        &self.roots
    }

    pub(crate) fn new(roots: Vec<PathBuf>) -> Self {
        Self {
            roots,
            account: None,
            policy: None,
            usage: Arc::new(Inference::default()),
            documents: None,
            log: None,
            harness: None,
            telemetry: None,
            parent: None,
            ends: None,
            entry: None,
            services: None,
            openings: None,
        }
    }

    /// This scope for one connection, whose sessions `openings` judges.
    #[must_use]
    pub(crate) fn opening(mut self, openings: crate::site::Openings) -> Self {
        self.openings = Some(openings);
        self
    }

    /// This scope's connections telling `services` which sessions had a web page sent with a prompt.
    #[must_use]
    pub(crate) fn exposing(mut self, services: Arc<crate::services::Services>) -> Self {
        self.services = Some(services);
        self
    }

    /// Tells the services that the session of a `session/prompt` was sent a web page, when it was.
    fn note_pages(&self, message: &Value) {
        let Some(services) = &self.services else {
            return;
        };
        let Ok(request) = <PromptRequest as serde::Deserialize>::deserialize(message) else {
            return;
        };
        if request.method == "session/prompt" {
            services.expose(&request.params.session, &page_marks(&request.params.prompt));
        }
    }

    /// The host's id for the account this scope's agent runs on, when it names one.
    pub(crate) fn account_id(&self) -> Option<&str> {
        self.account.as_deref()
    }

    /// This scope for a task started from the session `parent`: the spend its connections record names it.
    #[must_use]
    pub(crate) fn child_of(&self, parent: Option<String>) -> Self {
        Self {
            parent,
            ..self.clone()
        }
    }

    /// This scope's connections recording the spend their agent reports in `log`, as `harness`; with none, they record nothing.
    #[must_use]
    pub(crate) fn usage_log(mut self, log: Option<Arc<UsageLog>>, harness: &str) -> Self {
        self.log = log.map(|log| (log, harness.to_owned()));
        self.harness = Some(harness.to_owned());
        self
    }

    /// This scope's connections telling `ends` of each turn that ends.
    #[must_use]
    pub(crate) fn watching(mut self, ends: Arc<dyn Ends>) -> Self {
        self.ends = Some(ends);
        self
    }

    /// This scope's connections telling `telemetry` what they do.
    #[must_use]
    pub(crate) fn telemetry(mut self, telemetry: Arc<Telemetry>) -> Self {
        self.telemetry = Some(telemetry);
        self
    }

    /// This scope reading failed turns of an agent that reports no usage with `phrases`: `None` for coqui-acp's defaults, a
    /// list instead of them, an empty one not at all.
    #[must_use]
    pub(crate) fn limit_phrases(mut self, phrases: Option<Vec<String>>) -> Self {
        self.usage = Arc::new(Inference::new(phrases));
        self
    }

    /// This scope having its agent's quota read too, as `command` runs it.
    #[must_use]
    pub(crate) fn quota(mut self, command: Launch) -> Self {
        self.usage = Arc::new(Inference::new(self.usage.phrases()).with_reader(command));
        self
    }

    /// This scope making webpage sessions' folders in `documents`, rather than the system's Documents folder.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn documents(mut self, documents: PathBuf) -> Self {
        self.documents = Some(documents);
        self
    }

    /// One connection's webpage sessions.
    pub(crate) fn sites(&self) -> Sites {
        Sites::new(self.documents.clone()).opening(self.openings.clone())
    }

    /// One connection's share in the entry's inferred usage.
    pub(crate) fn splice(&self) -> Splice {
        let splice = Splice::new(Arc::clone(&self.usage), self.account.clone());
        let splice = match (&self.harness, &self.telemetry) {
            (Some(harness), Some(telemetry)) => splice.reporting_to(telemetry, harness),
            _ => splice,
        };
        // A session with no profile of its own runs on the host's own sources.
        let own = Some(crate::profile::hosted::LOCAL_PROFILE.to_owned());
        match &self.log {
            Some((log, harness)) => splice
                .recording(Arc::clone(log), harness.clone())
                .child_of(self.parent.clone())
                .profile(own)
                .watching(self.ends.clone(), self.entry.clone().unwrap_or_default()),
            None => splice.profile(own),
        }
    }

    /// This scope serving the entry `entry` of canoa.cfg.
    #[must_use]
    pub(crate) fn entry(mut self, entry: String) -> Self {
        self.entry = Some(entry);
        self
    }

    /// This scope judging what a client names (an MCP server's address) by `policy`.
    #[must_use]
    pub(crate) fn policy(mut self, policy: Arc<canoa::policy::Policy>) -> Self {
        self.policy = Some(policy);
        self
    }

    /// This scope with `account` as the id usage is reported under.
    #[must_use]
    pub(crate) fn account(mut self, account: String) -> Self {
        self.account = Some(account);
        self
    }

    /// Parses `message` and decides. What passes is the host's own serialization, so a parser that read duplicate keys
    /// differently cannot see something else than was checked.
    pub(crate) fn check(&self, message: &[u8]) -> Verdict {
        let Ok(mut value) = serde_json::from_slice::<Value>(message) else {
            return Verdict::Refuse(Some(error(&Value::Null, PARSE_ERROR, "not JSON")));
        };
        let Some(object) = value.as_object_mut() else {
            return Verdict::Refuse(Some(error(
                &Value::Null,
                INVALID_REQUEST,
                "one JSON-RPC object per message",
            )));
        };
        let notify = asks_usage_notices(object);
        let answered = permission_answer_record(object);
        strip_meta(object);
        self.tell_usage(object, notify);
        if let Some(record) = answered {
            keep_answer_record(object, &record);
        }
        let id = object.get("id").cloned();
        let is_request = object.contains_key("method") && id.is_some();
        if Worktrees::is_request(message) {
            return Verdict::Refuse(is_request.then(|| {
                error(
                    id.as_ref().unwrap_or(&Value::Null),
                    INVALID_REQUEST,
                    "a worktree request comes first on a connection, before the agent starts",
                )
            }));
        }
        // ACP's parameters are always an object. A list would fill a request's fields in order, past every check below.
        let checked = match object.get_mut("params") {
            None => Ok(()),
            Some(Value::Object(params)) => self.check_params(params),
            Some(_) => Err(Cow::Borrowed("params must be an object")),
        };
        if let Err(why) = checked {
            return Verdict::Refuse(
                is_request
                    .then(|| error(id.as_ref().unwrap_or(&Value::Null), INVALID_PARAMS, &why)),
            );
        }
        self.note_pages(&value);
        match serde_json::to_vec(&value) {
            Ok(bytes) => Verdict::Forward(bytes),
            Err(_) => Verdict::Refuse(None),
        }
    }

    /// Puts the usage extension's opt-in back on an `initialize` that `strip_meta` cleared: the account only the host names,
    /// and notices, which the host asks for whenever it keeps a usage log (it hides them from a client that did not ask) and
    /// otherwise passes on as the client wished.
    fn tell_usage(&self, object: &mut Map<String, Value>, notify: bool) {
        let notify = notify || (self.log.is_some() && self.account.is_some());
        if object.get("method").and_then(Value::as_str) != Some("initialize")
            || !(notify || self.account.is_some())
        {
            return;
        }
        let Some(Value::Object(params)) = object.get_mut("params") else {
            return;
        };
        let key = if params.get("protocolVersion").and_then(Value::as_u64) >= Some(2) {
            "capabilities"
        } else {
            "clientCapabilities"
        };
        let capabilities = params.entry(key).or_insert_with(|| json!({}));
        let Some(capabilities) = capabilities.as_object_mut() else {
            return;
        };
        let mut opt_in = Map::new();
        opt_in.insert("notify".to_owned(), Value::Bool(notify));
        if let Some(account) = &self.account {
            opt_in.insert("account".to_owned(), Value::String(account.clone()));
        }
        capabilities.insert("_meta".to_owned(), json!({ USAGE_CAPABILITY: opt_in }));
    }

    /// A screened message of the agent's with the mark of the host's turn put back on the words the host's record names, as a
    /// replayed history needs: the agent keeps the words and never had the mark.
    pub(crate) fn remark<'a>(&self, message: &'a [u8]) -> Cow<'a, [u8]> {
        match (&self.services, &self.entry) {
            (Some(services), Some(entry)) => host_turns::remark(services.db(), entry, message),
            _ => Cow::Borrowed(message),
        }
    }

    /// An agent's message to the client with the host's account on the usage report it carries, whatever account the agent
    /// named: the notification's report, and the answer to `_coqui_acp/usage`, which is the object that has a `supported`
    /// and a `buckets`. Anything else, and every message when this scope names no account, passes as it came.
    pub(crate) fn stamp<'a>(&self, message: &'a [u8]) -> Cow<'a, [u8]> {
        let Some(account) = &self.account else {
            return Cow::Borrowed(message);
        };
        // A cheap look first: most of an agent's messages are streamed text.
        if !contains(message, b"supported") && !contains(message, USAGE_NOTIFICATION.as_bytes()) {
            return Cow::Borrowed(message);
        }
        let Ok(mut value) = serde_json::from_slice::<Value>(message) else {
            return Cow::Borrowed(message);
        };
        let report = if value.get("method").and_then(Value::as_str) == Some(USAGE_NOTIFICATION) {
            value.pointer_mut("/params/report")
        } else if value.get("method").is_none() {
            value.get_mut("result")
        } else {
            None
        };
        let Some(report) = report.and_then(Value::as_object_mut) else {
            return Cow::Borrowed(message);
        };
        if !(report.get("supported").is_some_and(Value::is_boolean)
            && report.get("buckets").is_some_and(Value::is_array))
        {
            return Cow::Borrowed(message);
        }
        report.insert("account".to_owned(), Value::String(account.clone()));
        serde_json::to_vec(&value).map_or(Cow::Borrowed(message), Cow::Owned)
    }

    fn check_params(&self, params: &mut Map<String, Value>) -> Result<(), Cow<'static, str>> {
        if let Some(servers) = params.get("mcpServers") {
            let servers = servers.as_array().ok_or("mcpServers is not a list")?;
            let policy = self.policy.clone().unwrap_or_else(canoa::policy::current);
            for server in servers {
                check_server(server, &policy)?;
            }
        }
        if let Some(cwd) = params.get_mut("cwd") {
            self.check_directory(cwd)?;
        }
        if let Some(more) = params.get_mut("additionalDirectories") {
            for directory in more
                .as_array_mut()
                .ok_or("additionalDirectories is not a list")?
            {
                self.check_directory(directory)?;
            }
        }
        Ok(())
    }

    /// A directory the client names: in no device namespace, and under the roots when there are any. It is compared with
    /// them, and handed to the agent, in its plain form (`\\?\UNC\server\share` as `\\server\share`).
    fn check_directory(&self, directory: &mut Value) -> Result<(), &'static str> {
        let Some(text) = directory.as_str() else {
            return if self.roots.is_empty() {
                Ok(())
            } else {
                Err("a directory is not text")
            };
        };
        let path = share::plain(Path::new(text));
        if share::is_device(&path) {
            return Err("a device path is not a directory");
        }
        if !self.roots.is_empty()
            && (!plain_absolute(&path)
                || self
                    .roots
                    .iter()
                    .all(|root| !path.starts_with(share::plain(root))))
        {
            return Err("this host serves this agent only under its working roots");
        }
        if let Cow::Owned(plain) = path {
            *directory = Value::String(plain.to_string_lossy().into_owned());
        }
        Ok(())
    }
}

/// An MCP server the agent would reach over the network, which starts nothing here. One with a command, or of any type
/// but these, is refused whole; an `http` or `sse` one may be at any http or https address.
fn check_server(server: &Value, policy: &canoa::policy::Policy) -> Result<(), Cow<'static, str>> {
    const STDIO: &str = "a stdio MCP server would start a program on this machine, which this host does not do for a client";
    let server = server.as_object().ok_or("an MCP server is not an object")?;
    if server.contains_key("command") {
        return Err(Cow::Borrowed(STDIO));
    }
    match server.get("type").and_then(Value::as_str) {
        Some("http" | "sse") => {
            let url = server.get("url").and_then(Value::as_str).unwrap_or("");
            let parsed = url::Url::parse(url)
                .ok()
                .filter(|url| matches!(url.scheme(), "http" | "https") && url.host().is_some())
                .ok_or("an http or sse MCP server is an http or https address")?;
            // The client's choice of address is judged by the policy: by the shipped one plain http beyond this computer is told
            // of, and what a rule refuses is refused whole.
            for verdict in policy.judge_plain_http("a client's MCP server", parsed.as_str()) {
                match verdict {
                    canoa::policy::Verdict::Refused(why) => return Err(Cow::Owned(why)),
                    canoa::policy::Verdict::Reported(note) => tracing::info!("non-default: {note}"),
                    _ => {}
                }
            }
            Ok(())
        }
        Some("acp") => Ok(()),
        _ => Err(Cow::Borrowed(STDIO)),
    }
}

/// Whether an `initialize` asks for usage notifications in its usage opt-in, which is in the `_meta` the host removes.
fn asks_usage_notices(object: &Map<String, Value>) -> bool {
    object.get("method").and_then(Value::as_str) == Some("initialize")
        && ["clientCapabilities", "capabilities"].iter().any(|key| {
            object
                .get("params")
                .and_then(|params| params.get(*key))
                .and_then(|capabilities| {
                    capabilities
                        .get("_meta")?
                        .get(USAGE_CAPABILITY)?
                        .get("notify")
                })
                == Some(&Value::Bool(true))
        })
}

/// The host-stamped record carried by a permission response, which [`strip_meta`] otherwise removes.
fn permission_answer_record(object: &Map<String, Value>) -> Option<crate::answers::Answered> {
    if object.contains_key("method") || !object.contains_key("id") {
        return None;
    }
    let Some(Value::Object(result)) = object.get("result") else {
        return None;
    };
    if !matches!(result.get("outcome"), Some(Value::Object(_))) {
        return None;
    }
    crate::answers::recorded(result.get("_meta"))
}

/// Puts `record` back on the permission response `object` after [`strip_meta`] cleared it.
fn keep_answer_record(object: &mut Map<String, Value>, record: &crate::answers::Answered) {
    let Some(Value::Object(result)) = object.get_mut("result") else {
        return;
    };
    if let Some(meta) = crate::answers::line_meta(record) {
        result.insert("_meta".to_owned(), meta);
    }
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

/// Removes `_meta` at every depth: an agent may give it private meaning, such as options for how it starts a program.
fn strip_meta(object: &mut Map<String, Value>) {
    object.remove("_meta");
    for value in object.values_mut() {
        strip_value(value);
    }
}

fn strip_value(value: &mut Value) {
    match value {
        Value::Object(object) => strip_meta(object),
        Value::Array(items) => items.iter_mut().for_each(strip_value),
        _ => {}
    }
}

pub(crate) fn error(id: &Value, code: i64, message: &str) -> Vec<u8> {
    let reply = json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}});
    serde_json::to_vec(&reply).unwrap_or_default()
}

/// A channel whose incoming messages pass [`Scope::check`]. A refused request is answered on the channel and never reaches
/// the agent.
pub(crate) struct Scoped<'a, C: Channel + ?Sized> {
    inner: &'a C,
    scope: &'a Scope,
    splice: Splice,
    sites: Sites,
    /// An unreadable line has been logged.
    noted: AtomicBool,
    /// The line `canoa launch` reads before the client's first message, when the agent is started through it.
    launch: Mutex<Option<Vec<u8>>>,
}

impl<'a, C: Channel + ?Sized> Scoped<'a, C> {
    /// The agent is started through `canoa launch`, which reads `line` first: the environment it is given.
    #[must_use]
    pub(crate) fn launching(self, line: Vec<u8>) -> Self {
        *self.launch.lock().unwrap_or_else(PoisonError::into_inner) = Some(line);
        self
    }

    /// This channel serves the agent running as process `pid`.
    #[must_use]
    pub(crate) fn agent(mut self, pid: u32) -> Self {
        self.splice = self.splice.agent(pid);
        self
    }

    pub(crate) fn new(inner: &'a C, scope: &'a Scope) -> Self {
        Self {
            inner,
            scope,
            splice: scope.splice(),
            sites: scope.sites(),
            noted: AtomicBool::new(false),
            launch: Mutex::new(None),
        }
    }

    fn reply(&self, message: &[u8]) -> Result<(), Failure> {
        let until = Instant::now() + REPLY_LIMIT;
        loop {
            match self.inner.send(message) {
                Err(Failure::NoProgress) if Instant::now() < until => thread::sleep(REPLY_POLL),
                other => return other,
            }
        }
    }
}

thread_local! {
    /// Whether this thread is sending what the host itself says to its client.
    static HOST_OWN: core::cell::Cell<bool> = const { core::cell::Cell::new(false) };
}

/// Runs `send`, which puts a message of the host's own on the client's stream: the one filter below lets it pass, which no
/// message of an agent's can ask for.
pub(crate) fn host_own<T>(send: impl FnOnce() -> T) -> T {
    // Restored on a panic too: a send that unwinds is caught further up, and the thread goes on.
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            HOST_OWN.with(|own| own.set(self.0));
        }
    }
    let _restore = Restore(HOST_OWN.with(|own| own.replace(true)));
    send()
}

/// Why an agent's line is not passed to the client.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Dropped {
    /// This host's JSON reader cannot read it even after a lone surrogate escape is repaired (nesting past the reader's depth, a
    /// number out of range, bytes that are no text), though a more lenient one in the client might: what cannot be checked is not
    /// passed on.
    Unreadable,
    /// Its method is one of the host's own.
    HostOnly,
}

/// What becomes of an agent's line.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Screened {
    /// It passes: as it is, or as this, the host's own serialization of what it read after repairing and stripping.
    Pass(Option<Vec<u8>>),
    /// It is dropped; when it was an answer to the client's request, this answers that request with an error so the client does
    /// not wait for ever.
    Drop(Dropped, Option<Vec<u8>>),
}

/// The `_meta` key whose value only the host writes in an agent's answers: the report of the profile it applied. An agent that
/// reports a profile itself would have the app act on it as the host's, so the agent's own is removed wherever it sits.
const REPORT_META: &str = crate::profile::hosted::PROFILE_META;

/// Rewrites every lone surrogate escape (`\uD800` to `\uDFFF` not paired with its other half) to U+FFFD, as a lenient reader of text
/// does, and says whether it changed any. An escaped backslash is not the start of an escape.
fn repair_surrogates(message: &[u8]) -> Option<Vec<u8>> {
    let hex = |at: usize| -> Option<u32> {
        let digits = message.get(at..at + 4)?;
        u32::from_str_radix(core::str::from_utf8(digits).ok()?, 16).ok()
    };
    let mut out = Vec::with_capacity(message.len());
    let mut changed = false;
    let mut at = 0;
    while at < message.len() {
        if message[at] != b'\\' {
            out.push(message[at]);
            at += 1;
            continue;
        }
        match message.get(at + 1) {
            Some(b'u') => {
                let unit = hex(at + 2);
                let low = |from: usize| {
                    message.get(from..from + 2) == Some(b"\\u".as_slice())
                        && hex(from + 2).is_some_and(|next| (0xDC00..0xE000).contains(&next))
                };
                match unit {
                    Some(0xD800..=0xDBFF) if low(at + 6) => {
                        out.extend_from_slice(&message[at..at + 12]);
                        at += 12;
                    }
                    Some(0xD800..=0xDFFF) => {
                        out.extend_from_slice(b"\\ufffd");
                        changed = true;
                        at += 6;
                    }
                    _ => {
                        out.extend_from_slice(&message[at..(at + 2).min(message.len())]);
                        at += 2;
                    }
                }
            }
            Some(_) => {
                out.extend_from_slice(&message[at..at + 2]);
                at += 2;
            }
            None => {
                out.push(b'\\');
                at += 1;
            }
        }
    }
    changed.then_some(out)
}

/// The `id` of a top-level answer (a line with no `method`) that cannot be parsed, found by reading its top level alone: a number or
/// a plain string. `None` for anything else, for a request or notification, and for a line whose top level cannot be told.
fn answered_id(message: &[u8]) -> Option<Value> {
    let (mut depth, mut at, mut found) = (0_usize, 0_usize, None);
    while at < message.len() {
        match message[at] {
            b'{' | b'[' => depth += 1,
            b'}' | b']' => depth = depth.saturating_sub(1),
            b'"' => {
                let start = at + 1;
                at += 1;
                while at < message.len() && message[at] != b'"' {
                    at += if message[at] == b'\\' { 2 } else { 1 };
                }
                let key = message.get(start..at.min(message.len()))?;
                let after = message.get(at + 1..)?;
                let after = after.iter().position(|byte| !byte.is_ascii_whitespace())?;
                if depth == 1 && message.get(at + 1 + after) == Some(&b':') {
                    if key == b"method" {
                        return None;
                    }
                    if key == b"id" {
                        let value = message.get(at + 2 + after..)?;
                        let value = value
                            .iter()
                            .position(|byte| !byte.is_ascii_whitespace())
                            .map(|n| &value[n..])?;
                        let end = if value.first() == Some(&b'"') {
                            1 + value[1..].iter().position(|byte| *byte == b'"')? + 1
                        } else {
                            value
                                .iter()
                                .position(|byte| !(byte.is_ascii_digit() || *byte == b'-'))
                                .unwrap_or(value.len())
                        };
                        found = serde_json::from_slice::<Value>(&value[..end])
                            .ok()
                            .filter(|id| id.is_string() || id.is_number());
                    }
                }
            }
            _ => {}
        }
        at += 1;
    }
    found
}

/// Removes `keys` from every `_meta` at every depth, and says whether any was there.
fn strip_keys(value: &mut Value, keys: &[&str]) -> bool {
    match value {
        Value::Object(map) => {
            let mut changed = false;
            if let Some(Value::Object(meta)) = map.get_mut("_meta") {
                for key in keys {
                    changed |= meta.remove(*key).is_some();
                }
            }
            for child in map.values_mut() {
                changed |= strip_keys(child, keys);
            }
            changed
        }
        Value::Array(items) => items
            .iter_mut()
            .fold(false, |changed, item| strip_keys(item, keys) | changed),
        _ => false,
    }
}

/// Removes the mark of a turn of the host's from a client's message: only the host says a turn is its own.
pub(crate) fn unmark(message: &mut Value) {
    strip_keys(message, &[TURN_META]);
}

/// An agent's line without the mark of a turn of the host's, for what keeps the line as it came.
// typed-boundary: free-form any ACP line of an agent's, of which one key is removed
pub(crate) fn unmarked(message: &[u8]) -> Cow<'_, [u8]> {
    // A key spelled with an escape has a backslash.
    if !contains(message, TURN_META.as_bytes()) && !message.contains(&b'\\') {
        return Cow::Borrowed(message);
    }
    let Ok(mut value) = serde_json::from_slice::<Value>(message) else {
        return Cow::Borrowed(message);
    };
    if !strip_keys(&mut value, &[TURN_META]) {
        return Cow::Borrowed(message);
    }
    serde_json::to_vec(&value).map_or(Cow::Borrowed(message), Cow::Owned)
}

/// Screens an agent's `message` before it goes to the client.
///
/// A lone surrogate escape is repaired to U+FFFD, as an agent that cuts a string in the middle of a pair writes it. What this host's
/// reader still cannot read is dropped, and so is a request or notification of the host's own: one whose method starts with
/// `_canoa/`, is one of the secret extension's (`_coqui_acp/secret_`) or says who answered a permission request. The method is
/// the parsed one after the repair, so an escape (`\/`, `\u005f`) spells nothing the bytes do not. The host asks its client those, so one an agent sends is never passed on, or the
/// client could be made to show the host's questions, or a value in the host's name, for it. The agent's own report of a profile
/// (`REPORT_META`) and its own mark of a turn of the host's (`TURN_META`) are removed wherever they sit, since the app acts on both
/// as the host's.
pub(crate) fn screen(message: &[u8]) -> Screened {
    // What the host itself is sending is its own to say.
    if HOST_OWN.with(core::cell::Cell::get) {
        return Screened::Pass(None);
    }
    let mut repaired = None;
    let parsed = serde_json::from_slice::<Value>(message).or_else(|_| {
        let fixed = repair_surrogates(message).ok_or(())?;
        let value = serde_json::from_slice::<Value>(&fixed).map_err(|_| ())?;
        repaired = Some(fixed);
        Ok::<Value, ()>(value)
    });
    let Ok(mut value) = parsed else {
        let answer = answered_id(message).map(|id| {
            json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32603,
                "message": "the agent's answer could not be read by the host"}})
            .to_string()
            .into_bytes()
        });
        return Screened::Drop(Dropped::Unreadable, answer);
    };
    if value
        .get("method")
        .and_then(Value::as_str)
        .is_some_and(|method| {
            method.starts_with("_canoa/")
                || method.starts_with("_coqui_acp/secret_")
                || method == crate::answers::NOTICE
        })
    {
        return Screened::Drop(Dropped::HostOnly, None);
    }
    let hinted = contains(message, REPORT_META.as_bytes())
        || contains(message, TURN_META.as_bytes())
        || message.contains(&b'\\');
    if hinted && strip_keys(&mut value, &[REPORT_META, TURN_META]) {
        return Screened::Pass(serde_json::to_vec(&value).ok());
    }
    Screened::Pass(repaired)
}

/// Whether an agent's `message` is dropped, and why.
pub(crate) fn dropped(message: &[u8]) -> Option<Dropped> {
    match screen(message) {
        Screened::Drop(why, _) => Some(why),
        Screened::Pass(_) => None,
    }
}

/// Whether an agent's `message` is dropped.
#[allow(dead_code, reason = "the one question callers outside this file ask")]
pub(crate) fn is_host_only(message: &[u8]) -> bool {
    dropped(message).is_some()
}

/// Says in the log, once for a connection and without the line, that an unreadable line was dropped.
pub(crate) fn note_dropped(why: Dropped, noted: &AtomicBool) {
    match why {
        Dropped::HostOnly => {
            tracing::info!("an agent's request in the host's own namespace was dropped");
        }
        Dropped::Unreadable => {
            if !noted.swap(true, Ordering::SeqCst) {
                tracing::warn!("an agent's line this host cannot read was dropped");
            }
        }
    }
}

/// A channel whose outgoing messages, the agent's, are screened and nothing else changed: for an entry with no scope of its own (a
/// provider), whose process speaks the same lines to the client as any agent does.
pub(crate) struct Screening<'a, C: Channel + ?Sized> {
    inner: &'a C,
    noted: AtomicBool,
}

impl<'a, C: Channel + ?Sized> Screening<'a, C> {
    pub(crate) fn new(inner: &'a C) -> Self {
        Self {
            inner,
            noted: AtomicBool::new(false),
        }
    }
}

impl<C: Channel + ?Sized> Channel for Screening<'_, C> {
    fn send(&self, message: &[u8]) -> Result<(), Failure> {
        match screen(message) {
            Screened::Drop(why, answer) => {
                note_dropped(why, &self.noted);
                answer.map_or(Ok(()), |answer| self.inner.send(&answer))
            }
            Screened::Pass(Some(changed)) => self.inner.send(&changed),
            Screened::Pass(None) => self.inner.send(message),
        }
    }

    fn receive(&self, timeout: Option<Duration>) -> Result<Option<Vec<u8>>, Failure> {
        self.inner.receive(timeout)
    }

    fn close(&self) {
        self.inner.close();
    }

    fn set_max_message(&self, bytes: usize) {
        self.inner.set_max_message(bytes);
    }
}

impl<C: Channel + ?Sized> Channel for Scoped<'_, C> {
    fn send(&self, message: &[u8]) -> Result<(), Failure> {
        let screened;
        let message = match screen(message) {
            Screened::Drop(why, answer) => {
                note_dropped(why, &self.noted);
                // A client waiting for this answer is told it will not come.
                return answer.map_or(Ok(()), |answer| self.inner.send(&answer));
            }
            Screened::Pass(Some(changed)) => {
                screened = changed;
                &screened[..]
            }
            Screened::Pass(None) => message,
        };
        let message = &*self.scope.remark(message);
        self.splice.relay(message, |sent| {
            self.inner
                .send(&self.sites.annotate(&self.scope.stamp(sent)))
        })
    }

    /// A refused message reads as a timeout, after which the channel is still usable, so a caller polling for its own
    /// reasons is never held by a peer that only sends what is refused.
    fn receive(&self, timeout: Option<Duration>) -> Result<Option<Vec<u8>>, Failure> {
        let line = self
            .launch
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if line.is_some() {
            return Ok(line);
        }
        self.splice
            .tick(|sent| self.inner.send(&self.scope.stamp(sent)));
        let Some(message) = self.inner.receive(timeout)? else {
            return Ok(None);
        };
        match self.sites.check(self.scope, &message) {
            Verdict::Forward(bytes) => match self.splice.read_client_as(&bytes, &message) {
                Client::Answer(answer) => {
                    self.reply(&answer)?;
                    Err(Failure::Timeout)
                }
                Client::Held => Err(Failure::Timeout),
                Client::Stop(answers) => {
                    for answer in &answers {
                        self.reply(answer)?;
                    }
                    Err(Failure::Timeout)
                }
                Client::Warn(notice) => {
                    self.reply(&notice)?;
                    Ok(Some(bytes))
                }
                Client::Forward => Ok(Some(bytes)),
            },
            Verdict::Refuse(answer) => {
                if let Some(answer) = answer {
                    self.reply(&answer)?;
                }
                tracing::info!("a message was refused: {}", refusal_kind(&message));
                Err(Failure::Timeout)
            }
        }
    }

    fn close(&self) {
        self.inner.close();
    }

    fn set_max_message(&self, bytes: usize) {
        self.inner.set_max_message(bytes);
    }
}

/// The method of a refused message, if it named a short one, for the log. Nothing else of a client's is logged.
fn refusal_kind(message: &[u8]) -> String {
    serde_json::from_slice::<Value>(message)
        .ok()
        .and_then(|value| value.get("method")?.as_str().map(ToOwned::to_owned))
        .filter(|method| method.len() <= 64 && method.bytes().all(|byte| byte.is_ascii_graphic()))
        .unwrap_or_else(|| "a message".to_owned())
}

#[cfg(test)]
mod tests;
