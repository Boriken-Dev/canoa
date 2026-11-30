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
    Message, Part, Role, SendMessageConfiguration, SendMessageRequest, SendMessageResponse,
    StreamResponse, Task, TaskState,
};
use coqui_a2a::server::Reply;
use coqui_a2a::wire::Method;
use serde_json::{Map, Value, json};

use super::agent::DelegationAgent;
use super::{Engine, Session, Who, person};

/// The tools and their input, as `tools/list` answers.
pub(crate) fn list(engine: &Engine, session: &Session) -> Value {
    let sources: Vec<String> = DelegationAgent::allowed(engine, session)
        .into_iter()
        .map(|source| source.name)
        .collect();
    let roles: Vec<String> = super::role::allowed(engine, session)
        .into_iter()
        .map(|offer| offer.name)
        .collect();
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
    json!({"tools": [
        {
            "name": "delegate_targets",
            "description": "List what you may hand a task to: each source, where it runs (this host or another machine), the \
                            accounts it offers you, whether it is ready, and what a workspace is for it. Name a source to see \
                            its models and their efforts as well. The roles you may ask for instead of a source are listed too, each with \
                            its members in order, the one that serves now and why each of the others cannot. Never lists a \
                            credential.",
            "inputSchema": {"type": "object", "properties": {
                "source": {"type": "string", "description": "A source to list the models of."},
                "account": {"type": "string", "description": "With a source: the account whose models to list, one the source offers. Default: the source's first."},
            }, "additionalProperties": false},
        },
        {
            "name": "delegate_task",
            "description": "Hand a task to another agent. It runs as its own session, sees only the task text you give it and \
                            nothing of this conversation, and works in a folder at or below this session's (for an agent on \
                            another machine, in a workspace you name there). A model, effort, account, profile or loadout the \
                            source does not offer is refused by name, never replaced. Answers a task id at once; read the \
                            result with task_status.",
            "inputSchema": {"type": "object", "properties": {
                "source": {"type": "string", "description": named},
                "role": {"type": "string", "description": by_role + " Instead of a source: the role names what the work is, and the host gives the task to the first of its members with usage left, which delegate_targets and task_status say. Give a source or a role, not both; a role takes no model, effort, account or profile, since it chooses them."},
                "task": {"type": "string", "description": "Everything the other agent needs, as one self-contained instruction."},
                "folder": {"type": "string", "description": "Where it works: this session's folder or one below it. Default: this session's folder."},
                "workspace": {"type": "string", "description": "For an agent on another machine: the folder to work in there. Required for one; this session's folder is never sent."},
                "title": {"type": "string", "description": "A short name the person sees for the task."},
                "model": {"type": "string", "description": "A model the source lists (see delegate_targets)."},
                "effort": {"type": "string", "description": "An effort the model lists."},
                "account": {"type": "string", "description": "One of the accounts delegate_targets lists for the source."},
                "profile": {"type": "string", "description": "A profile the source offers."},
                "loadout": {"type": "string", "description": "A loadout of that profile."},
                "context": {"type": "string", "enum": ["task", "messages", "files"], "description": "What the other agent is given besides the task text: nothing (task), this conversation's recent turns (messages) or the files you touched (files). The last two work only when the person allowed them for this session, and never reach another machine."},
            }, "required": ["task"], "additionalProperties": false},
        },
        {
            "name": "task_status",
            "description": "The state of a task you handed out, and its result once it has completed. With wait_ms it waits up to \
                            that long for the task to change state or end; a wait that runs out cancels nothing.",
            "inputSchema": {"type": "object", "properties": {
                "taskId": {"type": "string"},
                "wait_ms": {"type": "integer", "minimum": 0, "description": "Milliseconds to wait for a change. Default: do not wait."},
            }, "required": ["taskId"], "additionalProperties": false},
        },
        {
            "name": "cancel",
            "description": "Stop a task you handed out, and the agent working on it.",
            "inputSchema": {"type": "object", "properties": {"taskId": {"type": "string"}},
                "required": ["taskId"], "additionalProperties": false},
        },
    ]})
}

/// Runs the tool `name` and answers as `tools/call` does: the text, and whether it is an error.
pub(crate) fn call(
    engine: &Arc<Engine>,
    session: &Arc<Session>,
    name: &str,
    args: &Value,
) -> Value {
    let answer = match name {
        "delegate_targets" => targets(engine, session, args),
        "delegate_task" => delegate(engine, session, args),
        "task_status" => status(engine, session, args),
        "cancel" => cancel(engine, session, args),
        other => Err(format!("no tool is named {other}")),
    };
    match answer {
        Ok(value) => {
            json!({"content": [{"type": "text", "text": value.to_string()}], "isError": false})
        }
        Err(why) => json!({"content": [{"type": "text", "text": why}], "isError": true}),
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

fn text_arg<'a>(args: &'a Value, name: &str) -> Result<Option<&'a str>, String> {
    match args.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text)),
        Some(_) => Err(format!("{name} is text")),
    }
}

fn targets(engine: &Arc<Engine>, session: &Arc<Session>, args: &Value) -> Result<Value, String> {
    person::listing(
        engine,
        session,
        (text_arg(args, "source")?, text_arg(args, "account")?),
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
    args: &Value,
) -> Result<Value, String> {
    let role = text_arg(args, "role")?;
    let named = text_arg(args, "source")?;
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
    let task = text_arg(args, "task")?.ok_or("task is required")?;
    let who = who(session)?;
    let mut metadata = Map::new();
    for key in [
        "folder",
        "role",
        "title",
        "workspace",
        "model",
        "effort",
        "account",
        "profile",
        "loadout",
        "context",
        "contextId",
    ] {
        if let Some(text) = text_arg(args, key)? {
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

fn task_id(args: &Value) -> Result<&str, String> {
    text_arg(args, "taskId")?.ok_or_else(|| "taskId is required".to_owned())
}

fn status(engine: &Arc<Engine>, session: &Arc<Session>, args: &Value) -> Result<Value, String> {
    let id = task_id(args)?;
    let wait = match args.get("wait_ms") {
        None | Some(Value::Null) => 0,
        Some(value) => value
            .as_u64()
            .ok_or("wait_ms is a number of milliseconds")?,
    };
    let who = who(session)?;
    let mut task = get(engine, &who, id)?;
    if wait > 0 && !task.status.state.is_terminal() {
        let limit =
            Duration::from_millis(wait).min(Duration::from_secs(engine.config.wait_seconds));
        wait_for_change(engine, &who, id, &task.status.state, limit);
        task = get(engine, &who, id)?;
    }
    Ok(described(engine, session, &task))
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

fn cancel(engine: &Arc<Engine>, session: &Arc<Session>, args: &Value) -> Result<Value, String> {
    let id = task_id(args)?;
    let who = who(session)?;
    match a2a(engine, &who, Method::CancelTask, json!({"id": id}))? {
        Reply::Task(task) => Ok(described(engine, session, &task)),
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

/// A task as `task_status` answers it, with the member and attempt a role gave it as they stand now.
fn described(engine: &Engine, session: &Session, task: &Task) -> Value {
    let mut out = describe(task, engine.config.result_bytes);
    if let Some(served) = session.served_of(&task.id) {
        // The source is the agent that has the task now, which a retry changes.
        if let Some(agent) = served.get("agent") {
            out["source"] = agent.clone();
        }
        out["served"] = served;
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
        .map(|artifact| {
            artifact
                .parts
                .iter()
                .filter_map(|part: &Part| part.text.as_deref())
                .collect::<String>()
        });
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
    use coqui_a2a::model::{Artifact, TaskStatus};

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

    #[test]
    fn states_read_in_lower_case_words() {
        assert_eq!(state_name(&TaskState::InputRequired), "input_required");
        assert_eq!(state_name(&TaskState::Canceled), "canceled");
    }
}
