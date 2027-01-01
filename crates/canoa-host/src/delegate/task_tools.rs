//! The tools a run's agent reports, asks and attaches through: the MCP server `canoa-task`, on a loopback server of the runner's
//! own, one bearer for each task. `report` is a working status of the task, `ask` puts it in `INPUT_REQUIRED` until its holder
//! answers (the answer is the tool's result), and `attach` adds an artifact: a file inside the task's folder, or text. What the
//! agent says through them is data: it reaches the holder's terminal escaped, and `ask`'s answer is never recorded.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "files, locks and the clock are std's"
)]

use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use canoa::connection_layer::McpTaken;
use coqui_a2a::model::{Artifact, Message, Part, Role};
use coqui_acp_api::guatiao::{FromValue, Schema};
use coqui_acp_api::mcp::{ToolCall, ToolInfo, ToolList, ToolResult};
use serde::Deserialize as _;
use serde_json::{Map, Value};

use super::child::{Arrival, Asked, AskedKind, Child};
use super::{Engine, Session, Waiting, lock};
use crate::config::RunLimits;
use crate::loopback::{self, Answer, Caller, Listener, MAX_HEAD, Reply, Request, Service, Tokens};

/// The server's name, in a session's `mcpServers` and the tools' answers.
pub(crate) const SERVER_NAME: &str = canoa::brand::TASK_SERVER;
/// What a question that waited `ask_minutes` unanswered is answered with.
pub(crate) const NO_ANSWER: &str = "no answer yet: the question stays open, and an answer may still come and reach you as a \
                                    prompt. Use your best judgement, or stop and say what you need.";
/// The most options a question offers, and the longest one, in characters.
const MAX_OPTIONS: usize = 8;
const MAX_OPTION_CHARS: usize = 200;
/// The longest name of an artifact, in characters.
const MAX_NAME_CHARS: usize = 128;

/// What `report` takes.
#[derive(FromValue, Schema, Debug)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
pub(crate) struct Report {
    /// What you are doing now, in a sentence or two, for whoever holds the run.
    pub(crate) text: String,
    /// How far the work is, 0 to 100.
    pub(crate) percent: Option<u32>,
}

/// What `ask` takes.
#[derive(FromValue, Schema, Debug)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
pub(crate) struct Ask {
    /// The question, complete in itself.
    pub(crate) question: String,
    /// The answers to choose from, up to 8; none for an answer in words.
    pub(crate) options: Option<Vec<String>>,
}

/// What `attach` takes.
#[derive(FromValue, Schema, Debug)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
pub(crate) struct Attach {
    /// A file inside the task's folder, relative to it or absolute. Give a path or text, not both.
    pub(crate) path: Option<String>,
    /// Text to attach in place of a file.
    pub(crate) text: Option<String>,
    /// The artifact's name; the file's name, or `note` for text, by default.
    pub(crate) name: Option<String>,
}

/// What an agent's `initialize` says of the MCP servers it takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Takes {
    /// The ACP version it speaks: 1 when it says none.
    pub(crate) version: u64,
    /// It takes a server over HTTP: `mcpCapabilities.http` (`capabilities.session.mcp.http` in version 2).
    pub(crate) http: bool,
    /// It takes a server it starts: version 1 has stdio in its baseline, unless the agent says `mcpCapabilities.stdio: false`;
    /// version 2 says `capabilities.session.mcp.stdio`.
    pub(crate) stdio: bool,
    /// It goes on with an earlier session, replaying it: `loadSession` (`capabilities.session.load` in version 2).
    pub(crate) load: bool,
    /// It goes on with an earlier session without replaying it: `sessionCapabilities.resume` (`capabilities.session.resume`).
    pub(crate) resume: bool,
    /// It takes words in its running turn: `coqui_acp::steer` in the `_meta` of its capabilities. An agent may also say so
    /// with its session, or once a turn runs.
    pub(crate) steer: bool,
}

/// Whether `meta`, the `_meta` of an agent's capabilities or of its session, says the agent takes words in its running turn.
pub(crate) fn steers(meta: Option<&Value>) -> bool {
    meta.and_then(|meta| meta.get(coqui_acp::steer::CAPABILITY))
        .and_then(Value::as_u64)
        == Some(u64::from(coqui_acp::steer::VERSION))
}

#[derive(serde::Deserialize, Default)]
#[serde(default)]
struct Initialized {
    #[serde(rename = "agentCapabilities")]
    agent: Option<AgentCapabilities>,
    capabilities: Option<Capabilities>,
}

#[derive(serde::Deserialize, Default)]
#[serde(default)]
struct AgentCapabilities {
    #[serde(rename = "loadSession")]
    load: Option<Value>,
    #[serde(rename = "sessionCapabilities")]
    session: Option<SessionCapabilities>,
    #[serde(rename = "_meta")]
    meta: Option<Value>,
}

#[derive(serde::Deserialize, Default)]
#[serde(default)]
struct Capabilities {
    session: Option<SessionCapabilities>,
    #[serde(rename = "_meta")]
    meta: Option<Value>,
}

#[derive(serde::Deserialize, Default)]
#[serde(default)]
struct SessionCapabilities {
    load: Option<Value>,
    resume: Option<Value>,
}

impl Takes {
    /// What the answer `result` to `initialize` says.
    pub(crate) fn of(result: &Value) -> Self {
        let said = serde_json::from_value::<Initialized>(result.clone()).unwrap_or_default();
        let yes = |capability: Option<&Value>| {
            capability.is_some_and(|said| said == &Value::Bool(true) || said.is_object())
        };
        let mcp = McpTaken::of(result);
        let agent = said.agent.unwrap_or_default();
        let v1_session = agent.session.unwrap_or_default();
        let v2 = said.capabilities.unwrap_or_default();
        let v2_session = v2.session.unwrap_or_default();
        let load = yes(agent.load.as_ref()) || yes(v2_session.load.as_ref());
        let resume = yes(v1_session.resume.as_ref()) || yes(v2_session.resume.as_ref());
        Self {
            load,
            resume,
            version: mcp.version,
            http: mcp.http,
            stdio: mcp.stdio,
            steer: steers(agent.meta.as_ref()) || steers(v2.meta.as_ref()),
        }
    }

    /// Whether the task tools reach the agent as an MCP server: over HTTP, or through the stdio bridge when there is one.
    pub(crate) const fn mcp(self, bridge: bool) -> bool {
        self.http || (self.stdio && bridge)
    }
}

/// How a run's agent was given its task tools.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Given {
    /// Not at all: the task is no run's, or the tools could not listen.
    Nothing,
    /// As the MCP server `canoa-task`.
    Server,
    /// Through `canoa task` in its shell, the address and bearer in its environment.
    Shell,
}

/// What starts the block of a run's first prompt that says how its agent reaches the task tools.
pub(crate) const GUIDE_START: &str = "Task tools of this run";
/// What starts each message of the holder's that a tool's answer carries to the agent.
const TOLD: &str = "The one who started you says: ";

/// The block of a run's first prompt that says how its agent reports, asks and attaches; `None` when it cannot.
pub(crate) fn guide(given: Given, waits: bool) -> Option<String> {
    let program = canoa::brand::PROGRAM;
    // Only an agent whose program lists its background work is waited for, so only such an agent is told so.
    let background = if waits {
        " The run goes on until the background work you started has ended: what a command or agent you left running brings back is your next turn."
    } else {
        ""
    };
    match given {
        Given::Nothing => None,
        Given::Server => Some(format!(
            "{GUIDE_START}: the MCP server {SERVER_NAME} gives you report {{text, percent?}} to say what you are doing, \
             ask {{question, options?}} to ask whoever holds this run something you cannot settle (its answer is the tool's \
             result), and attach {{path | text, name?}} to hand over a file inside this folder, or text, as an artifact. The answer \
             of report and of attach may bring words from whoever holds this run: call report after each part of your work, and do \
             what the words ask. If a call of ask ends with no answer, or times out, do not ask it again: the question \
             stays open, and an answer reaches you as a later prompt. Only what you write after your last tool call is the run's \
             reply, so put the whole report in your last message.{background}"
        )),
        Given::Shell => Some(format!(
            "{GUIDE_START}: from your shell, `{program} task report TEXT [--percent N]` says what you are doing, \
             `{program} task ask QUESTION [--option ANSWER]...` asks whoever holds this run something you cannot settle and \
             prints the answer, and `{program} task attach PATH [--name NAME]` or `{program} task attach --text TEXT [--name \
             NAME]` hands over a file inside this folder, or text, as an artifact. What `task report` and `task attach` print may \
             bring words from whoever holds this run: report after each part of your work, and do what the words ask. Only what \
             you write after your last tool call is the run's reply, so put the whole report in your last message. `task ask` \
             waits for the answer, so give that command no time limit; if it ends with none, do not ask it again: the question \
             stays open, and an answer reaches you as a later prompt.{background}"
        )),
    }
}

/// A question as the status message that asks it carries it, beside its text.
#[derive(serde::Serialize)]
struct Question<'a> {
    question: &'a str,
    options: &'a [String],
}

/// A report's progress, in the status message's metadata.
#[derive(serde::Serialize)]
struct Progress {
    percent: u32,
}

/// What one task's bearer opens: the task, its folder and what is left of its limits.
pub(crate) struct Grant {
    engine: Weak<Engine>,
    session: Arc<Session>,
    child: Arc<Child>,
    folder: PathBuf,
    limits: RunLimits,
    asked: AtomicU32,
    attached: AtomicU32,
    reports: AtomicU64,
    calls: AtomicUsize,
    /// The tool calls being answered, each by its request's id with the flag that says its client is done with it.
    under_way: Mutex<Vec<(Value, Arc<AtomicBool>)>>,
}

/// One call of a task's client: whether the client is done with it, and what follows the words its result carries.
#[derive(Default)]
pub(crate) struct Call {
    ended: Arc<AtomicBool>,
    carries: Mutex<Option<Arc<Arrival>>>,
}

/// What the server reads of a message beside what the tools read: which request it is, or which one it cancels.
#[derive(serde::Deserialize, Default)]
#[serde(default)]
struct Envelope {
    method: Option<String>,
    id: Option<Value>,
    params: Option<Value>,
}

#[derive(serde::Deserialize)]
struct Cancels {
    #[serde(rename = "requestId")]
    request: Value,
}

impl Caller for Grant {
    fn calls(&self) -> &AtomicUsize {
        &self.calls
    }
}

/// The runner's `canoa-task` server: the bearers in force, each a task's.
#[derive(Default)]
pub(crate) struct TaskTools {
    tokens: Tokens<Grant>,
}

impl Service for TaskTools {
    type Caller = Grant;
    const NAME: &'static str = SERVER_NAME;
    const MAX_PER_CALLER: usize = 4;
    // A question nobody is waiting on any more says so.
    const WATCHES_CLIENT: bool = true;

    fn caller(&self, token: &str) -> Option<Arc<Grant>> {
        self.tokens.find(&loopback::digest(token))
    }

    fn body_limit(&self) -> usize {
        // Text to attach, every byte of it escaped as JSON escapes a control character.
        usize::try_from(RunLimits::MOST_ATTACH_BYTES)
            .unwrap_or(usize::MAX)
            .saturating_mul(6)
            .saturating_add(MAX_HEAD)
    }

    fn respond(self: &Arc<Self>, grant: &Arc<Grant>, request: &Request<'_>) -> Reply {
        // typed-boundary: free-form the JSON-RPC message, which the shared envelope reads whole
        let Ok(message) = serde_json::from_slice::<Value>(request.body) else {
            return Reply::Answer(Answer::Json(loopback::error(
                &Value::Null,
                -32700,
                "the body is not JSON",
            )));
        };
        let call = Call::default();
        // A client is done with a call when it hangs up, or says so: the bridge keeps its connection.
        let ended = Arc::clone(&call.ended);
        request
            .closed
            .on_close(move || ended.store(true, Ordering::SeqCst));
        let envelope = Envelope::deserialize(&message).unwrap_or_default();
        match (envelope.method.as_deref(), envelope.id) {
            (Some("notifications/cancelled"), None) => {
                if let Some(Ok(cancels)) = envelope.params.map(serde_json::from_value::<Cancels>) {
                    grant.cancel(&cancels.request);
                }
            }
            (Some("tools/call"), Some(id)) => {
                lock(&grant.under_way).push((id, Arc::clone(&call.ended)));
            }
            _ => {}
        }
        let answer = loopback::rpc(SERVER_NAME, &message, list, |tool| {
            Ok(call_tool(grant, tool, &call))
        });
        lock(&grant.under_way).retain(|(_, ended)| !Arc::ptr_eq(ended, &call.ended));
        let Some(answer) = answer else {
            return Reply::Answer(Answer::Accepted);
        };
        let Some(arrival) = lock(&call.carries).take() else {
            return Reply::Answer(Answer::Json(answer));
        };
        // The holder's words are the agent's once: in this result, or, when nobody reads that, as a prompt.
        let child = Arc::clone(&grant.child);
        let ended = Arc::clone(&call.ended);
        Reply::Noted {
            answer,
            written: Box::new(move |sent| {
                child.written(&arrival, sent && !ended.load(Ordering::SeqCst));
            }),
        }
    }
}

/// The server, started on the first task that needs it, and its address.
pub(crate) struct Running {
    tools: Arc<TaskTools>,
    url: String,
    _listener: Listener,
}

impl Running {
    /// Starts the server on a loopback port.
    pub(crate) fn start() -> Option<Self> {
        let tools = Arc::new(TaskTools::default());
        match Listener::start(&tools) {
            Ok(listener) => Some(Self {
                url: format!("http://{}/mcp", listener.addr()),
                tools,
                _listener: listener,
            }),
            Err(error) => {
                tracing::warn!("the task tools could not listen: {error}");
                None
            }
        }
    }
}

/// A task's bearer, in force until dropped. It is never written anywhere but a session's `mcpServers` entry, or the environment
/// of an agent that takes no MCP server.
pub(crate) struct Pass {
    tools: Arc<TaskTools>,
    digest: [u8; 32],
    pub(crate) token: String,
    pub(crate) url: String,
}

impl core::fmt::Debug for Pass {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Pass")
            .field("url", &self.url)
            .finish_non_exhaustive()
    }
}

impl Drop for Pass {
    fn drop(&mut self) {
        self.tools.tokens.remove(&self.digest);
    }
}

impl Engine {
    /// A bearer of the task tools for the run task `child` of `session`, working in `folder`; `None` when the server cannot listen.
    pub(crate) fn task_pass(
        self: &Arc<Self>,
        session: &Arc<Session>,
        child: &Arc<Child>,
        folder: &Path,
    ) -> Option<Pass> {
        let limits = session.run()?.limits;
        let running = self.task_tools.get_or_init(Running::start).as_ref()?;
        let (token, digest) = loopback::mint_bearer()?;
        running.tools.tokens.add(
            digest,
            Arc::new(Grant {
                engine: Arc::downgrade(self),
                session: Arc::clone(session),
                child: Arc::clone(child),
                folder: folder.to_path_buf(),
                limits,
                asked: AtomicU32::new(0),
                attached: AtomicU32::new(0),
                reports: AtomicU64::new(0),
                calls: AtomicUsize::new(0),
                under_way: Mutex::default(),
            }),
        );
        Some(Pass {
            tools: Arc::clone(&running.tools),
            digest,
            token,
            url: running.url.clone(),
        })
    }
}

/// The three tools and their input, as `tools/list` answers.
fn list() -> ToolList {
    let tools = [
        ToolInfo::taking::<Report>(
            "report",
            "Tell whoever holds this run what you are doing now, and how far along you are. Call it after each part of your work: \
             its answer may bring words from whoever holds the run, to act on. It does not wait for anyone.",
        ),
        ToolInfo::taking::<Ask>(
            "ask",
            "Ask whoever holds this run a question you cannot settle yourself, and wait for the answer, which is this tool's \
             result. Ask only what matters: a run takes a few questions, and one no one answers in time is answered for you, \
             telling you to use your judgement; an answer that comes later reaches you as a prompt.",
        ),
        ToolInfo::taking::<Attach>(
            "attach",
            "Hand over a file of your work, inside this task's folder, or a piece of text, as an artifact of the task that \
             whoever holds the run reads beside your reply. Its answer may bring words from whoever holds the run, to act on.",
        ),
    ];
    ToolList::new(tools.into_iter().filter_map(Result::ok).collect())
}

/// Runs the tool `call` names for `grant`'s task, answering as `tools/call` does.
pub(crate) fn call_tool(grant: &Grant, call: &ToolCall, held: &Call) -> ToolResult {
    let answer = match call.name.as_str() {
        "report" => call
            .arguments::<Report>()
            .and_then(|args| report(grant, &args, held)),
        "ask" => call
            .arguments::<Ask>()
            .and_then(|args| ask(grant, args, held)),
        "attach" => call
            .arguments::<Attach>()
            .and_then(|args| attach(grant, args, held)),
        other => Err(format!("no tool is named {other}")),
    };
    match answer {
        Ok(text) => ToolResult::text(text),
        Err(why) => ToolResult::refused(why),
    }
}

impl Grant {
    /// The client is done with the call it sent as `request`.
    fn cancel(&self, request: &Value) {
        for (id, ended) in lock(&self.under_way).iter() {
            if id == request {
                ended.store(true, Ordering::SeqCst);
            }
        }
    }

    fn text_bytes(&self) -> usize {
        self.engine.upgrade().map_or(
            crate::config::DelegateConfig::DEFAULT_TASK_BYTES,
            |engine| engine.config.task_bytes,
        )
    }

    fn ended(&self) -> bool {
        self.child.cancelled() || self.engine.upgrade().is_none_or(|engine| engine.stopped())
    }

    fn live(&self) -> Result<(), String> {
        let running = self
            .session
            .store
            .snapshot(&self.child.task)
            .is_some_and(|task| !task.status.state.is_terminal());
        if running && !self.ended() {
            Ok(())
        } else {
            Err("the task has ended".to_owned())
        }
    }
}

fn report(grant: &Grant, args: &Report, call: &Call) -> Result<String, String> {
    grant.live()?;
    let most = grant.text_bytes();
    if args.text.trim().is_empty() || args.text.len() > most {
        return Err(format!("text is 1 to {most} bytes"));
    }
    if args.percent.is_some_and(|percent| percent > 100) {
        return Err("percent is 0 to 100".to_owned());
    }
    let number = grant.reports.fetch_add(1, Ordering::SeqCst) + 1;
    let mut message = Message::text(Role::Agent, format!("report-{number}"), args.text.as_str());
    if let Some(percent) = args.percent {
        message.metadata = serde_json::to_value(Progress { percent })
            .ok()
            .and_then(|value| match value {
                Value::Object(map) => Some(map),
                _ => None,
            });
    }
    // While a question waits, the task goes on waiting on it, the report beside it.
    grant.child.report(&grant.session.store, message)?;
    Ok(with_queued(grant, "reported".to_owned(), call))
}

/// `answer`, followed by every message that waited for the agent's turn to end.
fn with_queued(grant: &Grant, mut answer: String, call: &Call) -> String {
    grant.child.take_sent(&grant.session);
    let (told, arrival) = grant.child.carry();
    *lock(&call.carries) = arrival;
    for words in told {
        answer.push_str("\n\n");
        answer.push_str(TOLD);
        answer.push_str(&words);
    }
    answer
}

fn ask(grant: &Grant, args: Ask, call: &Call) -> Result<String, String> {
    grant.live()?;
    let most = grant.text_bytes();
    if args.question.trim().is_empty() || args.question.len() > most {
        return Err(format!("question is 1 to {most} bytes"));
    }
    let options = args.options.unwrap_or_default();
    if options.len() > MAX_OPTIONS {
        return Err(format!("a question offers at most {MAX_OPTIONS} options"));
    }
    for (at, option) in options.iter().enumerate() {
        if option.trim().is_empty() || option.chars().count() > MAX_OPTION_CHARS {
            return Err(format!("an option is 1 to {MAX_OPTION_CHARS} characters"));
        }
        if options[..at].contains(option) {
            return Err(format!("{option:?} is offered twice"));
        }
    }
    let limit = grant.limits.max_asks;
    let asked = grant.asked.fetch_add(1, Ordering::SeqCst);
    if asked >= limit {
        grant.asked.fetch_sub(1, Ordering::SeqCst);
        return Err(format!(
            "this task may ask {limit} questions and has asked them: decide for yourself, or stop and say why"
        ));
    }
    let waiting = Waiting::new();
    let id = grant.child.next_question();
    let mut message = Message::text(
        Role::Agent,
        id.clone(),
        format!("waiting for the caller: {}", grant.child.title),
    );
    let data = serde_json::to_value(Question {
        question: &args.question,
        options: &options,
    })
    .unwrap_or_default();
    message.parts.push(Part::data(data));
    let store = &grant.session.store;
    let asked = Asked {
        id: id.clone(),
        kind: AskedKind::Ask {
            question: args.question.clone(),
            options,
        },
        waiting: Arc::clone(&waiting),
        message,
    };
    // Followed before it is posed, so an answer finds it.
    grant.child.asking(&id, &args.question, waiting.arrival());
    // The agent can ask again, so a question while another waits is refused in words rather than kept waiting.
    if !grant.child.pose(asked, store) {
        grant.child.asked_nothing(&id);
        grant.asked.fetch_sub(1, Ordering::SeqCst);
        return Err(
            "another question of this task waits for its answer: ask again once it is answered"
                .to_owned(),
        );
    }
    let wait = Duration::from_secs(u64::from(grant.limits.ask_minutes).saturating_mul(60));
    // The agent's program may say its call ended while the connection that waits for the answer stays.
    let over = || grant.ended() || call.ended.load(Ordering::SeqCst) || grant.child.ask_over(&id);
    let waited = waiting.wait(&over, wait);
    // An answer that was taken reaches the agent, even one that came as the wait gave up.
    let settled = grant.child.settle(&id, &waiting, waited, store);
    if let Some(Value::String(text)) = settled {
        *lock(&call.carries) = Some(waiting.arrival());
        return Ok(text);
    }
    grant.child.asked_nothing(&id);
    if grant.ended() {
        Err("the task has ended".to_owned())
    } else {
        Ok(NO_ANSWER.to_owned())
    }
}

/// The metadata key of an attached file's artifact: its path under the task's folder, with `/`, so no key that reads the task
/// learns where this host keeps it.
pub(crate) const ATTACHED_PATH: &str = "path";

fn attach(grant: &Grant, args: Attach, call: &Call) -> Result<String, String> {
    grant.live()?;
    let most = grant.limits.attach_bytes;
    let mut metadata = Map::new();
    let (content, named) = match (args.path, args.text) {
        (Some(path), None) => {
            let (bytes, named, within) = read_inside(&grant.folder, &path, most)?;
            metadata.insert(ATTACHED_PATH.to_owned(), Value::String(within));
            (bytes, named)
        }
        (None, Some(text)) => {
            if u64::try_from(text.len()).unwrap_or(u64::MAX) > most {
                return Err(format!("text is at most {most} bytes (attach_bytes)"));
            }
            (text.into_bytes(), "note".to_owned())
        }
        _ => return Err("give a path or text, not both".to_owned()),
    };
    let name = args.name.unwrap_or(named);
    if name.trim().is_empty() || name.chars().count() > MAX_NAME_CHARS {
        return Err(format!("a name is 1 to {MAX_NAME_CHARS} characters"));
    }
    if name == "result" {
        return Err("the name result is the task's reply: choose another".to_owned());
    }
    let part = match String::from_utf8(content) {
        Ok(text) => Part::text(text),
        Err(not_text) => Part {
            raw: Some(data_encoding::BASE64.encode(&not_text.into_bytes())),
            filename: Some(name.clone()),
            ..Part::default()
        },
    };
    let number = grant.attached.fetch_add(1, Ordering::SeqCst) + 1;
    let id = format!("attached-{number}");
    let artifact = Artifact {
        artifact_id: id.clone(),
        name: Some(name),
        parts: vec![part],
        metadata: Some(metadata),
        ..Artifact::default()
    };
    grant
        .session
        .store
        .add_artifact(&grant.child.task, artifact, false, true)
        .map_err(|error| format!("the task holds no more: {}", error.message))?;
    Ok(with_queued(grant, format!("attached as {id}"), call))
}

/// The bytes of the file `path` names inside `folder`, at most `most`, its name and its path under `folder`. The path is followed through its links to
/// where it leads, which must be inside the folder (itself followed) and a regular file, before it is opened (without waiting, on
/// Unix); then the opened handle must be a regular file and the one the path leads to: a link that leads out, a folder, a named
/// pipe, a socket, a device, or a path swapped while it was read is refused.
pub(crate) fn read_inside(
    folder: &Path,
    path: &str,
    most: u64,
) -> Result<(Vec<u8>, String, String), String> {
    let root = std::fs::canonicalize(folder)
        .map_err(|error| format!("the task's folder cannot be read: {error}"))?;
    let asked = Path::new(path);
    let joined = if asked.is_absolute() {
        asked.to_path_buf()
    } else {
        root.join(asked)
    };
    let shown = asked.display();
    let outside = || format!("{shown} leads outside the task's folder once its links are followed");
    // Where the path leads, and what it is, are looked at before it is opened: opening a named pipe waits for a writer that may
    // never come. Both are looked at again on what was opened.
    let leads = std::fs::canonicalize(&joined)
        .map_err(|error| format!("{shown} cannot be opened: {error}"))?;
    if !leads.starts_with(&root) {
        return Err(outside());
    }
    let looked =
        std::fs::metadata(&leads).map_err(|error| format!("{shown} cannot be opened: {error}"))?;
    if looked.is_dir() {
        return Err(format!("{shown} is a folder, not a file"));
    }
    if !looked.is_file() {
        return Err(format!(
            "{shown} is a pipe, a socket or a device, not a file"
        ));
    }
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        // Without waiting, should the name have become a pipe since it was looked at.
        let flags = i32::try_from(rustix::fs::OFlags::NONBLOCK.bits())
            .map_err(|_| format!("{shown} cannot be opened"))?;
        options.custom_flags(flags);
    }
    let file = options
        .open(&joined)
        .map_err(|error| format!("{shown} cannot be opened: {error}"))?;
    let metadata = file
        .metadata()
        .map_err(|error| format!("{shown} cannot be read: {error}"))?;
    if !metadata.is_file() {
        return Err(format!(
            "{shown} is a folder, a pipe, a socket or a device, not a file"
        ));
    }
    let real = std::fs::canonicalize(&joined)
        .map_err(|error| format!("{shown} cannot be followed: {error}"))?;
    if !real.starts_with(&root) {
        return Err(outside());
    }
    let opened = same_file::Handle::from_file(file)
        .map_err(|error| format!("{shown} cannot be read: {error}"))?;
    let named = same_file::Handle::from_path(&real)
        .map_err(|error| format!("{shown} cannot be read: {error}"))?;
    if opened != named {
        return Err(format!("{shown} changed while it was read"));
    }
    if metadata.len() > most {
        return Err(format!(
            "{shown} is {} bytes, more than {most} (attach_bytes)",
            metadata.len()
        ));
    }
    let mut bytes = Vec::new();
    opened
        .as_file()
        .take(most.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|error| format!("{shown} cannot be read: {error}"))?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > most {
        return Err(format!("{shown} is more than {most} bytes (attach_bytes)"));
    }
    let name = real.file_name().map_or_else(
        || "file".to_owned(),
        |name| name.to_string_lossy().into_owned(),
    );
    let within: Vec<_> = real
        .strip_prefix(&root)
        .map_err(|_| outside())?
        .iter()
        .map(|part| part.to_string_lossy())
        .collect();
    Ok((bytes, name, within.join("/")))
}

#[cfg(test)]
#[path = "task_tools_tests.rs"]
mod tests;
