//! A task's work: a normal host session of the task's source, opened with [`crate::Local`], driven by the host as an ACP client.
//! It is given the folder as its working directory, no files or terminal of the host's, and one prompt: the task's text. Its
//! reply becomes the task's `result` artifact. Everything it asks of the person goes to the delegating session's connection.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "locks, threads and the clock are std's"
)]

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use coqui_a2a::error::A2aError;
use coqui_a2a::model::{Artifact, Message, Part, Role, TaskState};
use coqui_acp_api::{DEFAULT_LIMIT_PHRASES, LIMIT_META_KEY, LimitHit, LimitKind, infer_limit};
use serde_json::{Value, json};

use super::choice::Choice;
use super::privilege::{self, Modes};
use super::{ChildContext, Engine, META, Reservation, Session, Waiting, lock};
use crate::local::{Link, LinkError};

/// How long a task's agent has to end its turn after it was told to cancel, before its process is ended.
pub(crate) const GRACE: Duration = Duration::from_secs(3);
/// How long a read waits before it looks up to see whether the task was cancelled.
const POLL: Duration = Duration::from_millis(100);
/// How long a key from another machine has to answer what a task of its own asks, before the question is cancelled.
const QUESTION_WAIT: Duration = Duration::from_secs(900);

/// What a task's work came to.
pub(crate) enum Outcome {
    /// The agent ended its turn, with this reply (cut at the history limit when `cut`).
    Reply {
        text: String,
        stop: String,
        cut: bool,
        /// What the agent said of the limit that ended its turn, in the answer's `_meta`, when it said.
        limit: Option<Box<LimitHit>>,
    },
    /// The task was cancelled; the store has said so.
    Cancelled,
    /// The work failed.
    Failed(String),
    /// The task was refused after its session opened: no mode could be given it.
    Rejected(String),
}

/// The updates of a task, newest last, held to a size.
#[derive(Default)]
struct History {
    bytes: usize,
    items: VecDeque<String>,
}

impl History {
    fn push(&mut self, item: String, limit: usize) {
        self.bytes += item.len();
        self.items.push_back(item);
        while self.bytes > limit {
            let Some(old) = self.items.pop_front() else {
                break;
            };
            self.bytes -= old.len();
        }
    }
}

/// One running task, as the delegating session and its cancel see it.
pub(crate) struct Child {
    pub(crate) task: String,
    pub(crate) title: String,
    /// The entry that runs it now: a task a role gave starts again on the next member, so this can change.
    source: Mutex<String>,
    /// What a role chose for the task, as `served` in its metadata, for the attempt it is on.
    served: Mutex<Option<Value>>,
    cancelling: AtomicBool,
    link: Mutex<Option<Arc<Link>>>,
    /// Ends the task's work when it runs on another machine, where there is no process of ours to end.
    closer: Mutex<Option<Box<dyn Fn() + Send + Sync>>>,
    /// What the task's agent has asked a key from another machine, until the key answers.
    question: Mutex<Option<Arc<Waiting>>>,
    session: Mutex<Option<String>>,
    done: Mutex<bool>,
    ended: Condvar,
    history: Mutex<History>,
    /// The kind of the last update the task's agent sent, and when, by the run's clock.
    activity: Mutex<Option<(String, i64)>>,
}

impl Child {
    pub(crate) fn new(task: String, title: String, source: String) -> Arc<Self> {
        Arc::new(Self {
            task,
            title,
            source: Mutex::new(source),
            served: Mutex::new(None),
            cancelling: AtomicBool::new(false),
            link: Mutex::new(None),
            closer: Mutex::new(None),
            question: Mutex::new(None),
            session: Mutex::new(None),
            done: Mutex::new(false),
            ended: Condvar::new(),
            history: Mutex::new(History::default()),
            activity: Mutex::new(None),
        })
    }

    /// The kind of the last update the task's agent sent (`agent_message_chunk`, `tool_call`, ...) and when, in Unix milliseconds
    /// by the run's clock; `None` before the first.
    pub(crate) fn activity(&self) -> Option<(String, i64)> {
        lock(&self.activity).clone()
    }

    /// The entry that runs the task now.
    pub(crate) fn source(&self) -> String {
        lock(&self.source).clone()
    }

    /// What a role chose for the task and the attempt it is on; `None` for a task that named its source.
    pub(crate) fn served(&self) -> Option<Value> {
        lock(&self.served).clone()
    }

    /// Records what a role chose for the task, for the attempt it is on.
    pub(crate) fn serve(&self, served: Value) {
        *lock(&self.served) = Some(served);
    }

    pub(super) fn cancelled(&self) -> bool {
        self.cancelling.load(Ordering::SeqCst)
    }

    /// Gives the question the task's agent is waiting on its answer. Whether it was waiting on one.
    pub(super) fn answer(&self, answer: Value) -> bool {
        let Some(waiting) = lock(&self.question).take() else {
            return false;
        };
        waiting.give(answer);
        true
    }

    /// What ends the task's work when it is stopped at once.
    pub(super) fn on_stop(&self, close: impl Fn() + Send + Sync + 'static) {
        *lock(&self.closer) = Some(Box::new(close));
        // A stop that came before the work did has nothing to wait for.
        if self.cancelled()
            && let Some(close) = lock(&self.closer).as_ref()
        {
            close();
        }
    }

    /// The updates the task's agent has sent, oldest first, as far as `history_bytes` holds them.
    pub(crate) fn history(&self) -> Vec<String> {
        lock(&self.history).items.iter().cloned().collect()
    }

    /// Keeps one update, dropping the oldest while the updates pass `limit` bytes.
    pub(super) fn keep(&self, update: String, limit: usize) {
        lock(&self.history).push(update, limit);
    }

    fn finish(&self) {
        *lock(&self.done) = true;
        self.ended.notify_all();
    }

    fn wait_done(&self, limit: Duration) -> bool {
        let until = Instant::now() + limit;
        let mut done = lock(&self.done);
        while !*done {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            done = self
                .ended
                .wait_timeout(done, left)
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .0;
        }
        true
    }

    /// Tells the task's agent to cancel its turn and gives it [`GRACE`] to do so, then ends its process.
    pub(crate) fn cancel(&self) {
        self.cancelling.store(true, Ordering::SeqCst);
        let link = lock(&self.link).clone();
        let session = lock(&self.session).clone();
        if let (Some(link), Some(session)) = (link, session) {
            let _ = send(
                &link,
                &json!({"jsonrpc": "2.0", "method": "session/cancel", "params": {"sessionId": session}}),
            );
        }
        if !self.wait_done(GRACE + GRACE) {
            self.stop_now();
            self.wait_done(GRACE);
        }
    }

    /// Ends the task's agent's process at once.
    pub(crate) fn stop_now(&self) {
        self.cancelling.store(true, Ordering::SeqCst);
        if let Some(link) = lock(&self.link).as_ref() {
            link.close();
        }
        if let Some(close) = lock(&self.closer).as_ref() {
            close();
        }
    }
}

/// Cancels the task `task` of `session`: the cancel hook of its store. A task that already ended has nothing to cancel.
pub(crate) fn cancel(session: &Session, task: &str) -> Result<(), A2aError> {
    let child = lock(&session.children).get(task).cloned();
    if let Some(child) = child {
        child.cancel();
    }
    Ok(())
}

fn send(link: &Link, message: &Value) -> bool {
    link.send(message.to_string().as_bytes()).is_ok()
}

/// Everything a task's thread needs.
pub(crate) struct Job {
    pub(crate) engine: Arc<Engine>,
    pub(crate) session: Arc<Session>,
    pub(crate) child: Arc<Child>,
    pub(crate) folder: PathBuf,
    pub(crate) text: String,
    pub(crate) reservation: Reservation,
    /// What the task was asked to run as.
    pub(crate) choice: Choice,
    /// The role that gave the task its agent, when one did.
    pub(crate) role: Option<super::role::Run>,
}

/// Starts the task's thread.
///
/// # Errors
///
/// The reason the thread could not start.
pub(crate) fn start(job: Job) -> Result<(), std::io::Error> {
    let name = format!("canoa-delegate-{}", job.child.task);
    lock(&job.session.children).insert(job.child.task.clone(), Arc::clone(&job.child));
    let session = Arc::clone(&job.session);
    let task = job.child.task.clone();
    let spawned = std::thread::Builder::new()
        .name(name)
        .spawn(move || run(job));
    if spawned.is_err() {
        lock(&session.children).remove(&task);
    }
    spawned.map(drop)
}

fn run(job: Job) {
    let Job {
        engine,
        session,
        child,
        folder,
        text,
        reservation,
        mut choice,
        role,
    } = job;
    if let Some(run) = &role {
        child.serve(run.served());
    }
    let mut outcome = drive(&engine, &session, &child, (&folder, &text), &choice);
    if let Some(mut run) = role {
        outcome = again(
            (&engine, &session, &child),
            &mut run,
            (&folder, &text),
            &mut choice,
            outcome,
        );
    }
    // The agent ends before the task is called done, so a task that reads as ended has no process.
    if let Some(link) = lock(&child.link).as_ref() {
        link.close();
    }
    settle(&session, &child, outcome);
    if child.served().is_some() {
        tell_served(&session, &child);
    }
    tell_usage(&engine, &session, &child);
    if let Some(key) = session.peer().filter(|_| session.is_remote()) {
        let state = session
            .store
            .snapshot(&child.task)
            .map(|task| task.status.state.to_string());
        tracing::info!(
            key,
            source = child.source(),
            task = child.task,
            state = state.as_deref().unwrap_or("unknown"),
            "a task from another machine ended"
        );
    }
    lock(&session.children).remove(&child.task);
    {
        let mut ended = lock(&session.ended);
        ended.push_back(Arc::clone(&child));
        while ended.len() > engine.config.max_children.max(1) {
            ended.pop_front();
        }
    }
    drop(reservation);
    child.finish();
}

/// The longest part of an agent's last words a task that starts again is told, in characters.
const LAST_WORDS: usize = 1500;

/// The words that ended `outcome` when they name a limit that another member helps with, and when it lifts: the limit the agent
/// reported itself, or else the words of its error, or of the reply of a turn it refused, read by the phrases. A limit that follows
/// the work (the conversation does not fit a context window) is not one.
fn limit_of(outcome: &Outcome, own: Option<&[String]>) -> Option<(String, Option<i64>)> {
    if let Outcome::Reply {
        text,
        stop,
        limit: Some(hit),
        ..
    } = outcome
        && stop == "refusal"
    {
        return hit
            .can_continue()
            .then(|| (text.clone(), crate::usage_splice::lapses_at(hit)));
    }
    let said = match outcome {
        Outcome::Failed(why) => why,
        Outcome::Reply { text, stop, .. } if stop == "refusal" => text,
        _ => return None,
    };
    let own: Vec<&str> = own
        .map(|phrases| phrases.iter().map(String::as_str).collect())
        .unwrap_or_default();
    let phrases: &[&str] = if own.is_empty() {
        DEFAULT_LIMIT_PHRASES
    } else {
        &own
    };
    let mut hit = infer_limit(said, phrases)?;
    // The words carry no clock: a wait they name runs from now.
    hit.observed_at = crate::usage_splice::unix_now();
    (hit.continuable != Some(false) && hit.kind != Some(LimitKind::ContextWindow))
        .then(|| (said.clone(), crate::usage_splice::lapses_at(&hit)))
}

/// What the next member is told: the task as it was given, and that a previous agent stopped, what it last said, and that its work may
/// already be on disk.
fn started_over(text: &str, from: &str, said: &str) -> String {
    let last: String = said.chars().take(LAST_WORDS).collect();
    let cut = if said.chars().count() > LAST_WORDS {
        "..."
    } else {
        ""
    };
    format!(
        "{text}\n\n[Another agent began it, the folder may hold half the work, read `git status` and `git log` first. \
         That agent ({from}) stopped when its usage ran out; its last message was: {last}{cut}]"
    )
}

/// A task a role gave that ended because its agent ran out of usage starts again on the next member of the role, once for each member:
/// the same task with a note of where the first agent stopped. It keeps its id; its `served` says the member and the attempt. With no
/// member left, or with `retry_task` off, the task ends as the first attempt did.
fn again(
    (engine, session, child): (&Arc<Engine>, &Arc<Session>, &Arc<Child>),
    run: &mut super::role::Run,
    (folder, text): (&Path, &str),
    choice: &mut Choice,
    mut outcome: Outcome,
) -> Outcome {
    while run.retry && !child.cancelled() {
        let Some((said, until)) = limit_of(&outcome, run.phrases.as_deref()) else {
            break;
        };
        // The next task of any role must not be given the member that just ran out.
        if let Some(host) = engine.host() {
            host.note_limit(&run.seat.id, until);
        }
        // The agent that stopped is gone before the next starts.
        if let Some(link) = lock(&child.link).take() {
            link.close();
        }
        *lock(&child.session) = None;
        // Its seat goes with it, before the next member is counted.
        run.ticket = None;
        let pick = match super::role::next(engine, session, run) {
            Ok(pick) => pick,
            Err(why) => {
                outcome = Outcome::Failed(format!(
                    "{} ran out of usage and no other member of the role {} can take the task: {why}",
                    run.seat.id, run.role
                ));
                break;
            }
        };
        let from = core::mem::replace(&mut run.seat, pick.seat).id;
        run.tried.push(run.seat.id.clone());
        run.attempt += 1;
        run.phrases = pick.phrases;
        run.ticket = pick.ticket;
        choice.model.clone_from(&run.seat.model);
        choice.effort.clone_from(&run.seat.effort);
        choice.account.clone_from(&run.seat.account);
        choice.profile.clone_from(&run.seat.profile);
        *lock(&child.source) = run.seat.agent.clone();
        child.serve(run.served());
        let _ = session.store.update_status(
            &child.task,
            TaskState::Working,
            Some(note(&format!(
                "attempt {}: {from} ran out of usage; the role {} gave the task to {}",
                run.attempt, run.role, run.seat.id
            ))),
        );
        tell_served(session, child);
        outcome = drive(
            engine,
            session,
            child,
            (folder, &started_over(text, &from, &said)),
            choice,
        );
    }
    outcome
}

/// Tells the client which member has the task now, in the task's metadata as `task_status` has it.
fn tell_served(session: &Session, child: &Child) {
    let (Some(conn), Some(parent)) = (session.conn(), session.session_id()) else {
        return;
    };
    let Some(task) = patched(session, child) else {
        return;
    };
    conn.notify(
        json!({"sessionId": parent, "taskId": child.task, "event": {"task": task}}),
        false,
    );
}

/// The task as the store holds it, with the member and attempt a role gave it.
fn patched(session: &Session, child: &Child) -> Option<Value> {
    let mut task = serde_json::to_value(session.store.snapshot(&child.task)?).ok()?;
    if let Some(served) = child.served() {
        if !task["metadata"].is_object() {
            task["metadata"] = json!({});
        }
        task["metadata"]["source"] = json!(child.source());
        task["metadata"]["served"] = served;
    }
    Some(task)
}

/// The options a key may choose among: the one-time allow and the refusals of `options`.
fn once_options(options: &Value) -> Value {
    Value::Array(
        options
            .as_array()
            .into_iter()
            .flatten()
            .filter(|option| {
                option["kind"]
                    .as_str()
                    .is_some_and(|kind| kind == "allow_once" || kind.starts_with("reject"))
            })
            .cloned()
            .collect(),
    )
}

/// What the agent is told of a key's answer to its question: the option the key chose when the agent offered it, else a cancel.
fn chosen(params: &Value, answer: Option<Value>) -> Value {
    let outcome = answer.as_ref().map(|answer| &answer["outcome"]);
    let option = outcome
        .filter(|outcome| outcome["outcome"] == "selected")
        .map(|outcome| &outcome["optionId"])
        .filter(|option| {
            params["options"]
                .as_array()
                .is_some_and(|offered| offered.iter().any(|offer| &offer["optionId"] == *option))
        });
    match option {
        Some(option) => json!({"outcome": {"outcome": "selected", "optionId": option}}),
        None => json!({"outcome": {"outcome": "cancelled"}}),
    }
}

/// Tells the client what the task's own session spent, in the task's metadata, as the usage log has it. Its own figures only:
/// a task that started others has theirs under them, so a sum over the lineage counts each once. Nothing is told for a task whose
/// agent reported none, which the client reads as not reported.
fn tell_usage(engine: &Engine, session: &Session, child: &Child) {
    let (Some(conn), Some(parent), Some(own), Some(host)) = (
        session.conn(),
        session.session_id(),
        lock(&child.session).clone(),
        engine.host(),
    ) else {
        return;
    };
    let Some(spent) = host.usage_of(&child.source(), &own) else {
        return;
    };
    let Some(mut task) = patched(session, child) else {
        return;
    };
    let mut usage = serde_json::Map::new();
    for (from, to) in [
        ("input", "input"),
        ("output", "output"),
        ("cache_read", "cacheRead"),
        ("cache_write", "cacheWrite"),
        ("cost_micro_usd", "costMicroUsd"),
    ] {
        if let Some(value) = spent.get(from) {
            usage.insert(to.to_owned(), value.clone());
        }
    }
    task["metadata"]["usage"] = Value::Object(usage);
    conn.notify(
        json!({"sessionId": parent, "taskId": child.task, "event": {"task": task}}),
        false,
    );
}

fn note(text: &str) -> Message {
    Message::text(Role::Agent, format!("note-{}", text.len()), text)
}

fn settle(session: &Session, child: &Child, outcome: Outcome) {
    let store = &session.store;
    let task = &child.task;
    let ended = match outcome {
        Outcome::Cancelled => return,
        Outcome::Reply {
            text, stop, cut, ..
        } => {
            if !text.is_empty() {
                let artifact = Artifact {
                    artifact_id: "result".to_owned(),
                    name: Some("result".to_owned()),
                    parts: vec![Part::text(text)],
                    ..Artifact::default()
                };
                let _ = store.add_artifact(task, artifact, false, true);
            }
            let mut said = Vec::new();
            if stop != "end_turn" {
                said.push(format!("the agent stopped: {stop}"));
            }
            if cut {
                said.push("the reply was cut at history_bytes".to_owned());
            }
            let message = (!said.is_empty()).then(|| note(&said.join("; ")));
            store.update_status(task, TaskState::Completed, message)
        }
        Outcome::Failed(why) => store.update_status(task, TaskState::Failed, Some(note(&why))),
        Outcome::Rejected(why) => store.update_status(task, TaskState::Rejected, Some(note(&why))),
    };
    // A task cancelled meanwhile is already over, and says so.
    drop(ended);
}

fn drive(
    engine: &Arc<Engine>,
    session: &Arc<Session>,
    child: &Arc<Child>,
    (folder, text): (&Path, &str),
    choice: &Choice,
) -> Outcome {
    // A cancel that came before the thread did has already ended the task.
    if session
        .store
        .snapshot(&child.task)
        .is_none_or(|task| task.status.state.is_terminal())
    {
        return Outcome::Cancelled;
    }
    let _ = session
        .store
        .update_status(&child.task, TaskState::Working, None);
    let (Some(conn), Some(host)) = (session.conn(), engine.host()) else {
        return Outcome::Failed("the delegating connection has ended".to_owned());
    };
    if engine
        .source(&child.source())
        .is_some_and(|source| source.remote.is_some())
    {
        return super::remote::drive(engine, session, child, text, choice.workspace.as_deref());
    }
    let context = ChildContext {
        principal: conn.principal().clone(),
        roots: conn.roots().to_vec(),
        depth: conn.depth() + 1,
        parent_session: session.session_id(),
    };
    let link = match host.open(&child.source(), context) {
        Ok(link) => Arc::new(link),
        Err(error) => {
            return Outcome::Failed(format!("{} could not be opened: {error}", child.source()));
        }
    };
    *lock(&child.link) = Some(Arc::clone(&link));
    if child.cancelled() {
        return Outcome::Cancelled;
    }
    let mut work = Work {
        engine,
        session,
        child,
        link,
        choice,
        next: 0,
        reply: String::new(),
        cut: false,
        cancelled_at: None,
    };
    match work.exchange(folder, text) {
        Ok(outcome) | Err(outcome) => outcome,
    }
}

/// What a task's agent is sent in `initialize`: the account, profile and loadout the task chose, under the keys its entry's host
/// reads, and nothing else about the person.
fn initialize_params(choice: &Choice) -> Value {
    let mut meta = serde_json::Map::new();
    for (key, value) in [
        (crate::ACCOUNT_META, &choice.account),
        (crate::profile::hosted::PROFILE_META, &choice.profile),
        (crate::profile::hosted::LOADOUT_META, &choice.loadout),
    ] {
        if let Some(value) = value {
            meta.insert(key.to_owned(), json!(value));
        }
    }
    let mut initialize = json!({
        "protocolVersion": 1,
        "clientCapabilities": {},
        "clientInfo": {"name": format!("{}-delegate", canoa::brand::PROGRAM), "version": env!("CARGO_PKG_VERSION")},
    });
    if !meta.is_empty() {
        initialize["_meta"] = Value::Object(meta);
    }
    initialize
}

/// The host as the ACP client of a task's agent.
struct Work<'a> {
    engine: &'a Arc<Engine>,
    session: &'a Arc<Session>,
    child: &'a Arc<Child>,
    link: Arc<Link>,
    choice: &'a Choice,
    next: u64,
    reply: String,
    cut: bool,
    cancelled_at: Option<Instant>,
}

impl Work<'_> {
    fn exchange(&mut self, folder: &Path, text: &str) -> Result<Outcome, Outcome> {
        // The account, profile and loadout are the entry's to accept: its host refuses one it does not offer, and the task then
        // ends saying so.
        self.call("initialize", initialize_params(self.choice))?;
        let opened = self.call(
            "session/new",
            json!({"cwd": folder.to_string_lossy(), "mcpServers": []}),
        )?;
        let Some(id) = opened
            .get("sessionId")
            .and_then(Value::as_str)
            .map(str::to_owned)
        else {
            return Err(Outcome::Failed("the agent opened no session".to_owned()));
        };
        *lock(&self.child.session) = Some(id.clone());
        let modes = privilege::modes_of(&opened);
        // A mode id means something only to the kind of agent that named it: `auto` of one provider is not another's.
        let same_kind = match (self.session.conn(), self.engine.host()) {
            (Some(conn), Some(host)) => {
                let (parent, child) = (host.kind(conn.entry()), host.kind(&self.child.source()));
                parent.is_some() && parent == child
            }
            _ => false,
        };
        // A run has no parent: the access of the profile its member names gives the mode.
        let wanted = if let Some(rule) = self.session.run() {
            rule.mode(self.choice.profile.as_deref(), &modes.available)
                .map_err(Outcome::Rejected)?
        } else {
            let parent = self.session.mode().filter(|_| same_kind);
            Some(
                privilege::choose_mode(parent.as_deref(), &modes.available)
                    .map_err(Outcome::Rejected)?,
            )
        };
        if let Some(wanted) = wanted
            && modes.current.as_deref() != Some(wanted.as_str())
        {
            self.set_mode(&modes, &id, &wanted)?;
        }
        for (category, wanted, what) in [
            ("model", &self.choice.model, "model"),
            ("thought_level", &self.choice.effort, "effort"),
        ] {
            if let Some(wanted) = wanted {
                self.choose(&opened, &id, (category, what), wanted)?;
            }
        }
        let turn = self.call(
            "session/prompt",
            json!({"sessionId": id, "prompt": [{"type": "text", "text": text}]}),
        )?;
        let stop = turn
            .get("stopReason")
            .and_then(Value::as_str)
            .unwrap_or("end_turn")
            .to_owned();
        if self.child.cancelled() {
            return Ok(Outcome::Cancelled);
        }
        if stop == "cancelled" {
            return Ok(Outcome::Failed("the agent cancelled its turn".to_owned()));
        }
        Ok(Outcome::Reply {
            text: core::mem::take(&mut self.reply),
            stop,
            cut: self.cut,
            limit: turn
                .get("_meta")
                .and_then(|meta| meta.get(LIMIT_META_KEY))
                .and_then(|hit| serde_json::from_value(hit.clone()).ok())
                .map(Box::new),
        })
    }

    /// Sets the model or effort the task was asked for, when the agent's session lists it; the task is refused, naming it, when the
    /// agent does not, and never runs on another.
    fn choose(
        &mut self,
        opened: &Value,
        session: &str,
        (category, what): (&str, &str),
        wanted: &str,
    ) -> Result<(), Outcome> {
        let Some((option, values)) = privilege::option_of(opened, category) else {
            return Err(Outcome::Rejected(format!(
                "{} lists no {what} to choose, so {what} {wanted:?} was not set",
                self.child.source()
            )));
        };
        if !values.iter().any(|value| value == wanted) {
            return Err(Outcome::Rejected(format!(
                "{what} {wanted:?} is not one {} offers (it offers: {})",
                self.child.source(),
                values.join(", ")
            )));
        }
        match self.call(
            "session/set_config_option",
            json!({"sessionId": session, "configId": option, "value": wanted}),
        ) {
            Ok(_) => Ok(()),
            Err(Outcome::Failed(why)) => Err(Outcome::Rejected(format!(
                "the agent would not take the {what} {wanted:?}: {why}"
            ))),
            Err(other) => Err(other),
        }
    }

    fn set_mode(&mut self, modes: &Modes, session: &str, wanted: &str) -> Result<(), Outcome> {
        let (method, params) = if modes.set_mode {
            (
                "session/set_mode",
                json!({"sessionId": session, "modeId": wanted}),
            )
        } else if let Some(option) = &modes.option {
            (
                "session/set_config_option",
                json!({"sessionId": session, "configId": option, "value": wanted}),
            )
        } else {
            return Err(Outcome::Rejected(
                "the agent offers no way to set its mode".to_owned(),
            ));
        };
        match self.call(method, params) {
            Ok(_) => Ok(()),
            Err(Outcome::Failed(why)) => Err(Outcome::Rejected(format!(
                "the agent would not take the mode {wanted}: {why}"
            ))),
            Err(other) => Err(other),
        }
    }

    /// Sends a request and reads until its answer, serving what the agent asks meanwhile.
    fn call(&mut self, method: &str, params: Value) -> Result<Value, Outcome> {
        self.next += 1;
        let id = self.next;
        let request = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        if !send(&self.link, &request) {
            return Err(self.lost());
        }
        loop {
            if self.child.cancelled() {
                let since = *self.cancelled_at.get_or_insert_with(Instant::now);
                if since.elapsed() > GRACE {
                    return Err(Outcome::Cancelled);
                }
            }
            match self.link.receive(Some(POLL)) {
                Ok(Some(bytes)) => {
                    let Ok(message) = serde_json::from_slice::<Value>(&bytes) else {
                        continue;
                    };
                    if message.get("method").is_some() {
                        self.incoming(&message);
                    } else if message.get("id") == Some(&json!(id)) {
                        return match message.get("error") {
                            Some(error) => Err(Outcome::Failed(format!(
                                "{method} failed: {}",
                                error
                                    .get("message")
                                    .and_then(Value::as_str)
                                    .unwrap_or("an error")
                            ))),
                            None => Ok(message.get("result").cloned().unwrap_or(Value::Null)),
                        };
                    }
                }
                Ok(None) | Err(LinkError::Ended | LinkError::TooLong { .. }) => {
                    return Err(self.lost());
                }
                Err(LinkError::Timeout) => {}
            }
        }
    }

    fn lost(&self) -> Outcome {
        if self.child.cancelled() {
            Outcome::Cancelled
        } else {
            Outcome::Failed("the agent's connection ended".to_owned())
        }
    }

    /// What the agent sent on its own: an update to keep, or a request to answer.
    fn incoming(&mut self, message: &Value) {
        let method = message.get("method").and_then(Value::as_str).unwrap_or("");
        let id = message.get("id").cloned();
        match (method, id) {
            ("session/update", None) => self.record(&message["params"]["update"]),
            ("session/request_permission", Some(id)) => self.permission(&id, &message["params"]),
            (_, Some(id)) => {
                let refusal = json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601,
                    "message": "this host gives a delegated task no files, terminal or other request of its own"}});
                send(&self.link, &refusal);
            }
            _ => {}
        }
    }

    fn record(&mut self, update: &Value) {
        let limit = self.engine.config.history_bytes;
        self.child.keep(update.to_string(), limit);
        // The kind is the agent's word: one that is not a plain name is recorded as `update`, so no row holds its text.
        let kind = update
            .get("sessionUpdate")
            .and_then(Value::as_str)
            .filter(|kind| {
                (1..=64).contains(&kind.len())
                    && kind
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
            })
            .unwrap_or("update");
        *lock(&self.child.activity) = Some((kind.to_owned(), crate::run::clock::now_ms()));
        if let (Some(conn), Some(session)) = (self.session.conn(), self.session.session_id()) {
            conn.notify(
                json!({"sessionId": session, "taskId": self.child.task, "update": update}),
                true,
            );
        }
        if update.get("sessionUpdate").and_then(Value::as_str) == Some("agent_message_chunk")
            && let Some(text) = update
                .pointer("/content/text")
                .and_then(Value::as_str)
                .filter(|_| update.pointer("/content/type") == Some(&json!("text")))
        {
            let room = limit.saturating_sub(self.reply.len());
            if text.len() <= room {
                self.reply.push_str(text);
            } else {
                let mut end = room;
                while !text.is_char_boundary(end) {
                    end -= 1;
                }
                self.reply.push_str(&text[..end]);
                self.cut = true;
            }
        }
    }

    /// Tells the client this task asks for another machine's agent, as its state was told.
    fn mark_remote(&self) {
        let (Some(conn), Some(session), Some(mut task)) = (
            self.session.conn(),
            self.session.session_id(),
            self.session
                .store
                .snapshot(&self.child.task)
                .and_then(|task| serde_json::to_value(task).ok()),
        ) else {
            return;
        };
        task["metadata"]["remote"] = json!(true);
        conn.notify(
            json!({"sessionId": session, "taskId": self.child.task, "event": {"task": task}}),
            false,
        );
    }

    /// Passes a question of the task's agent to the key that handed the task over: no person of this host's is at the other end
    /// of it, so the task waits as `INPUT_REQUIRED` and the key answers with a message of its own. Only an option the agent
    /// offered, or a cancel, reaches the agent.
    fn key_permission(&mut self, id: &Value, params: &Value) {
        let waiting = Waiting::new();
        *lock(&self.child.question) = Some(Arc::clone(&waiting));
        let mut asked = Message::text(
            Role::Agent,
            format!("question-{}", self.next),
            format!("waiting for the caller: {}", self.child.title),
        );
        // The key is offered a single allow and the refusals, never an "always": that is written into the person's settings by
        // some agents, and no key may widen what this host's person has set.
        let offered = once_options(&params["options"]);
        let params = &json!({"toolCall": params["toolCall"], "options": offered});
        asked.parts.push(Part::data(params.clone()));
        let store = &self.session.store;
        let _ = store.update_status(&self.child.task, TaskState::InputRequired, Some(asked));
        let (child, engine) = (self.child, self.engine);
        let answer = waiting.wait(&|| child.cancelled() || engine.stopped(), QUESTION_WAIT);
        *lock(&self.child.question) = None;
        let _ = store.update_status(&self.child.task, TaskState::Working, None);
        send(
            &self.link,
            &json!({"jsonrpc": "2.0", "id": id, "result": chosen(params, answer)}),
        );
    }

    /// Passes a question of the task's agent to the person on the delegating session's connection. The task reads as waiting on
    /// the person until they answer; no answer, or a connection that ends first, cancels the question.
    fn permission(&mut self, id: &Value, params: &Value) {
        // A run's holder is asked as a key from another machine is: through the task's state, never a person's card.
        if self.session.is_remote() || self.session.run().is_some() {
            return self.key_permission(id, params);
        }
        let mut task = json!({"taskId": self.child.task, "title": self.child.title, "source": self.child.source()});
        // A question that came up from an agent on another machine, through a task of this host's own, stays one: the card's
        // task is this one, so it is marked too.
        if params["_meta"][META]["remote"] == json!(true) {
            task["remote"] = json!(true);
            self.mark_remote();
        }
        let store = &self.session.store;
        let _ = store.update_status(
            &self.child.task,
            TaskState::InputRequired,
            Some(note(&format!(
                "waiting for the person: {}",
                self.child.title
            ))),
        );
        let asked = match (self.session.conn(), self.session.session_id()) {
            (Some(conn), Some(session)) => {
                let child = self.child;
                let engine = self.engine;
                conn.ask(&session, &task, params.clone(), &|| {
                    child.cancelled() || engine.stopped()
                })
            }
            _ => None,
        };
        let _ = store.update_status(&self.child.task, TaskState::Working, None);
        let result = asked
            .filter(Value::is_object)
            .unwrap_or_else(|| json!({"outcome": {"outcome": "cancelled"}}));
        send(
            &self.link,
            &json!({"jsonrpc": "2.0", "id": id, "result": result}),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::{Choice, Outcome, chosen, initialize_params, limit_of};
    use coqui_acp_api::{LimitHit, LimitKind};
    use serde_json::json;

    fn refused(text: &str, limit: Option<LimitHit>) -> Outcome {
        Outcome::Reply {
            text: text.to_owned(),
            stop: "refusal".to_owned(),
            cut: false,
            limit: limit.map(Box::new),
        }
    }

    #[test]
    fn a_limit_the_agent_reported_decides_without_its_words_and_says_when_it_lifts() {
        // Words no phrase matches: only what the agent reported says it was a limit.
        let mut hit = LimitHit::new(10).kind(LimitKind::UsageQuota);
        hit.resets_at = Some(500);
        let said = limit_of(&refused("Not today.", Some(hit)), None);
        assert_eq!(said, Some(("Not today.".to_owned(), Some(500))));
        // The same words with no report are not read as one.
        assert_eq!(limit_of(&refused("Not today.", None), None), None);
        // A limit that follows the work, or one the harness says does not follow the member, is not one another member helps with.
        let window = LimitHit::new(10).kind(LimitKind::ContextWindow);
        assert_eq!(limit_of(&refused("Too long.", Some(window)), None), None);
        let stays = LimitHit::new(10).continuable(false);
        assert_eq!(limit_of(&refused("A budget.", Some(stays)), None), None);
        // Words that name a limit are still read when the agent reported none.
        let phrased = limit_of(&refused("You have hit your usage limit.", None), None);
        assert_eq!(
            phrased.map(|(said, _)| said).as_deref(),
            Some("You have hit your usage limit.")
        );
        // A wait the words name runs from now, not from the clock's zero.
        let now = crate::usage_splice::unix_now();
        let (_, until) = limit_of(
            &refused("rate limit reached, try again in 5 hours", None),
            None,
        )
        .expect("a limit");
        let until = until.expect("a time");
        assert!(
            (now + 5 * 3600 - 5..=now + 5 * 3600 + 5).contains(&until),
            "{until}"
        );
        // A turn that ended well is no limit, whatever it carries.
        let fine = Outcome::Reply {
            text: "done".to_owned(),
            stop: "end_turn".to_owned(),
            cut: false,
            limit: Some(Box::new(LimitHit::new(10))),
        };
        assert_eq!(limit_of(&fine, None), None);
    }

    #[test]
    fn the_account_profile_and_loadout_a_task_chose_reach_its_agents_initialize_and_nothing_else_does()
     {
        let none = initialize_params(&Choice::default());
        assert!(none.get("_meta").is_none(), "{none}");
        let chosen = initialize_params(&Choice {
            account: Some("work".to_owned()),
            profile: Some("review".to_owned()),
            loadout: Some("strict".to_owned()),
            model: Some("fast".to_owned()),
            workspace: Some("/elsewhere".to_owned()),
            ..Choice::default()
        });
        let meta = chosen["_meta"].as_object().expect("a _meta");
        assert_eq!(meta[crate::ACCOUNT_META], "work");
        assert_eq!(meta[crate::profile::hosted::PROFILE_META], "review");
        assert_eq!(meta[crate::profile::hosted::LOADOUT_META], "strict");
        // The model is chosen once its session is open, and a workspace is for another machine: neither is in `initialize`.
        assert_eq!(meta.len(), 3, "{chosen}");
        assert_eq!(chosen["method"], json!(null));
    }

    #[test]
    fn a_key_answers_with_an_option_the_agent_offered_or_it_is_a_cancel() {
        let asked = json!({"options": [{"optionId": "yes"}, {"optionId": "no"}]});
        let picked = |id: &str| Some(json!({"outcome": {"outcome": "selected", "optionId": id}}));
        let cancelled = json!({"outcome": {"outcome": "cancelled"}});
        assert_eq!(
            chosen(&asked, picked("yes")),
            json!({"outcome": {"outcome": "selected", "optionId": "yes"}})
        );
        assert_eq!(chosen(&asked, picked("everything")), cancelled);
        assert_eq!(chosen(&asked, None), cancelled);
        assert_eq!(
            chosen(&asked, Some(json!({"outcome": "selected"}))),
            cancelled
        );
        assert_eq!(chosen(&json!({}), picked("yes")), cancelled);
    }
}
