//! A task's work: a normal host session of the task's source, opened with [`crate::Local`], driven by the host as an ACP client.
//! It is given the folder as its working directory, no files or terminal of the host's, and one prompt: the task's text. Its
//! reply becomes the task's `result` artifact. Everything it asks of the person goes to the delegating session's connection.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "locks, threads and the clock are std's"
)]

use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use coqui_a2a::error::A2aError;
use coqui_a2a::model::{Artifact, Message, Part, Role, TaskState};
use coqui_a2a::tasks::TaskStore;
use coqui_acp_api::{
    FailureKind, LIMIT_META_KEY, LimitHit, LimitKind, Source, TurnFailure, limit_kind_of,
};
use coqui_acp_harness::acp::CHILD_META_KEY;
use coqui_acp_history::{Body, Document};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::choice::Choice;
use super::privilege::{self, Modes};
use super::task_tools::{self, Given, Takes, steers};
use super::{
    ChildContext, Conn, Engine, Host, META, Reservation, Session, TaskEnv, TaskServer, Waiting,
    lock,
};
use crate::background::{self, Open, Watch};
use crate::config::RoleMember;
use crate::local::{Link, LinkError};
use crate::profile::{APPROVALS_AT_START, PROFILE_META};
use crate::roles::switch::{self, CONTINUE};
use crate::run::runner::{self, Heading};

mod steer;
mod waiting;

/// The lines of a profile report. Only what a guard is known by; the rest of each line is left unread.
#[derive(Deserialize)]
struct ReportLines {
    #[serde(default)]
    items: Vec<ReportLine>,
}

#[derive(Deserialize)]
struct ReportLine {
    #[serde(default)]
    key: String,
    #[serde(default)]
    state: String,
}

/// The kind of an entry whose program says what background work it has open.
const CLAUDE_KIND: &str = "harness:claude";

/// How long a task's agent has to end its turn after it was told to cancel, before its process is ended.
pub(crate) const GRACE: Duration = Duration::from_secs(3);
/// How long a read waits before it looks up to see whether the task was cancelled.
const POLL: Duration = Duration::from_millis(100);
/// How long a key from another machine has to answer what a task of its own asks, before the question is cancelled.
const QUESTION_WAIT: Duration = Duration::from_secs(900);

/// What a task's work came to.
pub(crate) enum Outcome {
    /// The agent ended its turn, with this reply: what it said after its last tool call, cut at the history limit when `cut`.
    Reply {
        text: String,
        /// All it said in the turn, a blank line at each tool call, when that is more than the reply.
        all: Option<String>,
        stop: String,
        cut: bool,
        /// What the turn answered, when it was not the task's first. Boxed to keep this enum small: it is an error type too.
        heading: Box<Heading>,
        /// What the agent said of the limit that ended its turn, in the answer's `_meta`, when it said.
        limit: Option<Box<LimitHit>>,
    },
    /// A limit that another member helps with ended the work: what the agent had written before it, without the limit's own
    /// words.
    Limited {
        progress: String,
        hit: Box<LimitHit>,
    },
    /// The agent ended its turn having said nothing and called no tool since the message: it was not acted on.
    Silent,
    /// The task was cancelled; the store has said so.
    Cancelled,
    /// The work failed.
    Failed(String),
    /// The turn failed and the agent said why; `reported` is the limit it said beside that, when it did.
    TurnFailed {
        failure: Box<TurnFailure>,
        reported: Option<Box<LimitHit>>,
    },
    /// The task was refused after its session opened: no mode could be given it.
    Rejected(String),
}

/// What the task's agent said in its turn, in the parts its tool calls divide it into: the last is the reply.
#[derive(Clone, Default)]
struct Said {
    parts: Vec<Stretch>,
    /// Whether a tool call ended the last part, so that the next words begin another.
    closed: bool,
    bytes: usize,
    /// Whether the last part was cut.
    cut: bool,
    /// The message and thought chunks heard in the turn, which is how a limit names its own.
    chunks: u32,
    /// Whether the agent called a tool or asked to in the turn.
    acted: bool,
}

/// What Claude Code writes by itself where a message of its session had no answer; nothing the agent said.
const NO_ANSWER: &str = "No response requested.";

/// What was said between two tool calls, and each chunk of it: its place in the turn, its message and its length.
#[derive(Clone, Default)]
struct Stretch {
    text: String,
    chunks: Vec<(u32, Option<String>, usize)>,
}

impl Said {
    /// Takes `text` of the agent's message. No part is over `limit` bytes, and the oldest parts go when all of them are.
    fn hear(&mut self, text: &str, message: Option<&str>, limit: usize) {
        let at = self.chunks;
        self.chunks += 1;
        if self.closed || self.parts.is_empty() {
            self.parts.push(Stretch::default());
            self.closed = false;
            self.cut = false;
        }
        let Some(part) = self.parts.last_mut() else {
            return;
        };
        let mut end = limit.saturating_sub(part.text.len()).min(text.len());
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        part.text.push_str(&text[..end]);
        part.chunks.push((at, message.map(str::to_owned), end));
        self.cut |= end < text.len();
        self.bytes += end;
        while self.bytes > limit && self.parts.len() > 1 {
            self.bytes -= self.parts.remove(0).text.len();
        }
    }

    /// A tool call: what is said next is another part.
    fn tool(&mut self) {
        self.closed = true;
        self.acted = true;
    }

    /// Whether the agent neither said anything nor acted in the turn.
    fn silent(&self) -> bool {
        !self.acted
            && self
                .parts
                .iter()
                .all(|part| matches!(part.text.trim(), "" | NO_ANSWER))
    }

    /// A chunk of thought or of a subagent's, which counts among the chunks a limit names.
    fn thought(&mut self) {
        self.chunks += 1;
    }

    /// What [`Self::take`] would give as the reply.
    fn reply(&self) -> &str {
        if self.closed {
            return "";
        }
        self.last()
    }

    /// What was said last.
    fn last(&self) -> &str {
        self.parts.last().map_or("", |part| part.text.as_str())
    }

    /// Takes out the words that are the limit's own: the chunks `hit` names and its text, and, where it names no chunk of a
    /// limit that was read from the words, each line of the last part that names it.
    fn without(&mut self, hit: &LimitHit, phrases: Option<&[String]>) {
        let mut named = false;
        let parts = self.parts.len();
        for (place, part) in self.parts.iter_mut().enumerate() {
            let mut from = 0;
            let mut kept = String::new();
            for (at, message, length) in &part.chunks {
                let text = part.text.get(from..from + length).unwrap_or_default();
                from += length;
                if hit.text_indexes.contains(at)
                    || message.as_ref().is_some_and(|id| hit.text_ids.contains(id))
                {
                    named = true;
                } else {
                    kept.push_str(text);
                }
            }
            part.text = kept;
            part.chunks.clear();
            // Whole lines first: with its phrase gone, the rest of a line no longer names the limit.
            if place + 1 == parts && !named && hit.source == Source::Inferred {
                part.text = without_limit_lines(&part.text, phrases);
            }
            if let Some(words) = hit.text.as_deref().map(str::trim)
                && !words.is_empty()
            {
                part.text = part.text.replace(words, "");
            }
        }
    }

    /// The reply, whether it was cut, and all that was said when that is more than the reply. Nothing is left.
    fn take(&mut self) -> (String, bool, Option<String>) {
        let taken = core::mem::take(self);
        let mut parts = taken.parts;
        // Nothing said after the last tool call: there is no reply, whatever was said before it.
        let unsaid = taken.closed || parts.last().is_some_and(|part| part.text.trim().is_empty());
        parts.retain(|part| !part.text.trim().is_empty());
        let all = (parts.len() > 1 || unsaid && !parts.is_empty()).then(|| {
            let each: Vec<&str> = parts.iter().map(|part| part.text.trim_end()).collect();
            each.join("\n\n")
        });
        let reply = if unsaid {
            None
        } else {
            parts.pop().map(|part| part.text)
        };
        (reply.unwrap_or_default(), taken.cut, all)
    }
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

mod handover;
pub(crate) use handover::{Arrival, Fate};

/// The most prompts a run's holder may queue behind a turn.
const MAX_QUEUED: usize = 16;
/// The key of a question's status message, said again while it waits, that carries the report the agent made meanwhile.
pub(crate) const REPORT: &str = "report";

/// What the task's agent waits on: a permission its tool asked, or a question it asked through `canoa-task`'s `ask`.
pub(crate) struct Asked {
    /// The id of the status message that asked it, which an answer names.
    pub(crate) id: String,
    pub(crate) kind: AskedKind,
    pub(crate) waiting: Arc<Waiting>,
    /// The status message that asks it, which the task carries while it waits.
    pub(crate) message: Message,
}

/// What kind of question, and the options an answer may name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum AskedKind {
    /// A permission: its option ids (allow once and the refusals).
    Permission { options: Vec<String> },
    /// A question of the agent's: its words, and the options it gave, none for one answered in words.
    Ask {
        question: String,
        options: Vec<String>,
    },
}

/// A question the agent asked through `ask`, or a permission of its, that it went on without the answer of: the wait passed,
/// or the call ended first. The task's metadata lists these, and an answer that comes to one is the agent's next prompt.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Unanswered {
    pub(crate) id: String,
    pub(crate) question: String,
    #[serde(default)]
    pub(crate) options: Vec<String>,
    /// It was a permission, refused when nobody answered it.
    #[serde(default, skip_serializing_if = "core::ops::Not::not")]
    pub(crate) permission: bool,
}

impl Unanswered {
    /// The words that give the agent `answer` once it has gone on: they quote the question, which may be turns behind it.
    pub(crate) fn prompt(&self, answer: &str) -> String {
        let quoted: Vec<String> = self
            .question
            .lines()
            .map(|line| format!("> {line}"))
            .collect();
        let what = if self.permission {
            format!(
                "Your request {} for permission was refused, as nobody answered it",
                self.id
            )
        } else {
            format!("You asked {} and went on without its answer", self.id)
        };
        format!(
            "{what}:\n{}\nWhat whoever holds this run says to it now:\n{answer}",
            quoted.join("\n")
        )
    }
}

/// Where an answer that was taken goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Reached {
    /// To the call that waits for it: it is that call's result, or that permission's, and `Arrival` says when the agent has it.
    Waiting(Arc<Arrival>),
    /// The agent had gone on: it is queued as a prompt, `with_report` as [`Child::queue`] says.
    Prompt { with_report: bool },
}

/// An answer a run's holder gives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Answer {
    /// Words (`task --send`).
    Text(String),
    /// One of the options (`task --answer`).
    Option(String),
}

/// An option of a permission as the agent offered it: its id is all a question keeps.
#[derive(serde::Deserialize)]
struct Offered {
    #[serde(rename = "optionId")]
    option_id: String,
}

/// The most characters kept of the title of a tool call refused with nobody asked, and the most such titles of a task.
const REFUSED_CHARS: usize = 200;
const MAX_REFUSED: usize = 50;
/// The `_meta` key of a permission answer that carries the client's words for the agent.
const REFUSAL_META: &str = "dev.boriken.coqui.acp/refusal";

/// What a permission request says of the call it is about and of its answers, as far as a refusal needs it.
#[derive(Default, serde::Deserialize)]
struct PermissionAsked {
    #[serde(default, rename = "toolCall")]
    tool_call: AskedCall,
    #[serde(default)]
    options: Vec<AskedOption>,
}

#[derive(Default, serde::Deserialize)]
struct AskedCall {
    title: Option<String>,
}

#[derive(serde::Deserialize)]
struct AskedOption {
    #[serde(rename = "optionId")]
    option_id: String,
    #[serde(default)]
    kind: String,
}

/// The answer to a permission nobody was asked about: the refusal, or a cancel where the agent offers none, with the words
/// for a harness that gives its agent words of the client's with a refusal.
#[derive(serde::Serialize)]
struct Unasked<'a> {
    outcome: UnaskedOutcome<'a>,
    #[serde(rename = "_meta")]
    meta: BTreeMap<&'static str, UnaskedWords<'a>>,
}

#[derive(serde::Serialize)]
struct UnaskedOutcome<'a> {
    outcome: &'static str,
    #[serde(rename = "optionId", skip_serializing_if = "Option::is_none")]
    option_id: Option<&'a str>,
}

#[derive(serde::Serialize)]
struct UnaskedWords<'a> {
    message: &'a str,
}

/// An answer that chose an option, as ACP's permission answer and A2A's data part write it.
#[derive(serde::Serialize)]
struct Selected<'a> {
    outcome: SelectedOutcome<'a>,
}

#[derive(serde::Serialize)]
struct SelectedOutcome<'a> {
    outcome: &'static str,
    #[serde(rename = "optionId")]
    option_id: &'a str,
}

fn not_offered(option: &str, options: &[String]) -> String {
    format!(
        "{option:?} is not an option of the question (it offers: {})",
        options.join(", ")
    )
}

/// The option an answer to a question of the agent's takes, when the question offers it.
fn offered(option: String, options: &[String]) -> Result<String, String> {
    if options.contains(&option) {
        Ok(option)
    } else if options.is_empty() {
        Err("the question offers no options: answer it in words".to_owned())
    } else {
        Err(not_offered(&option, options))
    }
}

/// What came of words given to [`Child::queue`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Taken {
    /// The agent has the task tools, so a report's answer brings it the words.
    pub(crate) tooled: bool,
    /// The same words already waited: they were not queued again.
    pub(crate) waited: bool,
}

/// Words that wait for the agent: the prompt that gives them to it, and what the reply to that prompt is headed by.
struct Queued {
    prompt: String,
    heading: Heading,
}

/// The most characters of the words a reply answers that the task keeps, as of a brief it keeps only a title: they are the
/// caller's own, and only tell the replies apart.
const ANSWERS_CHARS: usize = 80;

/// The heading of the reply to `words`, which answered `question` when it is named.
fn heading(words: &str, question: Option<String>) -> Heading {
    let line = words.split_whitespace().collect::<Vec<_>>().join(" ");
    let kept = if line.chars().count() <= ANSWERS_CHARS {
        line
    } else {
        let cut: String = line.chars().take(ANSWERS_CHARS - 1).collect();
        format!("{cut}\u{2026}")
    };
    Heading {
        answers: Some(kept),
        question,
        ..Heading::default()
    }
}

/// The reply of one turn of the task, as it is kept.
struct Turn {
    reply: String,
    /// All the turn said, when that is more than the reply.
    all: Option<String>,
    heading: Heading,
    cut: bool,
    /// Nothing of the reply was kept.
    lost: bool,
    /// The reason the turn stopped, when it did not end of itself: what it wrote is no reply.
    stopped: Option<String>,
}

/// A run's prompts sent while a turn ran.
#[derive(Default)]
struct Inbox {
    prompts: VecDeque<Queued>,
    /// The task's work ended: nothing more is taken.
    closed: bool,
}

/// One running task, as the delegating session and its cancel see it.
pub(crate) struct Child {
    pub(crate) task: String,
    pub(crate) title: String,
    /// The entry that runs it now: a task a role gave starts again on the next member, so this can change.
    source: Mutex<String>,
    /// What a role chose for the task, as `served` in its metadata, for the attempt it is on.
    served: Mutex<Option<Value>>,
    /// What of its profile the agent's session started without, each with why, for the attempt it is on.
    left_out: Mutex<Vec<String>>,
    /// The account its connection was given, which of a pool is one of its accounts, for the attempt it is on.
    account: Mutex<Option<String>>,
    ran_out: Mutex<Option<RanOut>>,
    /// Why the agent said its turn failed, when it ended the task.
    failure: Mutex<Option<TurnFailure>>,
    cancelling: AtomicBool,
    link: Mutex<Option<Arc<Link>>>,
    /// Ends the task's work when it runs on another machine, where there is no process of ours to end.
    closer: Mutex<Option<Box<dyn Fn() + Send + Sync>>>,
    /// What the task's agent has asked a key from another machine, or a run's holder, until it is answered or ends.
    question: Mutex<Option<Asked>>,
    /// Tells a question that waits its turn that the place is free.
    freed: Condvar,
    /// How many questions the task has asked, which numbers the next.
    asked: core::sync::atomic::AtomicU64,
    /// The questions the agent went on without an answer to, oldest first. Locked after `question`, never before it.
    unanswered: Mutex<Vec<Unanswered>>,
    /// A run's prompts sent while a turn ran, each the agent's next prompt once the turn ends.
    inbox: Mutex<Inbox>,
    /// The words in tool results the agent has not been seen to take. Locked before `inbox`, after `question`.
    handovers: Mutex<handover::Handovers>,
    /// The replies of the task's turns, in order, over every attempt. All but the last are the replies to the turns that words
    /// followed.
    turns: Mutex<Vec<Turn>>,
    /// Set when the agent was given no task tools, so nothing but its next prompt can bring it what is queued.
    untooled: AtomicBool,
    /// What was given to an agent after its task, by a prompt or a tool's answer: whoever starts the task over is told too.
    given: Mutex<Vec<String>>,
    /// Whether any agent was ever sent the task's text.
    briefed: AtomicBool,
    /// What the agent was last sent.
    last_prompt: Mutex<String>,
    /// What the reply to that is headed by.
    last_heading: Mutex<Heading>,
    /// The sessions the task ran in before the one it has, each with the source that ran it: their spend is the task's too.
    earlier: Mutex<Vec<(String, String)>>,
    /// Usage from prompt replies belonging to this task, including attempts on other accounts.
    spending: Mutex<Vec<crate::run::spending::Turn>>,
    /// What still ran for a member the task moved on from, each under that member's id.
    stopped_on_move: Mutex<Vec<String>>,
    /// The tool calls refused with nobody asked.
    refused: Mutex<Vec<String>>,
    /// Set once the agent was given a prompt saying that nobody is asked.
    told_unasked: AtomicBool,
    /// Set for a start that asks the last words again, whose reply is headed as theirs was.
    repeating: AtomicBool,
    /// Whether the agent's last attempt to reopen a session failed.
    unresumed: AtomicBool,
    /// Set when the task failed with no agent ever sent it, so nothing was done.
    never_started: AtomicBool,
    /// Whether a run's last turn ended with no message after its last tool call, or without its word.
    stopped_short: AtomicBool,
    /// Set once a run was asked to go on, its reply not ending with its word.
    asked_to_finish: AtomicBool,
    session: Mutex<Option<String>>,
    done: Mutex<bool>,
    ended: Condvar,
    history: Mutex<History>,
    /// The kind of the last update the task's agent sent, and when, by the run's clock.
    activity: Mutex<Option<(String, i64)>>,
    /// The background work the task waits for, while its agent's turn is over.
    waiting: Mutex<Vec<Open>>,
    /// The work still open when the task's agent was left, by description.
    left_running: Mutex<Vec<String>>,
}

impl Child {
    pub(crate) fn new(task: String, title: String, source: String) -> Arc<Self> {
        Arc::new(Self {
            task,
            title,
            source: Mutex::new(source),
            served: Mutex::new(None),
            left_out: Mutex::new(Vec::new()),
            account: Mutex::new(None),
            ran_out: Mutex::new(None),
            failure: Mutex::new(None),
            cancelling: AtomicBool::new(false),
            link: Mutex::new(None),
            closer: Mutex::new(None),
            question: Mutex::new(None),
            freed: Condvar::new(),
            asked: core::sync::atomic::AtomicU64::new(0),
            unanswered: Mutex::new(Vec::new()),
            inbox: Mutex::new(Inbox::default()),
            handovers: Mutex::default(),
            turns: Mutex::new(Vec::new()),
            untooled: AtomicBool::new(false),
            given: Mutex::new(Vec::new()),
            briefed: AtomicBool::new(false),
            last_prompt: Mutex::new(String::new()),
            last_heading: Mutex::new(Heading::default()),
            earlier: Mutex::new(Vec::new()),
            spending: Mutex::new(Vec::new()),
            stopped_on_move: Mutex::new(Vec::new()),
            refused: Mutex::new(Vec::new()),
            told_unasked: AtomicBool::new(false),
            repeating: AtomicBool::new(false),
            unresumed: AtomicBool::new(false),
            never_started: AtomicBool::new(false),
            stopped_short: AtomicBool::new(false),
            asked_to_finish: AtomicBool::new(false),
            session: Mutex::new(None),
            done: Mutex::new(false),
            ended: Condvar::new(),
            history: Mutex::new(History::default()),
            activity: Mutex::new(None),
            waiting: Mutex::new(Vec::new()),
            left_running: Mutex::new(Vec::new()),
        })
    }

    /// The background work the task waits for, each piece in words; empty while a turn runs or when it waits for none.
    pub(crate) fn waiting(&self) -> Vec<String> {
        lock(&self.waiting).iter().map(waiting::named).collect()
    }

    /// The work the task waits for, as the agent's program lists it.
    fn waits_for(&self) -> Vec<Open> {
        lock(&self.waiting).clone()
    }

    /// What was still running when the task's agent was left.
    pub(crate) fn left_running(&self) -> Vec<String> {
        lock(&self.left_running).clone()
    }

    fn leave_running(&self, work: Vec<String>) {
        *lock(&self.left_running) = work;
    }

    /// The tool calls of the task refused with nobody asked, by title.
    pub(crate) fn refused(&self) -> Vec<String> {
        lock(&self.refused).clone()
    }

    /// Keeps that `title` was refused with nobody asked, and says so in the task's status unless a question waits there.
    fn note_refused(&self, store: &TaskStore, title: &str) {
        {
            let mut refused = lock(&self.refused);
            if refused.len() < MAX_REFUSED && !refused.iter().any(|had| had == title) {
                refused.push(title.to_owned());
            }
        }
        let question = lock(&self.question);
        if question.is_none() {
            let message = note(&format!("refused without asking anybody: {title}"));
            let _ = store.update_status(&self.task, TaskState::Working, Some(message));
        }
    }

    /// What still ran for a member the task moved on from.
    pub(crate) fn stopped_on_move(&self) -> Vec<String> {
        lock(&self.stopped_on_move).clone()
    }

    /// Keeps the session `session` of the source that has the task, which goes on elsewhere.
    fn remember_session(&self, session: String) {
        let ran = (self.source(), session);
        lock(&self.earlier).push(ran);
    }

    /// Says what the task waits for in its status, unless a question of its agent's waits there.
    fn wait_on(&self, store: &TaskStore, open: &[Open]) {
        open.clone_into(&mut lock(&self.waiting));
        let question = lock(&self.question);
        if question.is_none() {
            let message = (!open.is_empty()).then(|| note(&waiting::waits_line(open)));
            let _ = store.update_status(&self.task, TaskState::Working, message);
        }
    }

    /// The prompt that waits longest, taken while the task may still be given more.
    fn waiting_prompt(&self) -> Option<Queued> {
        let next = lock(&self.inbox).prompts.pop_front();
        if let Some(words) = &next {
            lock(&self.given).push(words.prompt.clone());
        }
        next
    }

    /// The kind of the last update the task's agent sent (`agent_message_chunk`, `tool_call`, ...) and when, in Unix milliseconds
    /// by the run's clock; `None` before the first.
    pub(crate) fn activity(&self) -> Option<(String, i64)> {
        lock(&self.activity).clone()
    }

    /// Whether the task failed before any agent was sent it.
    pub(super) fn never_started(&self) -> bool {
        self.never_started.load(Ordering::SeqCst)
    }

    pub(super) fn stopped_short(&self) -> bool {
        self.stopped_short.load(Ordering::SeqCst)
    }

    /// The id of the agent's session the task runs in, once the agent opened it.
    pub(crate) fn agent_session(&self) -> Option<String> {
        lock(&self.session).clone()
    }

    /// The entry that runs the task now.
    pub(crate) fn source(&self) -> String {
        lock(&self.source).clone()
    }

    /// What each answered prompt of the task said it spent, in the order answered.
    pub(crate) fn spending(&self) -> Vec<crate::run::spending::Turn> {
        lock(&self.spending).clone()
    }

    /// What a role chose for the task and the attempt it is on; `None` for a task that named its source.
    pub(crate) fn served(&self) -> Option<Value> {
        lock(&self.served).clone()
    }

    /// Why the task failed for lack of usage, when it did.
    pub(crate) fn turn_failure(&self) -> Option<TurnFailure> {
        lock(&self.failure).clone()
    }

    pub(crate) fn why_ran_out(&self) -> Option<RanOut> {
        lock(&self.ran_out).clone()
    }

    fn ran_out(&self, ran_out: RanOut) {
        *lock(&self.ran_out) = Some(ran_out);
    }

    /// Records what a role chose for the task, for the attempt it is on.
    pub(crate) fn serve(&self, served: Value) {
        *lock(&self.served) = Some(served);
    }

    /// What of its profile the task's session started without.
    pub(crate) fn left_out(&self) -> Vec<String> {
        lock(&self.left_out).clone()
    }

    pub(super) fn cancelled(&self) -> bool {
        self.cancelling.load(Ordering::SeqCst)
    }

    /// Gives the permission the task's agent is waiting on a key's answer. Whether it was waiting on one.
    pub(super) fn answer(&self, answer: Value) -> bool {
        let mut question = lock(&self.question);
        if !matches!(
            question.as_ref().map(|asked| &asked.kind),
            Some(AskedKind::Permission { .. })
        ) {
            return false;
        }
        let Some(asked) = question.take() else {
            return false;
        };
        asked.waiting.give(answer);
        self.freed.notify_all();
        true
    }

    /// The id the next question of the task's agent goes by: `question-N`, numbered from 1 for the task.
    pub(crate) fn next_question(&self) -> String {
        let number = self.asked.fetch_add(1, Ordering::SeqCst) + 1;
        format!("question-{number}")
    }

    /// Puts `asked` in the task's one place for a question and the task in `INPUT_REQUIRED` with its message, in one step; false
    /// (and nothing changed) when another waits there.
    pub(crate) fn pose(&self, asked: Asked, store: &TaskStore) -> bool {
        let mut question = lock(&self.question);
        if question.is_some() {
            return false;
        }
        let _ = store.update_status(
            &self.task,
            TaskState::InputRequired,
            Some(asked.message.clone()),
        );
        *question = Some(asked);
        true
    }

    /// As [`Child::pose`], once the place is free: a question put while another waits takes its turn behind it. False when
    /// `stop` says to give up first.
    pub(crate) fn pose_in_turn(
        &self,
        asked: Asked,
        store: &TaskStore,
        stop: &dyn Fn() -> bool,
    ) -> bool {
        let mut question = lock(&self.question);
        while question.is_some() {
            if stop() {
                return false;
            }
            question = self
                .freed
                .wait_timeout(question, POLL)
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .0;
        }
        let _ = store.update_status(
            &self.task,
            TaskState::InputRequired,
            Some(asked.message.clone()),
        );
        *question = Some(asked);
        true
    }

    /// Ends the wait for the question `id` on `waiting`, which came to `waited`, and what the agent is given. Whoever takes the
    /// question out of its place decides: when it is still there, the wait gave up first and nobody answered yet, so a question of
    /// the agent's joins the unanswered; when an answer took it, that answer was accepted and is the agent's, however late the wait
    /// saw it. The task works again in the same step, unless another question was put meanwhile.
    pub(crate) fn settle(
        &self,
        id: &str,
        waiting: &Waiting,
        waited: Option<Value>,
        store: &TaskStore,
    ) -> Option<Value> {
        let mut question = lock(&self.question);
        let held = if question.as_ref().is_some_and(|asked| asked.id == id) {
            question.take()
        } else {
            None
        };
        let answer = waited.or_else(|| waiting.take());
        // A permission still open when its run is stopped was not left unanswered: its holder stopped the run.
        if answer.is_none()
            && let Some(asked) = held
            && !(matches!(asked.kind, AskedKind::Permission { .. }) && self.cancelled())
        {
            // Listed before the status changes, so whoever reads the task that works again reads the question with it.
            self.went_on_without(asked);
        }
        if question.is_none() {
            let _ = store.update_status(&self.task, TaskState::Working, None);
        }
        drop(question);
        self.freed.notify_all();
        answer
    }

    /// The questions the agent went on without an answer to, oldest first.
    pub(crate) fn unanswered(&self) -> Vec<Unanswered> {
        lock(&self.unanswered).clone()
    }

    /// Lists `asked`, taken out of its place unanswered, among those the agent went on without.
    fn went_on_without(&self, asked: Asked) {
        let (question, options, permission) = match asked.kind {
            AskedKind::Ask { question, options } => (question, options, false),
            AskedKind::Permission { options } => {
                let title = asked
                    .message
                    .parts
                    .iter()
                    .filter_map(|part| part.data.as_ref())
                    .find_map(|data| data.pointer("/toolCall/title")?.as_str())
                    .unwrap_or("a tool")
                    .to_owned();
                (title, options, true)
            }
        };
        lock(&self.unanswered).push(Unanswered {
            id: asked.id,
            question,
            options,
            permission,
        });
    }

    /// Says what the agent reports, `message`, as the task's status: a working one, or, while a question waits, the question's
    /// own again with the report beside it in its metadata, so the state and the question stay and a reader of the events sees
    /// the report.
    pub(crate) fn report(&self, store: &TaskStore, message: Message) -> Result<(), String> {
        let question = lock(&self.question);
        let (state, said) = match question.as_ref() {
            Some(asked) => {
                let mut again = asked.message.clone();
                let report = serde_json::to_value(&message).unwrap_or_default();
                again
                    .metadata
                    .get_or_insert_with(serde_json::Map::new)
                    .insert(REPORT.to_owned(), report);
                (TaskState::InputRequired, again)
            }
            None => (TaskState::Working, message),
        };
        store
            .update_status(&self.task, state, Some(said))
            .map(drop)
            .map_err(|error| error.message)
    }

    /// Answers the question `id` a run's holder names: the first answer that fits wins and the question is gone, so a second, or
    /// one to a question that has ended, is refused in words. An answer that does not fit (an option the question does not offer,
    /// words for a permission) is refused and leaves the question waiting. A question the agent went on without is answered by a
    /// prompt that quotes it.
    ///
    /// # Errors
    ///
    /// Why the answer was not taken.
    pub(crate) fn answer_to(&self, id: &str, answer: Answer) -> Result<Reached, String> {
        let mut question = lock(&self.question);
        let Some(asked) = question.as_ref().filter(|asked| asked.id == id) else {
            // Still under `question`'s lock: a wait that is giving up has listed its question, or has not taken it yet.
            return self.answer_unanswered(id, answer);
        };
        let given = match (&asked.kind, answer) {
            (AskedKind::Permission { options }, Answer::Option(option)) => {
                if !options.contains(&option) {
                    return Err(not_offered(&option, options));
                }
                serde_json::to_value(Selected {
                    outcome: SelectedOutcome {
                        outcome: "selected",
                        option_id: &option,
                    },
                })
                .unwrap_or_default()
            }
            (AskedKind::Permission { options }, Answer::Text(_)) => {
                return Err(format!(
                    "a permission is answered with one of its options ({}), not with words",
                    options.join(", ")
                ));
            }
            (AskedKind::Ask { options, .. }, Answer::Option(option)) => {
                Value::String(offered(option, options)?)
            }
            (AskedKind::Ask { .. }, Answer::Text(text)) => Value::String(text),
        };
        let Some(asked) = question.take() else {
            return Err(format!("{id} has ended"));
        };
        let arrival = asked.waiting.arrival();
        if let (
            AskedKind::Ask {
                question: words,
                options,
            },
            Value::String(said),
        ) = (&asked.kind, &given)
        {
            let prompt = Unanswered {
                id: asked.id.clone(),
                question: words.clone(),
                options: options.clone(),
                permission: false,
            }
            .prompt(said);
            let queued = Queued {
                prompt,
                heading: heading(said, Some(asked.id.clone())),
            };
            self.answer_given(&asked.id, queued, &arrival);
        }
        asked.waiting.give(given);
        self.freed.notify_all();
        Ok(Reached::Waiting(arrival))
    }

    fn answer_unanswered(&self, id: &str, answer: Answer) -> Result<Reached, String> {
        let mut unanswered = lock(&self.unanswered);
        let Some(at) = unanswered.iter().position(|asked| asked.id == id) else {
            return Err(format!(
                "{id} was already answered, or has ended: the task asks nothing by that id now"
            ));
        };
        let words = match answer {
            Answer::Text(text) => text,
            Answer::Option(option) => offered(option, &unanswered[at].options)?,
        };
        // A refusal (the queue full, the work ended) leaves the question listed.
        let with_report = self.push(Queued {
            prompt: unanswered[at].prompt(&words),
            heading: heading(&words, Some(unanswered[at].id.clone())),
        })?;
        unanswered.remove(at);
        Ok(Reached::Prompt { with_report })
    }

    /// Queues `text` for the agent: its running turn is given it when the agent takes words then, or the answer of its next
    /// `report` or `attach` call carries it, or else it is the next prompt, behind the turn that runs. Words the same as ones
    /// still waiting are not queued again: a sender that gave up on the answer sends them a second time, and the first may have
    /// arrived.
    ///
    /// # Errors
    ///
    /// The task's work has ended (a follow-up is a new run), or the queue is full.
    pub(crate) fn queue(&self, text: String) -> Result<Taken, String> {
        let queued = Queued {
            heading: heading(&text, None),
            prompt: text,
        };
        let mut inbox = lock(&self.inbox);
        if !inbox.closed && inbox.prompts.iter().any(|had| had.prompt == queued.prompt) {
            return Ok(Taken {
                tooled: self.tooled(),
                waited: true,
            });
        }
        let tooled = self.push_into(&mut inbox, queued)?;
        Ok(Taken {
            tooled,
            waited: false,
        })
    }

    fn push(&self, queued: Queued) -> Result<bool, String> {
        self.push_into(&mut lock(&self.inbox), queued)
    }

    fn push_into(&self, inbox: &mut Inbox, queued: Queued) -> Result<bool, String> {
        if inbox.closed {
            return Err("the task has ended: a message to it now starts a follow-up".to_owned());
        }
        if inbox.prompts.len() >= MAX_QUEUED {
            return Err(format!(
                "{MAX_QUEUED} messages already wait for the agent's turn to end"
            ));
        }
        inbox.prompts.push_back(queued);
        Ok(!self.untooled.load(Ordering::SeqCst))
    }

    /// Every message that waits, taken as a tool's answer takes them.
    #[cfg(test)]
    fn take_queued(&self) -> Vec<String> {
        let (told, arrival) = self.carry();
        if let Some(arrival) = arrival {
            self.written(&arrival, true);
        }
        told
    }

    /// Queues the words sent to the run from another process. Called only where they are given to the agent next: until then
    /// they stay in the run's file, where the same words sent again are found.
    pub(crate) fn take_sent(&self, session: &Session) {
        if let Some(folder) = session.run().and_then(|rule| rule.inbox.as_deref())
            && let Err(error) =
                crate::run::inbox::hand_over(folder, |words| self.queue(words.to_owned()).map(drop))
        {
            tracing::warn!(task = self.task, "words were not queued: {error}");
        }
    }

    /// Takes words again for a task that goes on with another attempt after a turn closed the queue.
    fn take_words_again(&self, session: &Session) {
        lock(&self.inbox).closed = false;
        if let Some(folder) = session.run().and_then(|rule| rule.inbox.as_deref())
            && let Err(error) = crate::run::inbox::reopen(folder)
        {
            tracing::warn!(
                task = self.task,
                "the run's inbox was not opened again: {error}"
            );
        }
    }

    /// Whether the agent has the task tools, so a report's answer can bring it what waits.
    pub(crate) fn tooled(&self) -> bool {
        !self.untooled.load(Ordering::SeqCst)
    }

    /// The prompt that waits longest, or `None`, after which nothing more is queued: the task's work ends.
    fn next_prompt(&self) -> Option<Queued> {
        let mut inbox = lock(&self.inbox);
        let next = inbox.prompts.pop_front();
        match &next {
            Some(words) => lock(&self.given).push(words.prompt.clone()),
            None => inbox.closed = true,
        }
        next
    }

    /// Keeps the reply of a turn that ended. The replies together hold at most `limit` bytes, and an earlier one is never cut
    /// to make room for a later one.
    fn keep_turn(&self, mut turn: Turn, limit: usize) {
        let mut turns = lock(&self.turns);
        let held: usize = turns.iter().map(|turn| turn.reply.len()).sum();
        let room = limit.saturating_sub(held);
        if turn.reply.len() > room {
            turn.reply.truncate(turn.reply.floor_char_boundary(room));
            turn.lost = turn.reply.is_empty();
            turn.cut = !turn.lost;
        }
        turns.push(turn);
    }

    /// Whether a turn's reply is kept.
    fn replied(&self) -> bool {
        lock(&self.turns).iter().any(|turn| !turn.reply.is_empty())
    }

    /// Writes the replies so far as the task's `result` artifact, a part for each turn that said something. Why, when the task
    /// would not take it.
    fn write_replies(&self, store: &TaskStore, limit: usize) -> Option<String> {
        let turns = lock(&self.turns);
        let parts: Vec<Part> = turns
            .iter()
            .filter(|turn| !turn.reply.is_empty())
            .map(|turn| {
                let mut part = Part::text(turn.reply.clone());
                if turn.heading != Heading::default() {
                    part.metadata = match serde_json::to_value(&turn.heading) {
                        Ok(Value::Object(metadata)) => Some(metadata),
                        _ => None,
                    };
                }
                part
            })
            .collect();
        if parts.is_empty() {
            return None;
        }
        let said = turns.iter().any(|turn| turn.all.is_some()).then(|| {
            let each: Vec<&str> = turns
                .iter()
                .map(|turn| turn.all.as_deref().unwrap_or(&turn.reply).trim_end())
                .filter(|said| !said.is_empty())
                .collect();
            let mut said = each.join("\n\n");
            // One turn's words were bounded as they were heard; several keep the newest.
            if turns.len() > 1 && said.len() > limit {
                said.drain(..said.ceil_char_boundary(said.len() - limit));
            }
            said
        });
        let artifact = Artifact {
            artifact_id: "result".to_owned(),
            name: Some("result".to_owned()),
            parts,
            metadata: said.map(|said| {
                core::iter::once((runner::SAID.to_owned(), Value::String(said))).collect()
            }),
            ..Artifact::default()
        };
        // The replies matter more than what else was said, so a task short of room drops that first.
        let bare = Artifact {
            metadata: None,
            ..artifact.clone()
        };
        store
            .add_artifact(&self.task, artifact, false, true)
            .or_else(|_| store.add_artifact(&self.task, bare, false, true))
            .err()
            .map(|error| error.message)
    }

    /// What of the turns' replies is not there, or not all of it, in words.
    fn turn_notes(&self) -> Vec<String> {
        let turns = lock(&self.turns);
        let one = turns.len() == 1;
        turns
            .iter()
            .enumerate()
            .filter_map(|(at, turn)| {
                let at = at + 1;
                if let Some(stop) = &turn.stopped {
                    Some(format!(
                        "turn {at} stopped before its reply was done ({stop}): what it wrote is the artifact {PROGRESS}"
                    ))
                } else if turn.lost {
                    Some(format!(
                        "the reply of turn {at} was not kept: the replies reached history_bytes"
                    ))
                } else if !turn.cut {
                    None
                } else if one {
                    Some("the reply was cut at history_bytes".to_owned())
                } else {
                    Some(format!("the reply of turn {at} was cut at history_bytes"))
                }
            })
            .collect()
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
                &RpcNotification {
                    jsonrpc: "2.0",
                    method: "session/cancel",
                    params: SessionIdParam {
                        session_id: &session,
                    },
                },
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

fn send(link: &Link, message: &impl Serialize) -> bool {
    serde_json::to_vec(message).is_ok_and(|bytes| link.send(&bytes).is_ok())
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
    /// A follow-up's: the agent session it goes on with.
    pub(crate) goes_on: Option<String>,
    /// The member `goes_on` is a session of, when another one takes the follow-up.
    pub(crate) moved_from: Option<super::role::Seat>,
    /// What the run it follows last wrote.
    pub(crate) said: Option<String>,
    /// The limit that ended the run it follows, when one did.
    pub(crate) limit: Option<Box<LimitHit>>,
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
        mut role,
        mut goes_on,
        moved_from,
        said,
        limit,
    } = job;
    let mut text = text;
    let follows = goes_on.is_some();
    // What an agent that cannot take the session it is given starts from instead.
    let mut over = None;
    if let (Some(from), Some(run)) = (moved_from, role.as_mut()) {
        // The earlier session goes along; a member that cannot be given it is told what it was about.
        let start_over = |history: Option<&Document>, words: &str| {
            let task = task_of(history, None, &child.title);
            format!(
                "{}\n\n{words}",
                started_over(&task, said.as_deref().unwrap_or_default())
            )
        };
        let (lost, without) = match carry_over(
            &engine,
            (&from, &run.seat),
            goes_on.take().as_deref(),
            &folder,
            run.phrases.as_deref(),
            (limit.is_some().then_some(true), limit.as_deref()),
        ) {
            Ok(done) => {
                over = Some(start_over(Some(&done.cleaned.document), &text));
                let without = without(&done.imported);
                goes_on = Some(done.imported.session);
                (None, without)
            }
            Err(unconverted) => {
                text = start_over(unconverted.history.as_deref(), &text);
                (Some(unconverted.why), Vec::new())
            }
        };
        run.moved_on(super::role::Moved {
            from: from.id,
            lost,
            without,
        });
    }
    if let Some(run) = &role {
        child.serve(run.served());
    }
    // A role's pick holds its own seat. A task given to an agent by its name counts on that agent's login as well; another
    // machine's source runs on none of this one's.
    let elsewhere = engine
        .source(&child.source())
        .is_some_and(|source| source.remote.is_some());
    let seat = engine
        .host()
        .filter(|_| role.is_none() && !elsewhere)
        .and_then(|host| host.seat_named(&child.source(), choice.account.as_deref()));
    let mut outcome = drive(
        &engine,
        &session,
        &child,
        (&folder, &text, goes_on.as_deref()),
        &choice,
        role.as_ref().and_then(|run| run.phrases.as_deref()),
    );
    if let (Some(over), Some(run)) = (over, role.as_mut())
        && let Some(why) = unfit(&child, &outcome)
    {
        begin_again((&session, &child), run, why);
        outcome = drive(
            &engine,
            &session,
            &child,
            (&folder, &over, None),
            &choice,
            run.phrases.as_deref(),
        );
    }
    let mut no_other = None;
    let mut member = None;
    if let Some(mut run) = role {
        (outcome, no_other) = again(
            (&engine, &session, &child),
            &mut run,
            (&folder, &text, follows),
            &mut choice,
            outcome,
        );
        // The next task of any role must not be given a member that ran out, moved on from or not.
        if let Outcome::Limited { hit, .. } = &outcome
            && let Some(host) = engine.host()
        {
            let account = lock(&child.account).clone();
            host.note_limit(&run.seat.id, account.as_deref(), hit);
        }
        member = Some(run.seat.id.clone());
    } else if let Outcome::Limited { hit, .. } = &outcome
        && let Some(host) = engine.host()
        && !elsewhere
    {
        let account = lock(&child.account).clone();
        host.note_source_limit(
            &child.source(),
            account.as_deref().or(choice.account.as_deref()),
            choice.model.as_deref(),
            hit,
        );
    }
    if matches!(&outcome, Outcome::Reply { stop, limit: None, .. } if stop == "end_turn")
        && !elsewhere
        && let Some(host) = engine.host()
    {
        let account = lock(&child.account).clone();
        host.lift_limit(
            member.as_deref(),
            &child.source(),
            account.as_deref().or(choice.account.as_deref()),
            choice.model.as_deref(),
        );
    }
    // Nothing more is taken for the agent, however its work ended.
    lock(&child.inbox).closed = true;
    // The agent ends before the task is called done, so a task that reads as ended has no process.
    let link = lock(&child.link).clone();
    if let Some(link) = link {
        link.end();
    }
    drop(seat);
    // Said of this host's own agents: another machine's is sent the task where nothing here sees it.
    let remote = engine
        .source(&child.source())
        .is_some_and(|source| source.remote.is_some());
    if matches!(outcome, Outcome::Failed(_)) && !remote && !child.briefed.load(Ordering::SeqCst) {
        child.never_started.store(true, Ordering::SeqCst);
    }
    settle(
        &session,
        &child,
        outcome,
        no_other,
        engine.config.history_bytes,
    );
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

/// The artifact that keeps what an agent wrote in a turn that did not end as a reply.
pub(crate) const PROGRESS: &str = "progress";

/// What a task that failed for lack of usage says of it.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub(crate) struct RanOut {
    pub(crate) what: String,
    /// When the allowance refills, in Unix seconds, when that is known.
    #[serde(rename = "refillsAt", skip_serializing_if = "Option::is_none")]
    pub(crate) refills_at: Option<i64>,
    /// Why no other member of the role could go on with it.
    #[serde(rename = "noOther", skip_serializing_if = "Option::is_none")]
    pub(crate) no_other: Option<String>,
    /// The service's own words, for the person: they go into no prompt and no reply an agent reads.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) said: Option<String>,
    /// The limit as the agent reported it, without its words.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) report: Option<Box<LimitHit>>,
}

impl RanOut {
    /// What ran out, when it refills and why nobody else went on, on one line.
    pub(crate) fn words(&self) -> String {
        let refills = self.refills_at.map_or_else(
            || "when it refills is not known".to_owned(),
            |at| format!("it refills at {}", crate::utc::rfc3339_unix(at)),
        );
        let no_other = self
            .no_other
            .as_deref()
            .map_or_else(String::new, |why| format!("; {why}"));
        format!("{}; {refills}{no_other}", self.what)
    }
}

/// The most a run that ran out keeps of the service's own words, in characters.
const SAID: usize = 240;

/// The longest part of an agent's last words a task that starts again is told, in characters.
const LAST_WORDS: usize = 1500;

/// What a request of `method` that ended in `error` came to.
fn failed_request(method: &str, error: &Value) -> Outcome {
    if method == "session/prompt"
        && let Some((failure, reported)) = crate::usage_splice::turn_failure(error)
    {
        return Outcome::TurnFailed {
            failure: Box::new(failure),
            reported,
        };
    }
    let said = RpcError::deserialize(error).map_or_else(|_| "an error".to_owned(), RpcError::words);
    let said = said.as_str();
    // A prompt whose words name a policy stop is one, even with no structured failure. A usage limit named beside those words is not taken.
    if method == "session/prompt"
        && let Some(failure) = policy_of(said)
    {
        return Outcome::TurnFailed {
            failure: Box::new(failure),
            reported: None,
        };
    }
    Outcome::Failed(format!("{method} failed: {said}"))
}

/// The words of a JSON-RPC error.
#[derive(Deserialize)]
struct RpcError {
    message: Option<String>,
    data: Option<ErrorData>,
}

/// What an agent adds to an error. One may put "Internal error" in the message and the service's own words here.
#[derive(Deserialize)]
#[serde(untagged)]
enum ErrorData {
    Words(String),
    Object {
        #[serde(alias = "details")]
        message: String,
    },
    Other(serde::de::IgnoredAny),
}

impl RpcError {
    fn words(self) -> String {
        let detail = match self.data {
            Some(ErrorData::Words(detail) | ErrorData::Object { message: detail }) => Some(detail),
            Some(ErrorData::Other(_)) | None => None,
        };
        match (self.message, detail.filter(|detail| !detail.is_empty())) {
            (Some(message), Some(detail)) if !message.contains(&detail) => {
                format!("{message}: {detail}")
            }
            (Some(message), _) => message,
            (None, Some(detail)) => detail,
            (None, None) => "an error".to_owned(),
        }
    }
}

/// The limit `said` names that another member helps with, read by the role's phrases or the usual ones. A limit that follows the
/// work (the conversation does not fit a context window) is not one.
fn named_limit(said: &str, own: Option<&[String]>) -> Option<Box<LimitHit>> {
    let mut hit = crate::usage_splice::infer_limit_with(said, own)?;
    // The words carry no clock: a wait they name runs from now.
    hit.observed_at = crate::usage_splice::unix_now();
    (hit.continuable != Some(false) && hit.kind != Some(LimitKind::ContextWindow))
        .then(|| Box::new(hit))
}

/// The limit that ended a turn in a refusal: the one the agent reported, else the one its words name.
fn ending_limit(
    reported: Option<Box<LimitHit>>,
    said: &str,
    own: Option<&[String]>,
) -> Option<Box<LimitHit>> {
    reported.or_else(|| named_limit(said, own))
}

/// Whether `reply` ends with `word`, on its own, with at most closing punctuation after it.
fn ends_with_word(reply: &str, word: &str) -> bool {
    let reply = reply.trim_end();
    let bare = reply.trim_end_matches(|c: char| c.is_whitespace() || ".!*_`\"')".contains(c));
    [reply, bare].into_iter().any(|text| {
        text.strip_suffix(word).is_some_and(|before| {
            !word.starts_with(char::is_alphanumeric) || !before.ends_with(char::is_alphanumeric)
        })
    })
}

/// What the host tells a run whose reply does not end with its `word`.
fn go_on(word: &str) -> String {
    format!(
        "Your last message does not end with {word}, which says the task is done. Go on with the task, and end your last message with {word} once it is done. If it cannot be done, say why."
    )
}

/// `text` without the lines that name a limit.
fn without_limit_lines(text: &str, own: Option<&[String]>) -> String {
    let kept: Vec<&str> = text
        .lines()
        .filter(|line| named_limit(line, own).is_none())
        .collect();
    kept.join("\n")
}

/// The first line of the words the limit was said in, cut to what a line of a terminal or two holds.
fn said_of(hit: &LimitHit) -> Option<String> {
    let line = crate::run::readings::without_queries(hit.text.as_deref()?);
    let line: String = line.chars().take(SAID).collect();
    (!line.is_empty()).then_some(line)
}

/// `hit` without the words the limit was said in.
fn wordless(hit: &LimitHit) -> LimitHit {
    let mut hit = hit.clone();
    hit.text = None;
    hit
}

/// What ran out, in words of this host's own.
fn what_ran_out(hit: &LimitHit) -> String {
    match (&hit.bucket, &hit.kind) {
        (_, Some(LimitKind::ContextWindow)) => "its context window".to_owned(),
        (Some(bucket), _) if hit.source != Source::Inferred => format!("its {bucket} allowance"),
        (_, Some(LimitKind::RateLimit)) => "its rate limit".to_owned(),
        (_, Some(LimitKind::Credit)) => "its credit".to_owned(),
        _ => "its usage allowance".to_owned(),
    }
}

/// What an agent that starts from the task is told: the task as it was given, that another agent began it, and what that one last
/// wrote. Nothing of why it stopped.
fn started_over(text: &str, said: &str) -> String {
    let last: String = said.chars().take(LAST_WORDS).collect();
    let cut = if said.chars().count() > LAST_WORDS {
        "..."
    } else {
        ""
    };
    let wrote = if last.trim().is_empty() {
        String::new()
    } else {
        format!(" Its last message was: {last}{cut}")
    };
    format!(
        "{text}\n\n[Another agent began it, the folder may hold half the work, read `git status` and `git log` first.{wrote}]"
    )
}

/// The task an agent that starts over is told: the brief of a run begun by it, else the first prompt of the history, else
/// the title, saying that it is all that is known.
fn task_of(history: Option<&Document>, brief: Option<&str>, title: &str) -> String {
    let first = || {
        history?.lines.iter().find_map(|line| match &line.body {
            // typed-boundary: free-form an ACP content block, as the history keeps it
            Body::Prompt { prompt } => prompt.first()?.get("text")?.as_str(),
            _ => None,
        })
    };
    brief.or_else(first).map_or_else(
        || {
            format!(
                "{title}\n\n[Only the title of the task is known: the rest of it could not be read.]"
            )
        },
        str::to_owned,
    )
}

/// What a session that went along went without, as the import told it.
fn without(imported: &switch::Imported) -> Vec<String> {
    let mut out: Vec<String> = imported
        .loss
        .losses()
        .iter()
        .map(|lost| match lost.count {
            0 | 1 => lost.kind.clone(),
            count => format!("{count} {}", lost.kind),
        })
        .collect();
    if imported.replayed {
        out.push("all but the newest turns".to_owned());
    }
    out
}

/// Why the agent given a carried session could not take it: it cannot reopen it, or it does not fit the model's context
/// window. `None` when it took it.
fn unfit(child: &Child, outcome: &Outcome) -> Option<String> {
    if child.unresumed.swap(false, Ordering::SeqCst)
        && let Outcome::Failed(why) | Outcome::Rejected(why) = outcome
    {
        return Some(why.clone());
    }
    let too_long = match outcome {
        Outcome::Reply {
            limit: Some(hit), ..
        } => hit.kind == Some(LimitKind::ContextWindow),
        Outcome::Failed(why) => limit_kind_of(why) == Some(LimitKind::ContextWindow),
        // What a policy stopped is not tried again.
        Outcome::TurnFailed { failure, .. } => {
            failure.kind != Some(FailureKind::Policy)
                && limit_kind_of(&failure.message) == Some(LimitKind::ContextWindow)
        }
        _ => false,
    };
    too_long.then(|| "the session does not fit the member's context window".to_owned())
}

/// Sets a task whose agent could not take the session it was given to start from the task.
fn begin_again(
    (session, child): (&Arc<Session>, &Arc<Child>),
    run: &mut super::role::Run,
    why: String,
) {
    tracing::warn!(
        task = child.task,
        "the carried session was not taken: {why}"
    );
    child.take_words_again(session);
    if let Some(link) = lock(&child.link).take() {
        link.end();
    }
    if let Some(carried) = lock(&child.session).take() {
        child.remember_session(carried);
    }
    if let Some(moved) = &mut run.moved {
        moved.lost = Some(why);
    }
    child.serve(run.served());
    let _ = session.store.update_status(
        &child.task,
        TaskState::Working,
        Some(note(&format!(
            "{} could not take the session: starting from the task",
            run.seat.id
        ))),
    );
    tell_served(session, child);
}

/// The session `old` of the member `from` made a session of the member `to`, without the limit that ended it.
fn carry_over(
    engine: &Engine,
    (from, to): (&super::role::Seat, &super::role::Seat),
    old: Option<&str>,
    folder: &Path,
    phrases: Option<&[String]>,
    ended: (Option<bool>, Option<&LimitHit>),
) -> Result<switch::Converted, switch::Unconverted> {
    let unable = |why: &str| switch::Unconverted {
        why: why.to_owned(),
        history: None,
    };
    let old = old.ok_or_else(|| unable("the agent opened no session"))?;
    let host = engine
        .host()
        .ok_or_else(|| unable("the host is stopping"))?;
    let hands = switch::HostHands {
        moves: host
            .moves()
            .ok_or_else(|| unable("this host carries no histories"))?,
        opener: Arc::clone(host),
    };
    let phrases: Vec<&str> = match phrases {
        Some(phrases) => phrases.iter().map(String::as_str).collect(),
        None => crate::usage_splice::default_limit_phrases(),
    };
    let member = |seat: &super::role::Seat| {
        let mut member = RoleMember::default();
        member.agent.clone_from(&seat.agent);
        member.account.clone_from(&seat.account);
        member
    };
    switch::convert(
        &hands,
        (&member(from), &member(to)),
        (old, &folder.to_string_lossy()),
        &phrases,
        ended,
    )
}

/// A task a role gave that ended because its agent ran out of usage goes on with the next member of the role, once for each member:
/// its session made the next one's, else the task again with what was last written. It keeps its id; its `served` says the member, the
/// attempt and which of the two it was. With no member left, or with `retry_task` off, the task ends as the first attempt did.
fn again(
    (engine, session, child): (&Arc<Engine>, &Arc<Session>, &Arc<Child>),
    run: &mut super::role::Run,
    (folder, text, follows): (&Path, &str, bool),
    choice: &mut Choice,
    mut outcome: Outcome,
) -> (Outcome, Option<String>) {
    while run.retry && !child.cancelled() {
        let Outcome::Limited { progress, hit } = &outcome else {
            break;
        };
        let (said, hit) = (progress.clone(), hit.clone());
        // The next task of any role must not be given the member that just ran out.
        if let Some(host) = engine.host() {
            let account = lock(&child.account).clone();
            host.note_limit(&run.seat.id, account.as_deref(), &hit);
        }
        // The agent that stopped is gone before the next starts.
        if let Some(link) = lock(&child.link).take() {
            link.end();
        }
        // Its seat goes with it, before the next member is counted.
        run.ticket = None;
        let pick = match super::role::next(engine, session, run) {
            Ok(pick) => pick,
            Err(why) => {
                let why = format!(
                    "no other member of the role {} can take the task: {why}",
                    run.role
                );
                return (outcome, Some(why));
            }
        };
        // The session is the task's until another member takes it: a follow-up goes on with it when none does.
        let old = lock(&child.session).take();
        if let Some(old) = &old {
            child.remember_session(old.clone());
        }
        let from = core::mem::replace(&mut run.seat, pick.seat);
        // What the agent that stopped still ran went with it.
        let running = core::mem::take(&mut *lock(&child.left_running));
        lock(&child.stopped_on_move)
            .extend(running.iter().map(|job| format!("{}: {job}", from.id)));
        run.tried.push(run.seat.id.clone());
        run.attempt += 1;
        run.phrases = pick.phrases;
        run.ticket = pick.ticket;
        choice.model.clone_from(&run.seat.model);
        choice.effort.clone_from(&run.seat.effort);
        choice.account.clone_from(&run.seat.account);
        choice.profile.clone_from(&run.seat.profile);
        *lock(&child.source) = run.seat.agent.clone();
        // A member that failed before it opened a session leaves the last one that was opened, as the member who opened it.
        let carry = super::role::conversation_for(&from, old.as_deref(), run.opened.as_ref());
        if old.is_some() {
            run.opened.clone_from(&carry);
        }
        let (carry_seat, carry_session) = match &carry {
            Some((seat, session)) => (seat, Some(session.as_str())),
            None => (&from, None),
        };
        let carried = carry_over(
            engine,
            (carry_seat, &run.seat),
            carry_session,
            folder,
            run.phrases.as_deref(),
            (Some(true), Some(&hit)),
        );
        // From the task: this run's brief, or for a follow-up the history's first prompt and then the words it came with.
        let start_over = |history: Option<&Document>| {
            let task = task_of(history, (!follows).then_some(text), &child.title);
            let mut over = started_over(&task, &said);
            if follows {
                over.push_str("\n\n");
                over.push_str(text);
            }
            for words in lock(&child.given).iter() {
                over.push_str("\n\nThe one who started you also said: ");
                over.push_str(words);
            }
            over
        };
        let (goes_on, next, over, lost, without) = match carried {
            Ok(done) => {
                // With nothing of the agent's in the turn, what it was asked in it is asked again.
                let next = if done.cleaned.had_work {
                    CONTINUE
                } else {
                    let asked = done.cleaned.prompt.as_deref();
                    asked
                        // typed-boundary: free-form an ACP content block, as the history keeps it
                        .and_then(|blocks| blocks.first()?.get("text")?.as_str())
                        .unwrap_or(text)
                };
                let over = start_over(Some(&done.cleaned.document));
                let without = without(&done.imported);
                (
                    Some(done.imported.session),
                    next.to_owned(),
                    Some(over),
                    None,
                    without,
                )
            }
            Err(unconverted) => {
                let next = start_over(unconverted.history.as_deref());
                (None, next, None, Some(unconverted.why), Vec::new())
            }
        };
        if let Some(why) = &lost {
            tracing::warn!(task = child.task, "the session could not be carried: {why}");
        }
        let how = if lost.is_some() {
            "from the task"
        } else {
            "with its session"
        };
        run.moved_on(super::role::Moved {
            from: from.id.clone(),
            lost,
            without,
        });
        child.serve(run.served());
        let _ = session.store.update_status(
            &child.task,
            TaskState::Working,
            Some(note(&format!(
                "attempt {}: {} ran out of usage; the role {} gave the task to {}, {how}",
                run.attempt, from.id, run.role, run.seat.id
            ))),
        );
        tell_served(session, child);
        outcome = drive(
            engine,
            session,
            child,
            (folder, &next, goes_on.as_deref()),
            choice,
            run.phrases.as_deref(),
        );
        if let Some(over) = over
            && let Some(why) = unfit(child, &outcome)
        {
            begin_again((session, child), run, why);
            outcome = drive(
                engine,
                session,
                child,
                (folder, &over, None),
                choice,
                run.phrases.as_deref(),
            );
        }
    }
    (outcome, None)
}

/// Tells the client which member has the task now, in the task's metadata as `task_status` has it.
fn tell_served(session: &Session, child: &Child) {
    let (Some(conn), Some(parent)) = (session.conn(), session.session_id()) else {
        return;
    };
    let Some(task) = patched(session, child) else {
        return;
    };
    conn.notify(task_event(&parent, &child.task, task), false);
}

/// The task as the store holds it, with the member and attempt a role gave it.
fn patched(session: &Session, child: &Child) -> Option<Value> {
    let mut task = serde_json::to_value(session.store.snapshot(&child.task)?).ok()?;
    if let Some(served) = child.served() {
        if !task["metadata"].is_object() {
            task["metadata"] = Value::Object(serde_json::Map::new());
        }
        task["metadata"]["source"] = Value::String(child.source());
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

#[derive(Deserialize)]
struct SelectedAnswer {
    outcome: SelectedAnswerOutcome,
}

#[derive(Deserialize)]
struct SelectedAnswerOutcome {
    outcome: String,
    #[serde(rename = "optionId")]
    option_id: Option<String>,
}

#[derive(Serialize)]
struct Cancelled {
    outcome: CancelledOutcome,
}

#[derive(Serialize)]
struct CancelledOutcome {
    outcome: &'static str,
}

fn cancelled_outcome() -> Value {
    serde_json::to_value(Cancelled {
        outcome: CancelledOutcome {
            outcome: "cancelled",
        },
    })
    .unwrap_or_default()
}

/// What the agent is told of a key's answer to its question: the option the key chose when the agent offered it, else a cancel.
fn chosen(params: &Value, answer: Option<Value>) -> Value {
    let offered = params
        .get("options")
        .and_then(|options| serde_json::from_value::<Vec<Offered>>(options.clone()).ok())
        .unwrap_or_default();
    let option = answer
        .and_then(|answer| serde_json::from_value::<SelectedAnswer>(answer).ok())
        .filter(|selected| selected.outcome.outcome == "selected")
        .and_then(|selected| selected.outcome.option_id)
        .filter(|option| offered.iter().any(|offer| offer.option_id == *option));
    match option {
        Some(option) => serde_json::to_value(Selected {
            outcome: SelectedOutcome {
                outcome: "selected",
                option_id: &option,
            },
        })
        .unwrap_or_default(),
        None => cancelled_outcome(),
    }
}

/// Tells the client what the task's own sessions spent, in the task's metadata, as the usage log has it: the session it ended
/// in and every one it was moved from. Its own figures only: a task that started others has theirs under them, so a sum over
/// the lineage counts each once. Nothing is told for a task whose agents reported none, which the client reads as not
/// reported.
fn tell_usage(engine: &Engine, session: &Session, child: &Child) {
    let (Some(conn), Some(parent), Some(host)) =
        (session.conn(), session.session_id(), engine.host())
    else {
        return;
    };
    let mut ran = lock(&child.earlier).clone();
    if let Some(own) = lock(&child.session).clone() {
        ran.push((child.source(), own));
    }
    let mut counted = Vec::new();
    let mut usage = serde_json::Map::new();
    for each in &ran {
        if counted.contains(&each) {
            continue;
        }
        counted.push(each);
        let Some(spent) = host.usage_of(&each.0, &each.1) else {
            continue;
        };
        for (from, to) in [
            ("input", "input"),
            ("output", "output"),
            ("cache_read", "cacheRead"),
            ("cache_write", "cacheWrite"),
            ("cost_micro_usd", "costMicroUsd"),
        ] {
            if let Some(value) = spent.get(from).and_then(Value::as_u64) {
                let before = usage.get(to).and_then(Value::as_u64).unwrap_or(0);
                usage.insert(to.to_owned(), Value::from(before.saturating_add(value)));
            }
        }
    }
    if usage.is_empty() {
        return;
    }
    let Some(mut task) = patched(session, child) else {
        return;
    };
    task["metadata"]["usage"] = Value::Object(usage);
    conn.notify(task_event(&parent, &child.task, task), false);
}

fn note(text: &str) -> Message {
    Message::text(Role::Agent, format!("note-{}", text.len()), text)
}

/// Keeps what the agent wrote in a turn that did not end as a reply: progress, never the task's reply. Each such turn's is a
/// part of its own.
fn keep_progress(store: &TaskStore, task: &str, text: String) {
    if text.trim().is_empty() {
        return;
    }
    let follows = store
        .snapshot(task)
        .and_then(|task| task.artifacts)
        .is_some_and(|kept| kept.iter().any(|one| one.artifact_id == PROGRESS));
    // The parts read as one text where they are joined.
    let text = if follows { format!("\n\n{text}") } else { text };
    let artifact = Artifact {
        artifact_id: PROGRESS.to_owned(),
        name: Some(PROGRESS.to_owned()),
        parts: vec![Part::text(text)],
        ..Artifact::default()
    };
    let _ = store.add_artifact(task, artifact, true, true);
}

/// Ends the task with `outcome`; `limit` bounds the replies kept.
fn settle(
    session: &Session,
    child: &Child,
    outcome: Outcome,
    no_other: Option<String>,
    limit: usize,
) {
    let store = &session.store;
    let task = &child.task;
    let ended = match outcome {
        Outcome::Cancelled => return,
        Outcome::Limited { progress, hit } => {
            keep_progress(store, task, progress);
            let ran_out = RanOut {
                what: what_ran_out(&hit),
                refills_at: crate::usage_splice::lapses_at(&hit),
                no_other,
                said: said_of(&hit),
                report: Some(Box::new(wordless(&hit))),
            };
            let why = format!("{} ran out of usage: {}", child.source(), ran_out.words());
            child.ran_out(ran_out);
            store.update_status(task, TaskState::Failed, Some(note(&why)))
        }
        Outcome::Reply {
            text,
            all,
            stop,
            limit,
            ..
        } if stop != "end_turn" => {
            keep_progress(store, task, all.unwrap_or(text));
            let why = match limit {
                Some(hit) if stop == "refusal" => format!(
                    "the agent's turn ended on a limit that follows the work: {}",
                    what_ran_out(&hit)
                ),
                None if stop == "refusal" => "the agent's turn ended in a refusal".to_owned(),
                _ => format!("the agent stopped before its reply was done: {stop}"),
            };
            store.update_status(task, TaskState::Failed, Some(note(&why)))
        }
        Outcome::Silent => store.update_status(
            task,
            TaskState::Failed,
            Some(note(
                "the agent's turn ended with no text and no tool call since the message: it was not acted on",
            )),
        ),
        Outcome::Reply {
            text,
            mut all,
            cut,
            heading,
            ..
        } => {
            let text_was_empty = text.is_empty();
            // A reply too long to keep whole says nothing of how it ended.
            let lacks = session
                .run()
                .and_then(|rule| rule.ends_with.as_deref())
                .filter(|word| !cut && !ends_with_word(&text, word));
            if text_was_empty && let Some(before) = all.take() {
                keep_progress(store, task, before);
            }
            child.keep_turn(
                Turn {
                    reply: text,
                    all,
                    heading: *heading,
                    cut,
                    lost: false,
                    stopped: None,
                },
                limit,
            );
            let mut said = child.turn_notes();
            if let Some(why) = child.write_replies(store, limit) {
                said.push(format!("the reply was not kept: {why}"));
            }
            // A run is asked for a reply: a turn that called a tool and said nothing after it gave none.
            let short = lacks.is_some() || text_was_empty && session.run().is_some();
            let state = if short {
                child.stopped_short.store(true, Ordering::SeqCst);
                let asked = child.asked_to_finish.load(Ordering::SeqCst);
                let why = match lacks {
                    Some(word) if asked => format!(
                        "stopped half way: the last message does not end with `{word}`, also after the agent was asked to go on"
                    ),
                    Some(word) if !text_was_empty => {
                        format!("stopped half way: the last message does not end with `{word}`")
                    }
                    _ => "stopped half way: the agent's turn ended after a tool call, with no final message"
                        .to_owned(),
                };
                said.insert(0, why);
                TaskState::Failed
            } else {
                if text_was_empty {
                    said.push("the agent gave no final message".to_owned());
                }
                TaskState::Completed
            };
            let message = (!said.is_empty()).then(|| note(&said.join("; ")));
            store.update_status(task, state, message)
        }
        Outcome::Failed(why) => {
            let mut said = vec![why];
            said.extend(child.turn_notes());
            store.update_status(task, TaskState::Failed, Some(note(&said.join("; "))))
        }
        Outcome::Rejected(why) => store.update_status(task, TaskState::Rejected, Some(note(&why))),
        Outcome::TurnFailed { failure, .. } => {
            let why = if failure.kind == Some(FailureKind::Policy) {
                format!(
                    "the provider's policy stopped the turn, and it was handed to no other agent, account or model: {}",
                    failure.message
                )
            } else {
                failure.message.clone()
            };
            *lock(&child.failure) = Some(*failure);
            let mut said = vec![why];
            said.extend(child.turn_notes());
            store.update_status(task, TaskState::Failed, Some(note(&said.join("; "))))
        }
    };
    // A task cancelled meanwhile is already over, and says so.
    drop(ended);
}

fn drive(
    engine: &Arc<Engine>,
    session: &Arc<Session>,
    child: &Arc<Child>,
    (folder, text, goes_on): (&Path, &str, Option<&str>),
    choice: &Choice,
    phrases: Option<&[String]>,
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
    let parts = (engine, session, child);
    let task = (folder, text, goes_on);
    let (outcome, unstarted) = attempt(
        parts,
        (conn.as_ref(), host.as_ref()),
        task,
        (choice, phrases),
    );
    // A run's own agent that failed before it was sent anything is started once more, on the same member and login: a program
    // slow to answer on a loaded computer is ended with its link and another asked. A limit is another member's to take.
    let unstarted =
        unstarted && session.run().is_some() && !matches!(outcome, Outcome::Limited { .. });
    // A resumed program can end a turn of its own before it takes the message: it is started and asked once more.
    let untaken = goes_on.is_some() && matches!(outcome, Outcome::Silent);
    if !unstarted && !untaken {
        return outcome;
    }
    child.take_words_again(session);
    if let Some(link) = lock(&child.link).take() {
        link.end();
    }
    *lock(&child.session) = None;
    if child.cancelled() {
        return Outcome::Cancelled;
    }
    child.repeating.store(untaken, Ordering::SeqCst);
    // A silent turn's own words are asked again: they may be ones sent while the task ran.
    let silent = lock(&child.last_prompt).clone();
    let task = if untaken {
        (folder, silent.as_str(), goes_on)
    } else {
        task
    };
    if untaken {
        tracing::warn!(
            source = child.source(),
            task = child.task,
            "the agent's turn ended before it took the message, asking once more"
        );
        let _ = session.store.update_status(
            &child.task,
            TaskState::Working,
            Some(note(&format!(
                "{} ended its turn before it took the message, asking once more",
                child.source()
            ))),
        );
    } else if let Outcome::Failed(why) | Outcome::Rejected(why) = &outcome {
        tracing::warn!(
            source = child.source(),
            task = child.task,
            "the agent did not start, trying once more: {why}"
        );
        let _ = session.store.update_status(
            &child.task,
            TaskState::Working,
            Some(note(&format!(
                "{} did not start, trying once more: {why}",
                child.source()
            ))),
        );
    }
    attempt(
        parts,
        (conn.as_ref(), host.as_ref()),
        task,
        (choice, phrases),
    )
    .0
}

/// One start of a task's agent and what it then did; the flag says that the start failed, with nothing of the task sent to it.
fn attempt(
    (engine, session, child): (&Arc<Engine>, &Arc<Session>, &Arc<Child>),
    (conn, host): (&Conn, &dyn Host),
    (folder, text, goes_on): (&Path, &str, Option<&str>),
    (choice, phrases): (&Choice, Option<&[String]>),
) -> (Outcome, bool) {
    // A run's task has a bearer of the task tools for as long as it is driven, and its agent is told how deep in runs it is.
    let pass = engine.task_pass(session, child, folder);
    let mut env = TaskEnv::default();
    if let Some(rule) = session.run() {
        env.0
            .push((canoa::brand::RUN_DEPTH.to_owned(), rule.depth.to_string()));
    }
    let context = |env: TaskEnv, task: Option<TaskServer>| ChildContext {
        principal: conn.principal().clone(),
        roots: conn.roots().to_vec(),
        depth: conn.depth() + 1,
        parent_session: session.session_id(),
        env,
        task,
    };
    let server = pass.as_ref().map(|pass| TaskServer {
        url: pass.url.clone(),
        token: pass.token.clone(),
    });
    let open = |context: ChildContext| {
        let link = host.open(&child.source(), context).map_err(|error| {
            Outcome::Failed(format!("{} could not be opened: {error}", child.source()))
        })?;
        let link = Arc::new(link);
        *lock(&child.link) = Some(Arc::clone(&link));
        if child.cancelled() {
            return Err(Outcome::Cancelled);
        }
        let mut work = Work {
            engine,
            session,
            child,
            link,
            choice,
            next: 0,
            said: Said::default(),
            phrases,
            watch: None,
            running: Vec::new(),
            heard: Instant::now(),
            cancelled_at: None,
            takes: None,
            briefed: false,
            failed: false,
            steers: false,
            steer: None,
            later: None,
            steer_from: None,
        };
        let takes = work.initialize()?;
        Ok((work, takes))
    };
    let not_opened = |outcome: Outcome| {
        let failed = !matches!(outcome, Outcome::Cancelled);
        (outcome, failed)
    };
    let (mut work, takes) = match open(context(env.clone(), server)) {
        Ok(opened) => opened,
        Err(outcome) => return not_opened(outcome),
    };
    let given = match &pass {
        None => Given::Nothing,
        Some(_) if takes.mcp(engine.bridge.get().is_some()) => Given::Server,
        Some(pass) => {
            // An agent that takes no MCP server is started again with the address and the bearer in its environment, which its
            // shell's `canoa task` reads: only such an agent is ever given the bearer there.
            work.link.end();
            env.0
                .push((canoa::brand::TASK_URL.to_owned(), pass.url.clone()));
            env.0
                .push((canoa::brand::TASK_TOKEN.to_owned(), pass.token.clone()));
            work = match open(context(env, None)) {
                Ok((work, _)) => work,
                Err(outcome) => return not_opened(outcome),
            };
            Given::Shell
        }
    };
    child
        .untooled
        .store(given == Given::Nothing, Ordering::SeqCst);
    let waits = engine
        .host()
        .and_then(|host| host.kind(&child.source()))
        .is_some_and(|kind| kind == CLAUDE_KIND);
    let mut guide = task_tools::guide(given, waits);
    if let Some(word) = session.run().and_then(|rule| rule.ends_with.as_deref()) {
        let told = format!(
            "End your last message with the word {word} once the whole task is done: a last message without it reads as work left unfinished."
        );
        guide = Some(match guide {
            Some(guide) => format!("{guide}\n{told}"),
            None => told,
        });
    }
    let outcome = match work.exchange(folder, (text, guide.as_deref()), goes_on) {
        Ok(outcome) => outcome,
        Err(outcome) => work.ended_by_error(outcome),
    };
    let unstarted = work.failed && !work.briefed;
    drop(pass);
    (outcome, unstarted)
}

/// What the answer of a turn says of the limit that ended it.
fn limit_meta(turn: &Value) -> Option<Box<LimitHit>> {
    turn.get("_meta")
        .and_then(|meta| meta.get(LIMIT_META_KEY))
        .and_then(|hit| serde_json::from_value::<LimitHit>(hit.clone()).ok())
        .map(Box::new)
}

#[derive(Serialize)]
struct InitializeParams<'a> {
    #[serde(rename = "protocolVersion")]
    protocol_version: u32,
    #[serde(rename = "clientCapabilities")]
    client_capabilities: EmptyObject,
    #[serde(rename = "clientInfo")]
    client_info: ClientInfo,
    #[serde(rename = "_meta", skip_serializing_if = "BTreeMap::is_empty")]
    meta: BTreeMap<&'static str, &'a str>,
}

#[derive(Serialize)]
struct EmptyObject {}

#[derive(Serialize)]
struct ClientInfo {
    name: String,
    version: &'static str,
}

/// What a task's agent is sent in `initialize`: the account, profile and loadout the task chose, under the keys its entry's host
/// reads, and nothing else about the person.
fn initialize_params(choice: &Choice) -> Value {
    let mut meta = BTreeMap::new();
    for (key, value) in [
        (crate::ACCOUNT_META, &choice.account),
        (crate::profile::hosted::PROFILE_META, &choice.profile),
        (crate::profile::hosted::LOADOUT_META, &choice.loadout),
    ] {
        if let Some(value) = value {
            meta.insert(key, value.as_str());
        }
    }
    serde_json::to_value(InitializeParams {
        protocol_version: 1,
        client_capabilities: EmptyObject {},
        client_info: ClientInfo {
            name: format!("{}-delegate", canoa::brand::PROGRAM),
            version: env!("CARGO_PKG_VERSION"),
        },
        meta,
    })
    .unwrap_or_default()
}

/// What an `initialize` answer says of the session's profile and account, as far as a task reads it.
#[derive(serde::Deserialize)]
struct Initialized {
    #[serde(rename = "_meta")]
    meta: InitializedMeta,
}

#[derive(serde::Deserialize)]
struct InitializedMeta {
    /// [`crate::profile::hosted::PROFILE_META`].
    #[serde(rename = "dev.boriken.canoa/profile")]
    profile: Option<ProfileReport>,
    /// [`crate::ACCOUNT_META`].
    #[serde(rename = "dev.boriken.canoa/account")]
    account: Option<AccountReport>,
}

#[derive(serde::Deserialize)]
struct AccountReport {
    name: String,
}

#[derive(serde::Deserialize)]
struct ProfileReport {
    items: Vec<ReportedItem>,
}

#[derive(serde::Deserialize)]
struct ReportedItem {
    key: String,
    layer: String,
    state: String,
    how: String,
}

/// What of its profile an `initialize` answer says the session starts without (an overlay, a hook, a skill, an MCP server, a piece
/// of context), and the account it says the connection runs on.
fn started_with(initialized: &Value) -> (Vec<String>, Option<String>) {
    let Ok(Initialized { meta }) = Initialized::deserialize(initialized) else {
        return (Vec::new(), None);
    };
    let left_out = meta
        .profile
        .into_iter()
        .flat_map(|profile| profile.items)
        .filter(|item| {
            let part = item.key.split('.').next().unwrap_or_default();
            item.state == "refused"
                && matches!(part, "overlay" | "hooks" | "skills" | "mcp" | "context")
        })
        .map(|item| {
            if item.key == "overlay" {
                format!("{}: {}", item.layer, item.how)
            } else {
                format!("{} of {}: {}", item.key, item.layer, item.how)
            }
        })
        .collect();
    (left_out, meta.account.map(|account| account.name))
}

/// A text block of a prompt.
#[derive(serde::Serialize)]
struct TextBlock<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    text: &'a str,
}

/// What `session/prompt` is sent.
#[derive(serde::Serialize)]
struct PromptParams<'a> {
    #[serde(rename = "sessionId")]
    session_id: &'a str,
    prompt: Vec<TextBlock<'a>>,
}

/// A `tool_call` or `tool_call_update`, as far as a task follows which calls are in progress.
#[derive(serde::Deserialize)]
struct CallUpdate {
    #[serde(rename = "toolCallId")]
    id: String,
    title: Option<String>,
    status: Option<String>,
    #[serde(rename = "rawInput")]
    input: Option<Value>,
}

/// The host as the ACP client of a task's agent.
struct Work<'a> {
    engine: &'a Arc<Engine>,
    session: &'a Arc<Session>,
    child: &'a Arc<Child>,
    link: Arc<Link>,
    choice: &'a Choice,
    next: u64,
    said: Said,
    /// The words that name a limit for the task's role.
    phrases: Option<&'a [String]>,
    /// What the agent's program says of its background work, once its session is open.
    watch: Option<Arc<Watch>>,
    /// Tool calls the agent said are in progress, by id, with their titles.
    running: Vec<(String, String)>,
    /// When the agent last sent an update.
    heard: Instant,
    cancelled_at: Option<Instant>,
    /// What the agent's `initialize` said of what it takes.
    takes: Option<Takes>,
    /// Whether a prompt was sent.
    briefed: bool,
    /// Whether a request ended in an error or with no answer.
    failed: bool,
    /// Whether the agent said it takes words in its running turn.
    steers: bool,
    /// Words written to the running turn whose fate the agent has not said.
    steer: Option<steer::InFlight>,
    /// What heads the reply of the later turn that took words written to an earlier one, until that turn is followed.
    later: Option<Heading>,
    /// From when what waits may be written to this turn; none once the agent did not take words in it, so they are its next
    /// prompt.
    steer_from: Option<Instant>,
}

/// What `session/load` and `session/resume` are sent.
#[derive(serde::Serialize)]
struct Reopen<'a> {
    #[serde(rename = "sessionId")]
    session_id: &'a str,
    cwd: &'a str,
    #[serde(rename = "mcpServers")]
    mcp_servers: Vec<String>,
}

impl Work<'_> {
    /// Starts the agent's side: what its `initialize` says of the MCP servers it takes.
    fn initialize(&mut self) -> Result<Takes, Outcome> {
        // The account, profile and loadout are the entry's to accept: its host refuses one it does not offer, and the task then
        // ends saying so.
        let result = self.call("initialize", initialize_params(self.choice))?;
        let (left_out, account) = started_with(&result);
        *lock(&self.child.left_out) = left_out;
        *lock(&self.child.account) = account;
        let takes = Takes::of(&result);
        self.takes = Some(takes);
        self.steers = takes.steer;
        Ok(takes)
    }

    /// Goes on with the agent's earlier session `session`: resumed when the agent can, else loaded (what it replays is no part of
    /// the reply), else refused in words. Its answer.
    fn reopen(&mut self, folder: &Path, session: &str) -> Result<Value, Outcome> {
        let takes = self.takes.unwrap_or(Takes::of(&Value::Null));
        let cwd = folder.to_string_lossy();
        let params = serde_json::to_value(Reopen {
            session_id: session,
            cwd: &cwd,
            mcp_servers: Vec::new(),
        })
        .map_err(|error| Outcome::Failed(format!("the session request: {error}")))?;
        if takes.resume {
            self.call("session/resume", params)
        } else if takes.load {
            let opened = self.call("session/load", params)?;
            self.said = Said::default();
            Ok(opened)
        } else {
            Err(Outcome::Rejected(
                "its agent can neither resume nor load a session, so a follow-up cannot go on with the earlier conversation: start a new run".to_owned(),
            ))
        }
    }

    /// Whether the session's profile report has an applied pre-tool hook. `hooks.NAME.pre-tool.env` is not one.
    fn overlay_guard(opened: &Value) -> bool {
        let Some(report) = opened.get("_meta").and_then(|meta| meta.get(PROFILE_META)) else {
            return false;
        };
        serde_json::from_value::<ReportLines>(report.clone())
            .ok()
            .is_some_and(|report| {
                report
                    .items
                    .iter()
                    .any(|item| item.key.ends_with(".pre-tool") && item.state == "applied")
            })
    }

    /// The task's session on the agent, once `initialize` was answered: the text, then what a run's holder queued, each a turn;
    /// `guide` goes beside the first, as a block of its own.
    fn exchange(
        &mut self,
        folder: &Path,
        (text, guide): (&str, Option<&str>),
        goes_on: Option<&str>,
    ) -> Result<Outcome, Outcome> {
        let (opened, id) = if let Some(session) = goes_on {
            let reopened = self.reopen(folder, session);
            let unresumed = reopened.is_err();
            self.child.unresumed.store(unresumed, Ordering::SeqCst);
            (reopened?, session.to_owned())
        } else {
            let opened = self.call(
                "session/new",
                NewSessionParams {
                    cwd: folder.to_string_lossy().into_owned(),
                    mcp_servers: Vec::new(),
                },
            )?;
            let Some(id) = opened
                .get("sessionId")
                .and_then(Value::as_str)
                .map(str::to_owned)
            else {
                return Err(Outcome::Failed("the agent opened no session".to_owned()));
            };
            (opened, id)
        };
        *lock(&self.child.session) = Some(id.clone());
        self.steers |= steers(opened.get("_meta"));
        let modes = privilege::modes_of(&opened);
        // A mode id means something only to the kind of agent that named it: `auto` of one provider is not another's.
        let same_kind = match (self.session.conn(), self.engine.host()) {
            (Some(conn), Some(host)) => {
                let (parent, child) = (host.kind(conn.entry()), host.kind(&self.child.source()));
                parent.is_some() && parent == child
            }
            _ => false,
        };
        // The approvals the agent's program was started with, which its modes need not say.
        let at_start = opened
            .get("_meta")
            .and_then(|meta| meta.get(PROFILE_META))
            .and_then(|report| report.get(APPROVALS_AT_START))
            .and_then(Value::as_str);
        // A run has no parent: the access of the profile its member names gives the mode.
        // A pre-tool hook the profile allowed is applied in the report: the agent must ask, so the guard can run.
        let guarded = Self::overlay_guard(&opened);
        let wanted = if let Some(rule) = self.session.run() {
            rule.mode(
                self.run_profile().as_deref(),
                &modes.available,
                at_start,
                guarded,
            )
            .map_err(Outcome::Rejected)?
        } else {
            let parent = self.session.mode().filter(|_| same_kind);
            match privilege::choose_mode(parent.as_deref(), &modes.available) {
                Ok(mode) => Some(mode),
                // Its access is set, so it keeps the mode it opened in.
                Err(_) if at_start.is_some() => None,
                Err(why) => return Err(Outcome::Rejected(why)),
            }
        };
        if let Some(wanted) = wanted
            && modes.current.as_deref() != Some(wanted.as_str())
        {
            self.set_mode(&modes, &id, &wanted)?;
        }
        let name = self.child.source();
        let harness = self.engine.source(&name).and_then(|source| source.harness);
        let (model, effort) = crate::vendors::asked_model(
            crate::profile::hosted::harness_identity(harness.as_deref(), &name),
            self.choice.model.as_deref(),
            self.choice.effort.as_deref(),
        )
        .map_err(Outcome::Rejected)?;
        // Setting the model may change what else is offered, as the answer to it then lists.
        let mut offers = opened;
        for (category, wanted, what) in [
            ("model", &model, "model"),
            ("thought_level", &effort, "effort"),
        ] {
            if let Some(wanted) = wanted {
                let answered = self.choose(&offers, &id, (category, what), wanted)?;
                if privilege::lists_options(&answered) {
                    offers = answered;
                }
            }
        }
        // An attempt after one that replied says that its own reply is another's, unless it asks the same words again.
        let mut heading = if self.child.repeating.swap(false, Ordering::SeqCst) {
            lock(&self.child.last_heading).clone()
        } else {
            Heading {
                again: self.child.replied(),
                ..Heading::default()
            }
        };
        lock(&self.child.last_heading).clone_from(&heading);
        self.watch = Some(background::watch(&id));
        let mut mark = waiting::Mark::of(self.watch.as_deref());
        let mut turn = self.prompt(&id, text, guide)?;
        let (stop, limit) = loop {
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
            // An agent out of usage is sent nothing more: what waits is for whoever goes on with the task.
            let phrases = self.phrases;
            let out = |said: &Said, stop: &str, reported: bool| {
                stop == "refusal" && (reported || named_limit(said.last(), phrases).is_some())
            };
            if out(&self.said, &stop, limit_meta(&turn).is_some()) {
                self.child.turn_over(&self.session.store);
                break (stop, limit_meta(&turn));
            }
            // The turn's program has background work open, or turns of its own to take: the task goes on until they end.
            if let Some(after) = mark.after(self.watch.as_deref(), self.steering()) {
                let over = self.wait_for_work(&id, (stop, limit_meta(&turn)), heading, after)?;
                heading = over.heading;
                self.child.turn_over(&self.session.store);
                if out(&self.said, &over.stop, over.limit.is_some()) {
                    break (over.stop, over.limit);
                }
                // What was sent to the task as the wait ended follows as any other words do.
                let Some(next) = self.follow_on(&over.stop) else {
                    break (over.stop, over.limit);
                };
                self.keep_earlier(&over.stop, heading);
                heading = next.heading.clone();
                mark = waiting::Mark::of(self.watch.as_deref());
                turn = self.send_on(&id, &next)?;
                continue;
            }
            // What a run's holder sent while the turn ran is the agent's next prompt, and so is what it did not take.
            self.child.turn_over(&self.session.store);
            let Some(next) = self.follow_on(&stop) else {
                break (stop, limit_meta(&turn));
            };
            self.keep_earlier(&stop, heading);
            heading = next.heading.clone();
            mark = waiting::Mark::of(self.watch.as_deref());
            turn = self.send_on(&id, &next)?;
        };
        self.leave_open();
        if stop == "refusal"
            && let Some(mut hit) = ending_limit(limit.clone(), self.said.last(), self.phrases)
        {
            let inferred_line = (limit.is_none() && hit.source == Source::Inferred).then(|| {
                self.said
                    .last()
                    .lines()
                    .find(|line| named_limit(line, self.phrases).is_some())
                    .map(str::to_owned)
            });
            self.said.without(&hit, self.phrases);
            if let Some(Some(line)) = inferred_line {
                hit.text = Some(line);
            }
            if hit.can_continue() {
                let (text, _, all) = self.said.take();
                return Ok(Outcome::Limited {
                    progress: all.unwrap_or(text),
                    hit,
                });
            }
        }
        // Asked to finish and answering nothing is work left half way, not a message never acted on.
        let asked = self.child.asked_to_finish.load(Ordering::SeqCst);
        if stop != "refusal" && self.said.silent() && !asked {
            return Ok(Outcome::Silent);
        }
        let (text, cut, all) = self.said.take();
        Ok(Outcome::Reply {
            text,
            all,
            stop,
            cut,
            heading: Box::new(heading),
            limit,
        })
    }

    /// The agent's next prompt after a turn that ended with `stop`: what waits for it; else, once, the host's asking a run
    /// whose reply does not end with its word to go on. `None` closes the task to more words.
    fn follow_on(&mut self, stop: &str) -> Option<Queued> {
        self.child.take_sent(self.session);
        if let Some(words) = self.child.waiting_prompt() {
            return Some(words);
        }
        if let Some(word) = self
            .session
            .run()
            .and_then(|rule| rule.ends_with.as_deref())
            && stop == "end_turn"
            && !self.said.silent()
            && !self.said.cut
            && !ends_with_word(self.said.reply(), word)
            && !self.child.asked_to_finish.swap(true, Ordering::SeqCst)
        {
            return Some(Queued {
                prompt: go_on(word),
                heading: Heading {
                    gone_on: true,
                    ..Heading::default()
                },
            });
        }
        let Some(folder) = self.session.run().and_then(|rule| rule.inbox.as_deref()) else {
            return self.child.next_prompt();
        };
        crate::run::inbox::hand_over_or_close(
            folder,
            |words| self.child.queue(words.to_owned()).map(drop),
            || self.child.next_prompt(),
        )
        .unwrap_or_else(|error| {
            tracing::warn!(
                task = self.child.task,
                "the run's inbox was not closed: {error}"
            );
            self.child.next_prompt()
        })
    }

    /// The turn of `next`. The host's own asking to finish is never what a start on another member asks.
    fn send_on(&mut self, session: &str, next: &Queued) -> Result<Value, Outcome> {
        if !next.heading.gone_on {
            lock(&self.child.last_heading).clone_from(&next.heading);
            return self.prompt(session, &next.prompt, None);
        }
        let last = lock(&self.child.last_prompt).clone();
        let turn = self.prompt(session, &next.prompt, None);
        *lock(&self.child.last_prompt) = last;
        turn
    }

    /// Keeps what a turn that words follow replied, now, so that a later turn that fails takes nothing from it. One that
    /// did not end of itself (`stop`) is progress.
    fn keep_earlier(&mut self, stop: &str, heading: Heading) {
        let (reply, cut, all) = self.said.take();
        let limit = self.engine.config.history_bytes;
        let mut turn = Turn {
            reply,
            all,
            heading,
            cut,
            lost: false,
            stopped: None,
        };
        if stop != "end_turn" {
            let wrote = turn.all.take().unwrap_or_else(|| turn.reply.clone());
            keep_progress(&self.session.store, &self.child.task, wrote);
            turn.reply = String::new();
            turn.cut = false;
            turn.stopped = Some(stop.to_owned());
        }
        self.child.keep_turn(turn, limit);
        // A task that will not take it now says so when it ends.
        let _ = self.child.write_replies(&self.session.store, limit);
    }

    /// Keeps what is still running as the agent's turns end: what its program lists, else, for a program that says nothing of
    /// its turns and so nothing of its background work either, what a tool call left open.
    fn leave_open(&self) {
        let listed = self.watch.as_ref().map(|watch| watch.seen());
        let open = match listed {
            Some(seen) if !seen.ended.is_empty() => seen.open.iter().map(waiting::named).collect(),
            _ => self
                .running
                .iter()
                .map(|(_, title)| title.clone())
                .collect(),
        };
        self.child.leave_running(open);
    }

    /// A request that ended in an error on a limit: the work ended on the limit, not on a fault. An agent that says why its
    /// turn failed says a limit too, so its words are searched only when it names no cause, and what a policy stopped is never one.
    fn ended_by_error(&mut self, outcome: Outcome) -> Outcome {
        let hit = match &outcome {
            Outcome::Failed(why) => {
                let said = why.strip_prefix("session/prompt failed: ").unwrap_or(why);
                named_limit(said, self.phrases).map(|mut hit| {
                    hit.text = Some(said.to_owned());
                    hit
                })
            }
            // Neither a limit nor a cause is named: the words are all there is, as in a request that failed.
            Outcome::TurnFailed {
                failure,
                reported: None,
            } if failure.kind.is_none()
                && failure.name.is_none()
                && failure.http_status.is_none() =>
            {
                named_limit(&failure.message, self.phrases).map(|mut hit| {
                    hit.text = Some(failure.message.clone());
                    hit
                })
            }
            Outcome::TurnFailed { failure, reported }
                if failure.kind != Some(FailureKind::Policy) =>
            {
                reported
                    .clone()
                    .filter(|hit| hit.can_continue())
                    .map(|mut hit| {
                        if hit.observed_at == 0 {
                            hit.observed_at = crate::usage_splice::unix_now();
                        }
                        if hit.text.is_none() && !failure.message.trim().is_empty() {
                            hit.text = Some(failure.message.clone());
                        }
                        hit
                    })
            }
            _ => None,
        };
        let Some(hit) = hit else {
            return outcome;
        };
        self.leave_open();
        let (text, _, all) = self.said.take();
        Outcome::Limited {
            progress: without_limit_lines(&all.unwrap_or(text), self.phrases),
            hit,
        }
    }

    /// One turn of the agent's session `session` on `text`, and `guide` as a block of its own: its answer.
    fn prompt(&mut self, session: &str, text: &str, guide: Option<&str>) -> Result<Value, Outcome> {
        self.briefed = true;
        self.steer = None;
        self.later = None;
        self.steer_from = Some(Instant::now());
        self.child.briefed.store(true, Ordering::SeqCst);
        text.clone_into(&mut lock(&self.child.last_prompt));
        let block = |text| TextBlock { kind: "text", text };
        let params = PromptParams {
            session_id: session,
            prompt: core::iter::once(block(text))
                .chain(guide.map(block))
                .collect(),
        };
        let params = serde_json::to_value(params)
            .map_err(|error| Outcome::Failed(format!("the prompt: {error}")))?;
        self.call("session/prompt", params)
    }

    /// Sets the model or effort the task was asked for, when `opened` lists it, and gives the agent's answer; the task is refused,
    /// naming it, when it is not listed, and never runs on another.
    fn choose(
        &mut self,
        opened: &Value,
        session: &str,
        (category, what): (&str, &str),
        wanted: &str,
    ) -> Result<Value, Outcome> {
        let Some((id, option)) = privilege::option_of(opened, category) else {
            return Err(Outcome::Rejected(format!(
                "{} lists no {what} to choose, so {what} {wanted:?} was not set",
                self.child.source()
            )));
        };
        let values = privilege::option_values(option);
        let offered = if values.iter().any(|value| value == wanted) {
            Some(wanted.to_owned())
        } else if category == "model" {
            crate::model_scope::value_resolving_to(option, wanted)
        } else {
            None
        };
        let Some(offered) = offered else {
            return Err(Outcome::Rejected(format!(
                "{what} {wanted:?} is not one {} offers (it offers: {})",
                self.child.source(),
                values.join(", ")
            )));
        };
        match self.call(
            "session/set_config_option",
            SetConfigOptionParams {
                session_id: session,
                config_id: id,
                value: &offered,
            },
        ) {
            Ok(answered) => Ok(answered),
            Err(Outcome::Failed(why)) => Err(Outcome::Rejected(format!(
                "the agent would not take the {what} {wanted:?}: {why}"
            ))),
            Err(other) => Err(other),
        }
    }

    fn set_mode(&mut self, modes: &Modes, session: &str, wanted: &str) -> Result<(), Outcome> {
        let answered = if modes.set_mode {
            self.call(
                "session/set_mode",
                SetModeParams {
                    session_id: session,
                    mode_id: wanted,
                },
            )
        } else if let Some(option) = &modes.option {
            self.call(
                "session/set_config_option",
                SetConfigOptionParams {
                    session_id: session,
                    config_id: option,
                    value: wanted,
                },
            )
        } else {
            return Err(Outcome::Rejected(
                "the agent offers no way to set its mode".to_owned(),
            ));
        };
        match answered {
            Ok(_) => Ok(()),
            Err(Outcome::Failed(why)) => Err(Outcome::Rejected(format!(
                "the agent would not take the mode {wanted}: {why}"
            ))),
            Err(other) => Err(other),
        }
    }

    /// Sends a request and reads until its answer, serving what the agent asks meanwhile.
    fn call(&mut self, method: &str, params: impl Serialize) -> Result<Value, Outcome> {
        let answered = self.ask(method, params);
        self.failed |= matches!(
            answered,
            Err(Outcome::Failed(_) | Outcome::TurnFailed { .. })
        );
        answered
    }

    fn ask(&mut self, method: &str, params: impl Serialize) -> Result<Value, Outcome> {
        self.next += 1;
        let id = self.next;
        let request = RpcRequest {
            jsonrpc: "2.0",
            id,
            method,
            params,
        };
        if !send(&self.link, &request) {
            return Err(self.lost());
        }
        loop {
            if self.child.cancelled() {
                let since = *self.cancelled_at.get_or_insert_with(Instant::now);
                if since.elapsed() > GRACE {
                    return Err(Outcome::Cancelled);
                }
            } else if method == "session/prompt" {
                self.steer_waiting();
            }
            match self.link.receive(Some(POLL)) {
                Ok(Some(bytes)) => {
                    // typed-boundary: free-form ACP JSON-RPC message from child agent
                    let Ok(message) = serde_json::from_slice::<Value>(&bytes) else {
                        continue;
                    };
                    if message.get("method").is_some() {
                        self.incoming(&message);
                    } else if message.get("id") == Some(&Value::from(id)) {
                        if method == "session/prompt" {
                            self.record_spending(&message);
                        }
                        return match message.get("error") {
                            Some(error) => Err(failed_request(method, error)),
                            None => Ok(message.get("result").cloned().unwrap_or(Value::Null)),
                        };
                    } else {
                        self.steer_answered(&message);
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

    /// Keeps what the answer to a prompt says the turn spent, under the account that served it.
    fn record_spending(&self, answer: &Value) {
        let Some(spend) = crate::usage_splice::tap::prompt_spend("", answer) else {
            return;
        };
        let account = lock(&self.child.account).clone();
        lock(&self.child.spending).push(crate::run::spending::Turn::new(account, &spend));
    }

    /// What the agent sent on its own: an update to keep, or a request to answer.
    fn incoming(&mut self, message: &Value) {
        // typed-boundary: free-form ACP JSON-RPC request or notification from child agent
        let method = message.get("method").and_then(Value::as_str).unwrap_or("");
        let id = message.get("id").cloned();
        match (method, id) {
            ("session/update", None) => self.record(&message["params"]["update"]),
            (coqui_acp::steer::NOTIFICATION, None) => self.steered(&message["params"]),
            ("session/request_permission", Some(id)) => self.permission(&id, &message["params"]),
            (_, Some(id)) => {
                let refusal = RpcErrorReply {
                    jsonrpc: "2.0",
                    id,
                    error: RpcRefusal {
                        code: -32601,
                        message: "this host gives a delegated task no files, terminal or other request of its own",
                    },
                };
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
        self.heard = Instant::now();
        if let (Some(conn), Some(session)) = (self.session.conn(), self.session.session_id()) {
            let notice = serde_json::to_value(UpdateEventNotice {
                session_id: &session,
                task_id: &self.child.task,
                update,
            })
            .unwrap_or_default();
            conn.notify(notice, true);
        }
        if kind == "session_info_update" && steers(update.get("_meta")) {
            self.steers = true;
        }
        // A subagent's `ask` is followed as the agent's own is.
        if (kind == "tool_call" || kind == "tool_call_update")
            && let Ok(call) = CallUpdate::deserialize(update)
        {
            let failed = match call.status.as_deref() {
                Some("completed") => Some(false),
                Some("failed" | "cancelled") => Some(true),
                _ => None,
            };
            self.child.call_seen(&call.id, call.input.as_ref(), failed);
        }
        // A subagent's words and calls are its own, not the reply's; its chunks count among those a limit names.
        if update
            .get("_meta")
            .is_some_and(|meta| meta.get(CHILD_META_KEY).is_some())
        {
            if kind == "agent_message_chunk" || kind == "agent_thought_chunk" {
                self.said.thought();
            }
            return;
        }
        if kind == "tool_call" {
            self.said.tool();
        }
        if kind == "tool_call" || kind == "tool_call_update" {
            self.running_call(update);
        }
        if kind == "agent_thought_chunk" {
            self.said.thought();
        }
        if kind == "agent_message_chunk"
            && let Some(text) = update
                .pointer("/content/text")
                .and_then(Value::as_str)
                .filter(|_| update.pointer("/content/type").and_then(Value::as_str) == Some("text"))
        {
            // typed-boundary: free-form ACP session/update message chunk from child agent
            let message = update.get("messageId").and_then(Value::as_str);
            self.said.hear(text, message, limit);
        }
    }

    /// Keeps the tool calls the agent said are in progress, for an agent whose program lists no background work.
    fn running_call(&mut self, update: &Value) {
        let Ok(call) = CallUpdate::deserialize(update) else {
            return;
        };
        match call.status.as_deref() {
            Some("in_progress") if self.running.iter().all(|(known, _)| *known != call.id) => {
                let title = call.title.unwrap_or_else(|| call.id.clone());
                self.running.push((call.id, title));
            }
            Some("completed" | "failed") => self.running.retain(|(known, _)| *known != call.id),
            _ => {}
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
        task["metadata"]["remote"] = Value::Bool(true);
        conn.notify(task_event(&session, &self.child.task, task), false);
    }

    /// Passes a question of the task's agent to the key that handed the task over: no person of this host's is at the other end
    /// of it, so the task waits as `INPUT_REQUIRED` and the key answers with a message of its own. Only an option the agent
    /// offered, or a cancel, reaches the agent.
    /// The profile a run's task runs with: the one it chose, else its agent's first, which its program was started with.
    fn run_profile(&self) -> Option<String> {
        self.choice.profile.clone().or_else(|| {
            let source = self.engine.source(&self.child.source())?;
            source.profiles.into_iter().next().map(|(name, _)| name)
        })
    }

    /// Answers the agent's permission request `id`, and says whether the answer was written.
    fn answer_permission(&mut self, id: &Value, result: &Value) -> bool {
        send(
            &self.link,
            &RpcResult {
                jsonrpc: "2.0",
                id,
                result,
            },
        )
    }

    /// Answers a permission of a run that has nobody to ask: the single refusal the agent offers, which, unlike a cancel,
    /// leaves its turn going. The agent is told that nobody was asked, and the run keeps what was refused.
    fn refuse_unasked(&mut self, id: &Value, params: &Value) {
        let asked = PermissionAsked::deserialize(params).unwrap_or_default();
        let title: String = asked
            .tool_call
            .title
            .filter(|title| !title.is_empty())
            .unwrap_or_else(|| "a tool call".to_owned())
            .chars()
            .map(|character| {
                if character.is_control() {
                    ' '
                } else {
                    character
                }
            })
            .take(REFUSED_CHARS)
            .collect();
        let words = format!(
            "Your request for `{title}` was refused by this host without anybody being asked: this run's approvals are \
             `never`, so there is nobody to ask, and no person refused it. Do not wait for anyone: go on another way, in \
             another form or by another step. If the task cannot be done without it, do the rest and say so in your reply."
        );
        self.child.note_refused(&self.session.store, &title);
        // Queued before the answer goes, so a turn that ends on the refusal still has these words as its next prompt. Once:
        // an agent that asks again while answering them is only refused, and its turn can end.
        if !self.child.told_unasked.swap(true, Ordering::Relaxed) {
            let _ = self.child.queue(words.clone());
        }
        let reject = asked
            .options
            .iter()
            .find(|option| option.kind == "reject_once")
            .map(|option| option.option_id.as_str());
        let result = serde_json::to_value(Unasked {
            outcome: UnaskedOutcome {
                outcome: if reject.is_some() {
                    "selected"
                } else {
                    "cancelled"
                },
                option_id: reject,
            },
            meta: BTreeMap::from([(REFUSAL_META, UnaskedWords { message: &words })]),
        })
        .unwrap_or_default();
        self.answer_permission(id, &result);
    }

    fn key_permission(&mut self, id: &Value, params: &Value) {
        let profile = self.run_profile();
        if self
            .session
            .run()
            .is_some_and(|rule| rule.asks_nobody(profile.as_deref()))
        {
            return self.refuse_unasked(id, params);
        }
        let waiting = Waiting::new();
        let question = self.child.next_question();
        // The key is offered a single allow and the refusals, never an "always": that is written into the person's settings by
        // some agents, and no key may widen what this host's person has set.
        let offered = once_options(&params["options"]);
        let options: Vec<String> = serde_json::from_value::<Vec<Offered>>(offered.clone())
            .unwrap_or_default()
            .into_iter()
            .map(|option| option.option_id)
            .collect();
        let params = &serde_json::to_value(PermissionQuestion {
            tool_call: &params["toolCall"],
            options: offered,
        })
        .unwrap_or_default();
        let mut message = Message::text(
            Role::Agent,
            question.clone(),
            format!("waiting for the caller: {}", self.child.title),
        );
        message.parts.push(Part::data(params.clone()));
        let store = &self.session.store;
        let (child, engine) = (self.child, self.engine);
        let stop = || child.cancelled() || engine.stopped();
        // One question at a time: a permission asked while another waits takes its turn behind it, and its 15 minutes start when
        // it is put. Its answer is the one that took it out of its place, whenever the wait saw it.
        let posed = self.child.pose_in_turn(
            Asked {
                id: question.clone(),
                kind: AskedKind::Permission { options },
                waiting: Arc::clone(&waiting),
                message,
            },
            store,
            &stop,
        );
        let answer = if posed {
            let waited = waiting.wait(&stop, QUESTION_WAIT);
            self.child.settle(&question, &waiting, waited, store)
        } else {
            None
        };
        // The answer may be the last thing the turn waits for.
        self.steer_waiting();
        if self.answer_permission(id, &chosen(params, answer)) {
            waiting.arrival().settle(Fate::Had);
        }
    }

    /// Passes a question of the task's agent to the person on the delegating session's connection. The task reads as waiting on
    /// the person until they answer; no answer, or a connection that ends first, cancels the question.
    fn permission(&mut self, id: &Value, params: &Value) {
        self.said.acted = true;
        // A run's holder is asked as a key from another machine is: through the task's state, never a person's card.
        if self.session.is_remote() || self.session.run().is_some() {
            return self.key_permission(id, params);
        }
        let remote = params["_meta"][META]["remote"] == Value::Bool(true);
        let task = serde_json::to_value(TaskMeta {
            task_id: &self.child.task,
            title: &self.child.title,
            source: self.child.source(),
            remote: remote.then_some(true),
        })
        .unwrap_or_default();
        // A question that came up from an agent on another machine, through a task of this host's own, stays one: the card's
        // task is this one, so it is marked too.
        if remote {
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
            .unwrap_or_else(cancelled_outcome);
        self.answer_permission(id, &result);
    }
}

#[derive(Serialize)]
struct RpcNotification<T> {
    jsonrpc: &'static str,
    method: &'static str,
    params: T,
}

#[derive(Serialize)]
struct RpcRequest<'a, T> {
    jsonrpc: &'static str,
    id: u64,
    method: &'a str,
    params: T,
}

#[derive(Serialize)]
struct RpcResult<'a> {
    jsonrpc: &'static str,
    id: &'a Value,
    result: &'a Value,
}

#[derive(Serialize)]
struct RpcErrorReply {
    jsonrpc: &'static str,
    id: Value,
    error: RpcRefusal,
}

#[derive(Serialize)]
struct RpcRefusal {
    code: i32,
    message: &'static str,
}

#[derive(Serialize)]
struct SessionIdParam<'a> {
    #[serde(rename = "sessionId")]
    session_id: &'a str,
}

#[derive(Serialize)]
struct NewSessionParams {
    cwd: String,
    #[serde(rename = "mcpServers")]
    mcp_servers: Vec<Value>,
}

#[derive(Serialize)]
struct SetConfigOptionParams<'a> {
    #[serde(rename = "sessionId")]
    session_id: &'a str,
    #[serde(rename = "configId")]
    config_id: &'a str,
    value: &'a str,
}

#[derive(Serialize)]
struct SetModeParams<'a> {
    #[serde(rename = "sessionId")]
    session_id: &'a str,
    #[serde(rename = "modeId")]
    mode_id: &'a str,
}

#[derive(Serialize)]
struct TaskEventNotice<'a> {
    #[serde(rename = "sessionId")]
    session_id: &'a str,
    #[serde(rename = "taskId")]
    task_id: &'a str,
    event: TaskEventBody,
}

#[derive(Serialize)]
struct TaskEventBody {
    task: Value,
}

fn task_event(session_id: &str, task_id: &str, task: Value) -> Value {
    serde_json::to_value(TaskEventNotice {
        session_id,
        task_id,
        event: TaskEventBody { task },
    })
    .unwrap_or_default()
}

#[derive(Serialize)]
struct UpdateEventNotice<'a> {
    #[serde(rename = "sessionId")]
    session_id: &'a str,
    #[serde(rename = "taskId")]
    task_id: &'a str,
    update: &'a Value,
}

#[derive(Serialize)]
struct PermissionQuestion<'a> {
    #[serde(rename = "toolCall")]
    tool_call: &'a Value,
    options: Value,
}

#[derive(Serialize)]
struct TaskMeta<'a> {
    #[serde(rename = "taskId")]
    task_id: &'a str,
    title: &'a str,
    source: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    remote: Option<bool>,
}

/// A stop the provider's policy made, read from the words a turn or another machine carried when they carry no structured failure.
/// A usage limit is not one, so it can still move the run.
pub(super) fn policy_of(text: &str) -> Option<TurnFailure> {
    let compact: String = text
        .chars()
        .filter(|letter| !matches!(letter, '_' | ' ' | '-'))
        .flat_map(char::to_lowercase)
        .collect();
    let name = if compact.contains("cyberpolicy") {
        Some("cyberPolicy")
    } else if compact.contains("biopolicy") {
        Some("bioPolicy")
    } else if compact.contains("misalignmentpolicyviolation") {
        Some("misalignmentPolicyViolation")
    } else if compact.contains("providerspolicy")
        || compact.contains("flaggedforpossiblecybersecurity")
        || compact.contains("safetyfilter")
    {
        None
    } else {
        return None;
    };
    let mut failure = TurnFailure::new(text);
    failure.name = name.map(str::to_owned);
    failure.kind = Some(FailureKind::Policy);
    Some(failure)
}

#[cfg(test)]
mod tests {
    use super::{Choice, Said, Work, chosen, ending_limit, initialize_params, started_with};
    use crate::profile::PROFILE_META;
    use coqui_acp_api::{DEFAULT_LIMIT_PHRASES, LimitHit, LimitKind, infer_limit};
    use serde_json::json;

    #[test]
    fn a_profile_report_with_an_applied_pre_tool_hook_is_a_guard() {
        let opened = json!({
            "_meta": { PROFILE_META: { "items": [
                {"key": "hooks.guard.pre-tool", "state": "applied", "how": "the hook"},
                {"key": "hooks.guard.pre-tool.env", "state": "applied"}
            ]}}
        });
        assert!(Work::overlay_guard(&opened));
        let env_only = json!({
            "_meta": { PROFILE_META: { "items": [
                {"key": "hooks.guard.pre-tool.env", "state": "applied"}
            ]}}
        });
        assert!(!Work::overlay_guard(&env_only));
        let off = json!({
            "_meta": { PROFILE_META: { "items": [
                {"key": "hooks.guard.pre-tool", "state": "off"}
            ]}}
        });
        assert!(!Work::overlay_guard(&off));
        assert!(!Work::overlay_guard(&json!({})));
    }

    #[test]
    fn what_a_profile_could_not_give_is_told_with_its_overlay() {
        let item = |key: &str, state: &str| json!({"key": key, "layer": "overlay:house", "state": state, "how": "why"});
        let opened = json!({ "_meta": { PROFILE_META: { "items": [
            item("overlay", "refused"),
            item("hooks.guard.pre-tool", "refused"),
            item("skills.review", "refused"),
            item("skills.other", "applied"),
            item("hooks.guard.stop", "not supported"),
            item("model", "refused"),
        ]}}});
        assert_eq!(
            started_with(&opened).0,
            [
                "overlay:house: why",
                "hooks.guard.pre-tool of overlay:house: why",
                "skills.review of overlay:house: why",
            ]
        );
    }

    #[test]
    fn a_limit_read_from_a_refusals_words_leaves_no_piece_of_them() {
        let words = "Claude AI usage limit reached, try again in 5 hours";
        let mut said = Said::default();
        said.hear(&format!("Half of it is done.\n{words}"), None, 4096);
        let hit = infer_limit(words, DEFAULT_LIMIT_PHRASES).expect("a limit");
        said.without(&hit, None);
        assert_eq!(said.last(), "Half of it is done.");
    }

    /// Whether a turn that said `text` and reported `limit` ended on a limit another member helps with.
    fn moves(text: &str, limit: Option<LimitHit>) -> bool {
        ending_limit(limit.map(Box::new), text, None).is_some_and(|hit| hit.can_continue())
    }

    #[test]
    fn a_limit_the_agent_reported_decides_without_its_words_and_says_when_it_lifts() {
        // Words no phrase matches: only what the agent reported says it was a limit.
        let hit = LimitHit::new(10).kind(LimitKind::UsageQuota);
        assert!(moves("Not today.", Some(hit)));
        // The same words with no report are not read as one.
        assert!(!moves("Not today.", None));
        // A limit that follows the work, or one the harness says does not follow the member, is not one another member helps with.
        let window = LimitHit::new(10).kind(LimitKind::ContextWindow);
        assert!(!moves("Too long.", Some(window)));
        assert!(!moves(
            "A budget.",
            Some(LimitHit::new(10).continuable(false))
        ));
        // Words that name a limit are still read when the agent reported none.
        assert!(moves("You have hit your usage limit.", None));
        // A wait the words name runs from now, not from the clock's zero.
        let now = crate::usage_splice::unix_now();
        let until = ending_limit(None, "rate limit reached, try again in 5 hours", None)
            .and_then(|hit| crate::usage_splice::lapses_at(&hit))
            .expect("a time");
        assert!(
            (now + 5 * 3600 - 5..=now + 5 * 3600 + 5).contains(&until),
            "{until}"
        );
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
    fn the_replies_of_all_turns_fit_history_bytes_and_an_earlier_one_is_not_cut_for_a_later_one() {
        use super::{Child, Heading, Turn, lock};
        let child = Child::new("task-1".to_owned(), "a task".to_owned(), "ana".to_owned());
        for reply in ["report", "ans\u{e9}wer", "\u{e9}nd"] {
            let turn = Turn {
                reply: reply.to_owned(),
                all: None,
                heading: Heading::default(),
                cut: false,
                lost: false,
                stopped: None,
            };
            child.keep_turn(turn, 10);
        }
        let kept: Vec<String> = lock(&child.turns)
            .iter()
            .map(|turn| turn.reply.clone())
            .collect();
        // The letter that would be split is left out.
        assert_eq!(kept, ["report", "ans", ""]);
        assert_eq!(
            child.turn_notes(),
            [
                "the reply of turn 2 was cut at history_bytes",
                "the reply of turn 3 was not kept: the replies reached history_bytes",
            ]
        );
    }

    #[test]
    fn a_reply_is_headed_by_one_line_of_the_words_it_answers_cut_as_a_title_is() {
        let short = super::heading("go\non", Some("question-1".to_owned()));
        assert_eq!(short.answers.as_deref(), Some("go on"));
        assert_eq!(short.question.as_deref(), Some("question-1"));
        let long = super::heading(&"a".repeat(200), None);
        let kept = long.answers.expect("kept");
        assert_eq!(kept.chars().count(), 80, "{kept}");
        assert!(kept.ends_with('\u{2026}'), "{kept}");
    }

    #[test]
    fn a_question_put_while_another_waits_takes_its_turn_or_gives_up_when_told() {
        use super::{Asked, AskedKind, Child, Waiting};
        let store = coqui_a2a::tasks::TaskStore::builder().build();
        let child = Child::new("task-1".to_owned(), "a task".to_owned(), "ana".to_owned());
        let asked = |id: &str, waiting: &std::sync::Arc<Waiting>| Asked {
            id: id.to_owned(),
            kind: AskedKind::Permission {
                options: vec!["yes".to_owned()],
            },
            waiting: std::sync::Arc::clone(waiting),
            message: coqui_a2a::model::Message::default(),
        };
        let first = Waiting::new();
        assert!(child.pose(asked("question-1", &first), &store));
        assert!(!child.pose(asked("question-2", &Waiting::new()), &store));
        assert!(!child.pose_in_turn(asked("question-2", &Waiting::new()), &store, &|| true));
        let next = Waiting::new();
        std::thread::scope(|scope| {
            let behind =
                scope.spawn(|| child.pose_in_turn(asked("question-3", &next), &store, &|| false));
            std::thread::sleep(core::time::Duration::from_millis(300));
            assert!(!behind.is_finished(), "it waits its turn");
            assert_eq!(child.settle("question-1", &first, None, &store), None);
            assert!(behind.join().expect("ends"));
        });
        child
            .answer_to("question-3", super::Answer::Option("yes".to_owned()))
            .expect("the one in its place now");
    }

    #[test]
    fn an_answer_taken_as_the_wait_gave_up_is_the_calls_and_one_after_it_is_a_prompt() {
        use super::{Answer, Asked, AskedKind, Child, Reached, Waiting};
        use serde_json::Value;
        let store = coqui_a2a::tasks::TaskStore::builder().build();
        let child = Child::new("task-1".to_owned(), "a task".to_owned(), "ana".to_owned());
        let ask = |waiting: &std::sync::Arc<Waiting>| {
            let id = child.next_question();
            let asked = Asked {
                id: id.clone(),
                kind: AskedKind::Ask {
                    question: "which?".to_owned(),
                    options: Vec::new(),
                },
                waiting: std::sync::Arc::clone(waiting),
                message: coqui_a2a::model::Message::default(),
            };
            assert!(child.pose(asked, &store));
            id
        };
        // The wait gives up (its time passed), and an answer takes the question before the wait took it out of its place: the
        // holder was told it answered, so the agent is given that answer.
        let waiting = Waiting::new();
        let id = ask(&waiting);
        let waited = waiting.wait(&|| true, core::time::Duration::ZERO);
        assert_eq!(waited, None);
        child
            .answer_to(&id, Answer::Text("blue".to_owned()))
            .expect("taken");
        assert_eq!(
            child.settle(&id, &waiting, waited, &store),
            Some(Value::String("blue".to_owned()))
        );
        // The wait that took the question out first decides: the agent has no answer, and one that comes after is its next prompt,
        // quoting the question, once.
        assert!(child.unanswered().is_empty());
        let waiting = Waiting::new();
        let id = ask(&waiting);
        let waited = waiting.wait(&|| true, core::time::Duration::ZERO);
        assert_eq!(child.settle(&id, &waiting, waited, &store), None);
        assert_eq!(child.unanswered()[0].id, id);
        assert!(child.take_queued().is_empty());
        assert_eq!(
            child.answer_to(&id, Answer::Text("red".to_owned())),
            Ok(Reached::Prompt { with_report: true })
        );
        assert!(child.unanswered().is_empty());
        let queued = child.take_queued();
        assert_eq!(queued.len(), 1, "{queued:?}");
        assert!(queued[0].contains("> which?\n"), "{queued:?}");
        assert!(queued[0].ends_with("\nred"), "{queued:?}");
        let again = child
            .answer_to(&id, Answer::Text("red".to_owned()))
            .expect_err("refused");
        assert!(again.contains("already answered, or has ended"), "{again}");
    }

    #[test]
    fn an_answer_racing_the_end_of_the_wait_reaches_the_agent_exactly_once() {
        use super::{Answer, Asked, AskedKind, Child, Waiting};
        let store = coqui_a2a::tasks::TaskStore::builder().build();
        for round in 0..200 {
            let child = Child::new("task-1".to_owned(), "a task".to_owned(), "ana".to_owned());
            let waiting = Waiting::new();
            assert!(child.pose(
                Asked {
                    id: "question-1".to_owned(),
                    kind: AskedKind::Ask {
                        question: "which?".to_owned(),
                        options: Vec::new(),
                    },
                    waiting: std::sync::Arc::clone(&waiting),
                    message: coqui_a2a::model::Message::default(),
                },
                &store
            ));
            let together = std::sync::Barrier::new(2);
            let (given, taken) = std::thread::scope(|scope| {
                let ending = scope.spawn(|| {
                    together.wait();
                    child.settle("question-1", &waiting, None, &store)
                });
                together.wait();
                let taken = child.answer_to("question-1", Answer::Text("blue".to_owned()));
                (ending.join().expect("ends"), taken)
            });
            let queued = child.take_queued();
            assert_eq!(
                usize::from(given.is_some()) + queued.len(),
                1,
                "round {round}: {given:?} {queued:?} {taken:?}"
            );
            assert!(taken.is_ok(), "round {round}: {taken:?}");
            assert!(child.unanswered().is_empty(), "round {round}");
        }
    }

    #[test]
    fn words_a_reports_answer_carried_and_nobody_read_are_the_next_prompt() {
        use super::Child;
        let store = coqui_a2a::tasks::TaskStore::builder().build();
        let child = Child::new("task-1".to_owned(), "a task".to_owned(), "ana".to_owned());
        // Unread, they stand where they stood: ahead of what came after them.
        child.queue("first".to_owned()).expect("queued");
        let (told, arrival) = child.carry();
        assert_eq!(told, ["first"]);
        child.queue("second".to_owned()).expect("queued");
        child.written(&arrival.expect("followed"), false);
        assert_eq!(child.take_queued(), ["first", "second"]);
        // Read, they are the agent's and no prompt.
        child.queue("third".to_owned()).expect("queued");
        let (_, arrival) = child.carry();
        child.written(&arrival.expect("followed"), true);
        child.turn_over(&store);
        assert!(child.take_queued().is_empty());
        // A turn that ends before the answer was written did not take it.
        let child = Child::new("task-2".to_owned(), "a task".to_owned(), "ana".to_owned());
        child.queue("fourth".to_owned()).expect("queued");
        child.carry();
        child.turn_over(&store);
        assert_eq!(child.take_queued(), ["fourth"]);
    }

    #[test]
    fn a_shell_call_that_runs_task_ask_is_followed_as_that_ask() {
        use super::{Answer, Asked, AskedKind, Child, Fate, Reached, Waiting};
        let store = coqui_a2a::tasks::TaskStore::builder().build();
        let child = Child::new("task-1".to_owned(), "a task".to_owned(), "ana".to_owned());
        let waiting = Waiting::new();
        let command = json!({"command": ["sh", "-c", "canoa task ask 'which?'"]});
        child.call_seen("call-1", Some(&command), None);
        child.asking("question-1", "which?", waiting.arrival());
        assert!(child.pose(
            Asked {
                id: "question-1".to_owned(),
                kind: AskedKind::Ask {
                    question: "which?".to_owned(),
                    options: Vec::new(),
                },
                waiting: std::sync::Arc::clone(&waiting),
                message: coqui_a2a::model::Message::default(),
            },
            &store
        ));
        let Ok(Reached::Waiting(arrival)) =
            child.answer_to("question-1", Answer::Text("blue".to_owned()))
        else {
            panic!("given to the call");
        };
        // Written, and the shell's call still runs: not the agent's yet.
        child.written(&arrival, true);
        assert_eq!(arrival.wait(core::time::Duration::ZERO), Fate::OnItsWay);
        child.call_seen("call-1", None, Some(false));
        assert_eq!(arrival.wait(core::time::Duration::ZERO), Fate::Had);
        assert!(child.take_queued().is_empty());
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

    #[test]
    fn a_policy_stop_is_known_from_its_words_and_a_usage_limit_is_not() {
        let named = super::policy_of(
            "This content was flagged for possible cybersecurity risk. cyberPolicy",
        )
        .expect("a policy stop");
        assert_eq!(named.kind, Some(coqui_acp_api::FailureKind::Policy));
        assert_eq!(named.name.as_deref(), Some("cyberPolicy"));
        assert_eq!(
            super::policy_of("cyberPolicy: usage limit reached")
                .expect("still a policy")
                .name
                .as_deref(),
            Some("cyberPolicy")
        );
        assert!(super::policy_of("usage limit reached").is_none());
        assert_eq!(
            super::policy_of("the safety filter stopped the turn")
                .expect("a filter")
                .kind,
            Some(coqui_acp_api::FailureKind::Policy)
        );
        let flagged = json!({
            "message": "This content was flagged for possible cybersecurity risk. cyberPolicy"
        });
        match super::failed_request("session/prompt", &flagged) {
            super::Outcome::TurnFailed { failure, .. } => {
                assert_eq!(failure.kind, Some(coqui_acp_api::FailureKind::Policy));
                assert_eq!(failure.name.as_deref(), Some("cyberPolicy"));
            }
            super::Outcome::Failed(why) => panic!("a named policy was a plain failure: {why}"),
            _ => panic!("a named policy was not a policy stop"),
        }
        match super::failed_request("session/prompt", &json!({"message": "Internal error"})) {
            super::Outcome::Failed(why) => assert!(why.contains("Internal error"), "{why}"),
            _ => panic!("an unnamed error was not left as a failure"),
        }
    }

    #[test]
    fn a_limit_named_only_in_an_errors_data_is_read() {
        let refused = "API error (status 429): usage limit reached for this plan";
        for data in [
            json!({"message": refused, "http_status": 429}),
            json!({"details": refused}),
            json!(refused),
        ] {
            let error = json!({"code": -32603, "message": "Internal error", "data": data});
            match super::failed_request("session/prompt", &error) {
                super::Outcome::Failed(why) => {
                    assert!(why.contains("Internal error: API error"), "{why}");
                    assert!(super::named_limit(&why, None).is_some(), "{why}");
                }
                _ => panic!("a used-up plan was not a failure with its words"),
            }
        }
        for data in [json!(7), json!({"http_status": 500}), json!(null)] {
            let error = json!({"message": "Internal error", "data": data});
            match super::failed_request("session/prompt", &error) {
                super::Outcome::Failed(why) => {
                    assert_eq!(why, "session/prompt failed: Internal error");
                }
                _ => panic!("an unnamed error was not left as a failure"),
            }
        }
    }

    #[test]
    fn a_low_credit_balance_error_is_read_as_a_credit_limit() {
        for words in [
            "Credit balance is too low · Add funds: https://console.example.com/settings/billing?org=7",
            "API error: insufficient credits to complete request",
            "Request refused: insufficient balance",
            "Account out of credit",
        ] {
            let hit = super::named_limit(words, None)
                .unwrap_or_else(|| panic!("not read as a limit: {words}"));
            assert_eq!(hit.kind, Some(LimitKind::Credit), "{words}: {hit:?}");
            assert!(hit.can_continue(), "{words}: {hit:?}");
        }
    }
}
