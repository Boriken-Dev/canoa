//! The three MCP tools an agent is given, mapped onto A2A calls of the delegation agent with the caller of the session whose
//! bearer was presented: `delegate_task` is `SendMessage`, `task_status` is `GetTask` or `SubscribeToTask`, `cancel` is
//! `CancelTask`.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "channels, threads and the clock are std's"
)]

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

use coqui_a2a::error::A2aError;
use coqui_a2a::model::{
    Message, Role, SendMessageConfiguration, SendMessageRequest, SendMessageResponse,
    StreamResponse, Task, TaskState,
};
use coqui_a2a::server::Reply;
use coqui_a2a::wire::Method;
use coqui_acp_api::guatiao::schema::SchemaDoc;
use coqui_acp_api::guatiao::{FromValue, Schema};
use coqui_acp_api::mcp::{ToolCall, ToolInfo, ToolList, ToolResult};
use serde_json::{Map, Value, json};

use super::agent::DelegationAgent;
use super::{Engine, SERVER_NAME, Session, Who, person};
use crate::profile::hosted::text_block;

/// What `delegate_targets` takes.
#[derive(FromValue, Schema, Debug, Default)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
pub(crate) struct Targets {
    /// A source to list the models of.
    pub(crate) source: Option<String>,
    /// With a source: the account whose models to list, one the source offers. Default: the source's first.
    pub(crate) account: Option<String>,
}

/// What the other agent is given besides the task text.
#[derive(FromValue, Schema, Debug, Clone, Copy, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao, rename_all = "lowercase")]
pub(crate) enum Context {
    Task,
    Messages,
    Files,
}

impl Context {
    fn as_str(self) -> &'static str {
        match self {
            Self::Task => "task",
            Self::Messages => "messages",
            Self::Files => "files",
        }
    }
}

/// What `delegate_task` takes, and what the person's own start (`_canoa/delegate/start`) comes to.
#[derive(FromValue, Schema, Debug, Default)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
pub(crate) struct Delegate {
    /// A source to hand the task to.
    pub(crate) source: Option<String>,
    /// A role to hand the task to, in place of a source.
    pub(crate) role: Option<String>,
    /// Everything the other agent needs, as one self-contained instruction.
    pub(crate) task: String,
    /// Where it works: this session's folder or one below it. Default: this session's folder.
    pub(crate) folder: Option<String>,
    /// For an agent on another machine: the folder to work in there. Required for one; this session's folder is never sent.
    pub(crate) workspace: Option<String>,
    /// A short name the person sees for the task.
    pub(crate) title: Option<String>,
    /// A model the source lists (see delegate_targets).
    pub(crate) model: Option<String>,
    /// An effort the model lists.
    pub(crate) effort: Option<String>,
    /// One of the accounts delegate_targets lists for the source.
    pub(crate) account: Option<String>,
    /// A profile the source offers.
    pub(crate) profile: Option<String>,
    /// A loadout of that profile.
    pub(crate) loadout: Option<String>,
    /// What the other agent is given besides the task text: nothing (task), this conversation's recent turns (messages) or the files you touched (files). The last two work only when the person allowed them for this session, and never reach another machine.
    pub(crate) context: Option<Context>,
    /// The conversation the task continues, which the person's own start names; not part of the tool's input.
    #[map(rename = "contextId")]
    pub(crate) context_id: Option<String>,
}

/// What `task_status` takes.
#[derive(FromValue, Schema, Debug)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
pub(crate) struct Status {
    #[map(rename = "taskId")]
    pub(crate) task_id: String,
    /// Milliseconds to wait for a change. Default: do not wait.
    pub(crate) wait_ms: Option<u64>,
}

/// What `cancel` takes.
#[derive(FromValue, Schema, Debug)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
pub(crate) struct Cancel {
    #[map(rename = "taskId")]
    pub(crate) task_id: String,
}

/// `delegate_task`'s input schema with the sources and roles this session may name written into the two members that name them.
fn delegate_schema(sources: &[String], roles: &[String]) -> Result<SchemaDoc, String> {
    let by_role = if roles.is_empty() {
        "No role is available to this session.".to_owned()
    } else {
        format!("One of: {}.", roles.join(", "))
    };
    let named = if sources.is_empty() {
        "No source is available to this session.".to_owned()
    } else {
        format!("One of: {}.", sources.join(", "))
    };
    let mut schema = SchemaDoc::of::<Delegate>().map_err(|why| why.to_string())?;
    if let Some(member) = schema.property_mut("source") {
        member.set_description(Some(&named));
    }
    if let Some(member) = schema.property_mut("role") {
        member.set_description(Some(&format!("{by_role} Instead of a source: the role names what the work is, and the host gives the task to the first of its members with usage left, which delegate_targets and task_status say. Give a source or a role, not both; a role takes no model, effort, account or profile, since it chooses them.")));
    }
    schema.remove_property("contextId");
    Ok(schema)
}

/// What a session given these tools is told, once: when to use them rather than a subagent built into its agent.
pub(super) fn guidance() -> String {
    format!(
        "This session can hand work to other agents with the tools of the `{SERVER_NAME}` MCP server. Use `delegate_task` \
         instead of a built-in subagent when the work should run on another agent, model, account or machine, or when the \
         user should be able to follow it and stop it. `delegate_targets` lists what you may hand it to and `task_status` \
         reads the result. Your built-in subagents stay available for everything else."
    )
}

/// Puts [`guidance`] after what the person wrote in the first prompt of a session whose agent takes no system prompt:
/// whether it did. The person's words stay first, where the agent reads a command and names the conversation. A prompt that
/// is a command, as `said` shows, is left as it is, so nothing is read as its argument, and the next is told.
pub(super) fn tell(session: &Session, said: &str, request: &mut Value) -> bool {
    let Some(prompt) = request
        .pointer_mut("/params/prompt")
        .and_then(Value::as_array_mut)
    else {
        return false;
    };
    if said.trim_start().starts_with('/') || !session.untold.swap(false, Ordering::SeqCst) {
        return false;
    }
    prompt.push(text_block(&guidance()));
    true
}

/// The tools and their input, as `tools/list` answers.
pub(crate) fn list(engine: &Engine, session: &Session) -> ToolList {
    let sources: Vec<String> = DelegationAgent::allowed(engine, session)
        .into_iter()
        .map(|source| source.name)
        .collect();
    let roles: Vec<String> = super::role::allowed(engine, session)
        .into_iter()
        .map(|offer| offer.name)
        .collect();
    let tools = [
        ToolInfo::taking::<Targets>(
            "delegate_targets",
            "List what you may hand a task to: each source, where it runs (this host or another machine), the \
             accounts it offers you, whether it is ready, and what a workspace is for it. Name a source to see \
             its models and their efforts as well. The roles you may ask for instead of a source are listed too, each with \
             its members in order, the one that serves now and why each of the others cannot. Never lists a \
             credential.",
        ),
        delegate_schema(&sources, &roles).and_then(|schema| {
            ToolInfo::with_schema(
                "delegate_task",
                "Hand a task to another agent. It runs as its own session, sees only the task text you give it and \
                 nothing of this conversation, and works in a folder at or below this session's (for an agent on \
                 another machine, in a workspace you name there). A model, effort, account, profile or loadout the \
                 source does not offer is refused by name, never replaced. Answers a task id at once; read the \
                 result with task_status.",
                &schema,
            )
        }),
        ToolInfo::taking::<Status>(
            "task_status",
            "The state of a task you handed out, and its result once it has completed. With wait_ms it waits up to \
             that long for the task to change state or end; a wait that runs out cancels nothing.",
        ),
        ToolInfo::taking::<Cancel>(
            "cancel",
            "Stop a task you handed out, and the agent working on it.",
        ),
    ];
    // A struct's schema is always writable; a tool whose is not is left out rather than listed broken.
    ToolList::new(tools.into_iter().filter_map(Result::ok).collect())
}

/// Runs the tool `call` names and answers as `tools/call` does: the text, and whether it is an error. Arguments that do not fit
/// the tool's struct are refused naming the member.
pub(crate) fn call(engine: &Arc<Engine>, session: &Arc<Session>, call: &ToolCall) -> ToolResult {
    let answer = match call.name.as_str() {
        "delegate_targets" => call
            .arguments::<Targets>()
            .and_then(|args| targets(engine, session, &args)),
        "delegate_task" => call
            .arguments::<Delegate>()
            .and_then(|args| delegate(engine, session, &args)),
        "task_status" => call
            .arguments::<Status>()
            .and_then(|args| status(engine, session, &args)),
        "cancel" => call
            .arguments::<Cancel>()
            .and_then(|args| cancel(engine, session, &args)),
        other => Err(format!("no tool is named {other}")),
    };
    match answer {
        Ok(value) => ToolResult::text(value.to_string()),
        Err(why) => ToolResult::refused(why),
    }
}

fn a2a(engine: &Engine, who: &Who, method: Method, params: Value) -> Result<Reply, String> {
    engine
        .a2a
        .call(&who.caller(), method, params)
        .map_err(|error| reason(&error))
}

/// What an A2A error says, for an agent to read.
fn reason(error: &A2aError) -> String {
    error.message.clone()
}

fn who(session: &Session) -> Result<Who, String> {
    session
        .peer()
        .map(Who::new)
        .ok_or_else(|| "this session is not open yet".to_owned())
}

fn targets(engine: &Arc<Engine>, session: &Arc<Session>, args: &Targets) -> Result<Value, String> {
    person::listing(
        engine,
        session,
        (args.source.as_deref(), args.account.as_deref()),
    )
}

/// The task `id` of `session`, as `task_status` answers it without waiting.
pub(super) fn task_of(
    engine: &Arc<Engine>,
    session: &Arc<Session>,
    id: &str,
) -> Result<Value, String> {
    let who = who(session)?;
    Ok(described(engine, session, &get(engine, &who, id)?))
}

/// `delegate_task`: the tool's, and the person's own start, which come to the one request.
pub(super) fn delegate(
    engine: &Arc<Engine>,
    session: &Arc<Session>,
    args: &Delegate,
) -> Result<Value, String> {
    let role = args.role.as_deref();
    let named = args.source.as_deref();
    if named.is_some() && role.is_some() {
        return Err("give a source or a role, not both".to_owned());
    }
    let source = match role {
        Some(role) => format!("{}{role}", super::role::SKILL_PREFIX),
        None => named
            .map(str::to_owned)
            .or_else(|| person::default_source(engine, session))
            .ok_or("source is required (or a role in its place)")?,
    };
    let source = source.as_str();
    let task = args.task.as_str();
    let who = who(session)?;
    let mut metadata = Map::new();
    let context = args.context.map(Context::as_str);
    for (key, value) in [
        ("folder", args.folder.as_deref()),
        ("role", role),
        ("title", args.title.as_deref()),
        ("workspace", args.workspace.as_deref()),
        ("model", args.model.as_deref()),
        ("effort", args.effort.as_deref()),
        ("account", args.account.as_deref()),
        ("profile", args.profile.as_deref()),
        ("loadout", args.loadout.as_deref()),
        ("context", context),
        ("contextId", args.context_id.as_deref()),
    ] {
        if let Some(text) = value {
            metadata.insert(key.to_owned(), json!(text));
        }
    }
    let number = engine.next.fetch_add(1, Ordering::SeqCst);
    let mut request =
        SendMessageRequest::new(Message::text(Role::User, format!("m-{number}"), task));
    request.tenant = Some(source.to_owned());
    request.metadata = Some(metadata);
    request.configuration = Some(SendMessageConfiguration {
        return_immediately: Some(true),
        ..SendMessageConfiguration::default()
    });
    let params = serde_json::to_value(&request).map_err(|error| error.to_string())?;
    match a2a(engine, &who, Method::SendMessage, params)? {
        Reply::Message(SendMessageResponse::Task(task)) => Ok(json!({
            "taskId": task.id,
            "state": state_name(&task.status.state),
        })),
        _ => Err("the host answered no task".to_owned()),
    }
}

fn status(engine: &Arc<Engine>, session: &Arc<Session>, args: &Status) -> Result<Value, String> {
    let id = args.task_id.as_str();
    let wait = args.wait_ms.unwrap_or(0);
    let who = who(session)?;
    let mut task = get(engine, &who, id)?;
    if wait > 0 && !task.status.state.is_terminal() {
        let limit =
            Duration::from_millis(wait).min(Duration::from_secs(engine.config.wait_seconds));
        wait_for_change(engine, &who, id, &task.status.state, limit);
        task = get(engine, &who, id)?;
    }
    Ok(told_to_agent(engine, session, &task))
}

/// A task as the agent that handed it out is answered: what the other agent wrote in it (its result or its message) marks the
/// session as exposed, since the agent reads text it did not write.
fn told_to_agent(engine: &Engine, session: &Session, task: &Task) -> Value {
    let out = described(engine, session, task);
    if out.get("result").is_some() || out.get("message").is_some() {
        engine.returned(session, &task.id);
    }
    out
}

fn get(engine: &Engine, who: &Who, id: &str) -> Result<Task, String> {
    match a2a(engine, who, Method::GetTask, json!({"id": id}))? {
        Reply::Task(task) => Ok(task),
        _ => Err("the host answered no task".to_owned()),
    }
}

/// Returns when the task leaves `state`, ends, or `limit` runs out, through a subscription so that nothing is polled.
fn wait_for_change(engine: &Engine, who: &Who, id: &str, state: &TaskState, limit: Duration) {
    let Ok(events) = engine
        .a2a
        .stream(&who.caller(), Method::SubscribeToTask, json!({"id": id}))
    else {
        return;
    };
    let (sender, receiver) = mpsc::channel();
    // The watch of `who` closes when the call is over, which ends the thread.
    let forwarded = std::thread::Builder::new()
        .name("canoa-delegate-wait".to_owned())
        .spawn(move || {
            for item in events {
                if sender.send(item).is_err() {
                    break;
                }
            }
        });
    if forwarded.is_err() {
        return;
    }
    let until = Instant::now() + limit;
    loop {
        let left = until.saturating_duration_since(Instant::now());
        match receiver.recv_timeout(left) {
            Ok(Ok(StreamResponse::StatusUpdate(update))) if update.status.state != *state => return,
            Ok(Ok(item)) if item.ends_task() => return,
            Ok(Ok(_)) => {}
            Ok(Err(_)) | Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => return,
        }
    }
}

fn cancel(engine: &Arc<Engine>, session: &Arc<Session>, args: &Cancel) -> Result<Value, String> {
    let id = args.task_id.as_str();
    let who = who(session)?;
    match a2a(engine, &who, Method::CancelTask, json!({"id": id}))? {
        Reply::Task(task) => Ok(told_to_agent(engine, session, &task)),
        _ => Err("the host answered no task".to_owned()),
    }
}

/// A state as an agent reads it: `working`, `input_required`, `completed`.
fn state_name(state: &TaskState) -> String {
    state
        .as_str()
        .trim_start_matches("TASK_STATE_")
        .to_ascii_lowercase()
}

/// A task as `task_status` answers it, with the member and attempt a role gave it as they stand now, and what of its profile its
/// agent started without.
fn described(engine: &Engine, session: &Session, task: &Task) -> Value {
    let mut out = describe(task, engine.config.result_bytes);
    if let Some(served) = session.served_of(&task.id) {
        // The source is the agent that has the task now, which a retry changes.
        if let Some(agent) = served.get("agent") {
            out["source"] = agent.clone();
        }
        out["served"] = served;
    }
    let left_running = session.left_running_of(&task.id);
    if !left_running.is_empty() {
        out["left_running"] = Value::from(left_running);
    }
    let left_out = session.left_out_of(&task.id);
    if !left_out.is_empty() {
        out["left_out"] = Value::from(left_out);
    }
    out
}

/// A task as `task_status` answers it: its state, what the host settled about it, and once it has completed its reply, cut at
/// `result_bytes` and saying so.
fn describe(task: &Task, result_bytes: usize) -> Value {
    let mut out = Map::new();
    out.insert("taskId".to_owned(), json!(task.id));
    out.insert("state".to_owned(), json!(state_name(&task.status.state)));
    for key in ["title", "source", "role", "served"] {
        if let Some(value) = task
            .metadata
            .as_ref()
            .and_then(|metadata| metadata.get(key))
        {
            out.insert(key.to_owned(), value.clone());
        }
    }
    if let Some(message) = &task.status.message {
        let said = message.joined_text();
        if !said.is_empty() {
            out.insert("message".to_owned(), json!(said));
        }
    }
    let result = task
        .artifacts
        .iter()
        .flatten()
        .find(|artifact| artifact.artifact_id == "result")
        .map(crate::run::runner::joined);
    if let Some(result) = result {
        if result.len() > result_bytes {
            let mut end = result_bytes;
            while !result.is_char_boundary(end) {
                end -= 1;
            }
            out.insert("result".to_owned(), json!(&result[..end]));
            out.insert("truncated".to_owned(), json!(true));
            out.insert("resultBytes".to_owned(), json!(result.len()));
        } else {
            out.insert("result".to_owned(), json!(result));
        }
    }
    Value::Object(out)
}

#[cfg(test)]
mod tests {
    use coqui_a2a::model::{Artifact, Part, TaskStatus};

    use super::*;

    fn done(text: &str) -> Task {
        Task {
            id: "task-1".to_owned(),
            status: TaskStatus::now(TaskState::Completed),
            artifacts: Some(vec![Artifact {
                artifact_id: "result".to_owned(),
                parts: vec![Part::text(text)],
                ..Artifact::default()
            }]),
            ..Task::default()
        }
    }

    #[test]
    fn a_completed_task_answers_its_result_and_a_long_one_is_cut_and_says_so() {
        let short = describe(&done("fine"), 100);
        assert_eq!(short["state"], "completed");
        assert_eq!(short["result"], "fine");
        assert!(short.get("truncated").is_none());
        let long = describe(&done("0123456789"), 4);
        assert_eq!(long["result"], "0123");
        assert_eq!(long["truncated"], true);
        assert_eq!(long["resultBytes"], 10);
        // A cut never lands inside a character.
        assert_eq!(describe(&done("ab\u{e9}\u{e9}"), 3)["result"], "ab");
    }

    /// A host that keeps what it was told came back to a session.
    struct Told(std::sync::Mutex<Vec<(String, String)>>);

    impl super::super::Host for Told {
        fn sources(&self) -> Vec<super::super::Source> {
            Vec::new()
        }

        fn may_use(&self, _who: &super::super::Principal, _source: &str) -> bool {
            true
        }

        fn kind(&self, _source: &str) -> Option<String> {
            None
        }

        fn returned(&self, session: &str, task: &str) {
            self.0
                .lock()
                .expect("told")
                .push((session.to_owned(), task.to_owned()));
        }

        fn open(
            &self,
            _source: &str,
            _context: super::super::ChildContext,
        ) -> Result<crate::local::Link, crate::serve::LocalError> {
            Err(crate::serve::LocalError::NoEntry)
        }

        fn prover(
            &self,
            _peer: &coqui_peer_webcrypto::PeerId,
        ) -> Result<cabuya::auth::Proof, String> {
            Err("a test host dials no one".to_owned())
        }
    }

    #[test]
    fn what_another_agent_wrote_in_a_task_marks_the_session_that_is_answered_it() {
        let host = Arc::new(Told(std::sync::Mutex::new(Vec::new())));
        let engine = Engine::new(crate::config::DelegateConfig::default());
        let _ = engine
            .host
            .set(Arc::clone(&host) as Arc<dyn super::super::Host>);
        let conn = engine.connect(super::super::ConnInfo {
            principal: super::super::Principal::Owner,
            entry: "e".to_owned(),
            roots: Vec::new(),
            depth: 0,
            child: false,
        });
        let session = engine.new_session(&conn, std::path::PathBuf::new(), [4; 32]);
        // A session the agent has not named is marked by nothing.
        told_to_agent(&engine, &session, &done("the result"));
        assert!(host.0.lock().expect("told").is_empty());
        *super::super::lock(&session.id) = Some("s1".to_owned());
        // A task that has said nothing yet gives the agent nothing to be exposed to.
        let mut working = done("");
        working.artifacts = None;
        told_to_agent(&engine, &session, &working);
        assert!(host.0.lock().expect("told").is_empty());
        let answered = told_to_agent(&engine, &session, &done("the result"));
        assert_eq!(answered["result"], "the result");
        assert_eq!(
            *host.0.lock().expect("told"),
            [("s1".to_owned(), "task-1".to_owned())]
        );
    }

    #[test]
    fn states_read_in_lower_case_words() {
        assert_eq!(state_name(&TaskState::InputRequired), "input_required");
        assert_eq!(state_name(&TaskState::Canceled), "canceled");
    }
}
