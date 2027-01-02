//! `canoa tasks` and `canoa task`: the runs `canoa run` started, listed, shown, waited for, watched and stopped. What a run's agent
//! says (its reports, its questions and their options, its artifacts, its reply) is data: text output shows it with every
//! character a terminal acts on escaped (`run::said`), and `--json` puts it under `reply`, `from_agent` and `task`, apart from
//! what the host says.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "files, threads and the clock are std's"
)]

use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use clap::{Args, Subcommand};
use coqui_a2a::model::{
    Artifact, CancelTaskRequest, SendMessageResponse, StreamResponse, SubscribeToTaskRequest, Task,
};
use coqui_acp_api::TurnFailure;
use coqui_peer_webcrypto::PeerId;
use serde::Serialize;
use serde_json::Value;

use super::commands::print;
use super::run::{POLL, ending, home_key, runs_of};
use super::{Failed, Front, home_of};
use crate::delegate::task_tools::ATTACHED_PATH;
use crate::home::Home;
use crate::run::records::{Run, Runs, state};
use crate::run::{self as runs, clock, link, runner, said};

/// How long `task --stop` waits for the run to end after its cancel.
const STOP_WAIT: Duration = Duration::from_secs(30);
/// How long a wait goes on trying to read the runs when they cannot be read. A test does not wait a minute.
const READ_RETRY: Duration = Duration::from_secs(if cfg!(test) { 3 } else { 60 });
/// The longest an answered run's row may go on showing the question it answered.
const ANSWER_SEEN: Duration = Duration::from_secs(30);
/// The longest the row of a run whose task ended may take to say so: its agent's processes are ended first.
const END_SEEN: Duration = Duration::from_secs(30);
/// The most runs `tasks` lists.
const LIST: usize = 10_000;
/// How long `tasks` keeps showing a run that ended, without `--all`.
const RECENT_MS: i64 = 24 * 60 * 60 * 1000;
/// The most runs one `task watch` or `task wait` follows.
const MAX_IDS: usize = 64;
/// The most characters of an attachment's text shown with its run; `--artifact` prints all of it.
const ATTACHED_SHOWN: usize = 4000;

/// `canoa tasks`.
#[derive(Debug, Args)]
pub(super) struct TasksArgs {
    /// Print the runs as JSON.
    #[arg(long)]
    pub(super) json: bool,
    /// Every run, not only those running and those that ended in the last day.
    #[arg(long)]
    pub(super) all: bool,
}

/// `canoa task`.
#[derive(Debug, Args)]
#[command(args_conflicts_with_subcommands = true, subcommand_negates_reqs = true)]
pub(super) struct TaskArgs {
    #[command(subcommand)]
    pub(super) command: Option<TaskCommand>,
    /// The run's id, as `canoa run` printed it.
    #[arg(required = true)]
    pub(super) id: Option<String>,
    /// Wait for the run to end, or to ask a question.
    #[arg(long)]
    pub(super) wait: bool,
    /// With --wait, stop waiting after this many seconds (the run goes on).
    #[arg(long, requires = "wait")]
    pub(super) timeout: Option<u64>,
    /// With --wait, stop waiting once the agent has sent nothing for this many seconds (the run goes on).
    #[arg(long, requires = "wait")]
    pub(super) idle: Option<u64>,
    /// Cancel the run's task.
    #[arg(long, conflicts_with = "wait")]
    pub(super) stop: bool,
    /// Send TEXT to the run: the answer to the question its agent asks. Else it is for the agent: one
    /// that takes words while it works (Claude Code and Codex do) is given it in the turn that runs; for another, the answer of
    /// its next report or attach call brings it, or it is the next prompt once the turn ends, which for a run of one long turn
    /// is at the end of its work. To a run that ended or was lost, a follow-up: a new run in the same conversation, whose id is
    /// printed. It goes on with the login the run was on while that has room, else with another member of the role, which is
    /// given the session; with none that has room nothing is started (status 10 when usage ran out, else 4).
    #[arg(long, value_name = "TEXT", conflicts_with_all = ["wait", "stop"])]
    pub(super) send: Option<String>,
    /// With --send to a run that ended: while no member of its role (or, for a run given to an agent, its login) has room, wait
    /// instead of refusing.
    #[arg(long, requires = "send")]
    pub(super) wait_for_room: bool,
    /// With --send to a run that ended: the follow-up leaves out of its role the members on the agent entry or account NAME,
    /// in place of what the run left out. More than once if need be; `--not none` leaves out nothing.
    #[arg(long = "not", value_name = "NAME", requires = "send")]
    pub(super) left_out: Vec<String>,
    /// Answer the question or permission the run waits on with one of the options it offers: its number or its whole name,
    /// or its name alone when the options are themselves numbers. Other words answer a question of the agent's as they are.
    #[arg(long, value_name = "OPTION", conflicts_with_all = ["wait", "stop", "send"])]
    pub(super) answer: Option<String>,
    /// Print the run as JSON.
    #[arg(long)]
    pub(super) json: bool,
    /// Print all the text of one artifact of the run: an attachment, by its id or its name, or `result`, its reply.
    #[arg(long, value_name = "NAME", conflicts_with_all = ["wait", "stop", "send", "answer", "json"])]
    pub(super) artifact: Option<String>,
}

/// What `canoa task` does to several runs at once.
#[derive(Debug, Subcommand)]
pub(super) enum TaskCommand {
    /// Print one line per A2A event of each run's task (A2A's own JSON: the task, then each status and artifact update) until
    /// every task ended. A run whose runner has ended prints the task as its row last saw it.
    Watch {
        /// The runs' ids.
        #[arg(required = true)]
        ids: Vec<String>,
    },
    /// Wait for the first of the runs to ask a question (5), to end (its status), for --timeout (7) or for --idle (8), and say
    /// which run it was, its last update and when.
    Wait {
        /// The runs' ids.
        #[arg(required = true)]
        ids: Vec<String>,
        /// Stop waiting after this many seconds (the runs go on).
        #[arg(long)]
        timeout: Option<u64>,
        /// Stop waiting once a run's agent has sent nothing for this many seconds (the runs go on).
        #[arg(long)]
        idle: Option<u64>,
        /// Print the run as JSON.
        #[arg(long)]
        json: bool,
    },
    /// From the shell of a run's agent that takes no MCP server: tell whoever holds the run what you are doing now.
    Report {
        /// What you are doing, in a sentence or two.
        text: String,
        /// How far the work is, 0 to 100.
        #[arg(long)]
        percent: Option<u32>,
    },
    /// From the shell of a run's agent that takes no MCP server: ask whoever holds the run a question, wait for the answer and
    /// print it.
    Ask {
        /// The question, complete in itself.
        question: String,
        /// An answer to choose from (up to 8); none for an answer in words.
        #[arg(long = "option", value_name = "ANSWER")]
        options: Vec<String>,
    },
    /// From the shell of a run's agent that takes no MCP server: hand over a file inside the task's folder, or text, as an
    /// artifact of the task.
    Attach {
        /// The file, inside the task's folder.
        #[arg(required_unless_present = "text", conflicts_with = "text")]
        path: Option<std::path::PathBuf>,
        /// Text to attach in place of a file.
        #[arg(long)]
        text: Option<String>,
        /// The artifact's name: the file's name, or `note` for text, by default.
        #[arg(long)]
        name: Option<String>,
    },
}

/// The state a reader shows for `row` at `now`: `lost` only once its claim lapsed and its runner is gone.
pub(super) fn shown_of<'row>(home: &Home, row: &'row Run, now: f64) -> &'row str {
    row.shown_state(now, |row| runs::runner_gone(home.dir(), row))
}

/// What ends a wait for a run.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Until {
    /// Its end, or a question of its agent's.
    EndOrQuestion,
    /// Its end only: a stopped run waiting for an answer is still to be canceled.
    End,
}

/// How long a wait goes on: `timeout` from its start, `idle` since a run's agent last sent anything, both on the run's clock; and
/// until `canceled` turns true, when its caller gave up on it (the runs go on).
#[derive(Clone, Copy, Default)]
pub(super) struct Limits<'a> {
    pub(super) timeout: Option<Duration>,
    pub(super) idle: Option<Duration>,
    pub(super) canceled: Option<&'a AtomicBool>,
}

fn millis(duration: Duration) -> i64 {
    i64::try_from(duration.as_millis()).unwrap_or(i64::MAX)
}

/// What a row last heard of its agent, in words: the update's kind and how long ago.
fn last_heard(row: &Run, now: i64) -> String {
    let at = row.last_at.unwrap_or(row.created);
    let ago = now.saturating_sub(at).max(0) / 1000;
    let kind = row.last_kind.as_deref().unwrap_or(state::STARTING);
    format!(
        "its last update, {}, came {ago} seconds ago",
        said::shown(kind)
    )
}

/// Reads the rows of `ids` until one ends or, when `until` says so, asks a question: that row. A run that has not, when a limit
/// passes, ends the wait with 7 (`timeout`) or 8 (`idle`), naming the run, its last update and when.
pub(super) fn wait_for(
    home: &Home,
    rows: &Runs,
    ids: &[String],
    limits: Limits<'_>,
    until: Until,
) -> Result<Run, Failed> {
    let started = clock::now_ms();
    // Since when the runs could not be read.
    let mut unread_since = None;
    loop {
        if limits
            .canceled
            .is_some_and(|canceled| canceled.load(Ordering::SeqCst))
        {
            return Err(Failed::run("the wait was canceled by its caller"));
        }
        let mut going = Vec::with_capacity(ids.len());
        let mut unread = None;
        for id in ids {
            let read = rows.get(id).and_then(|row| Ok((row, rows.now()?)));
            let (row, now) = match read {
                Ok((Some(row), now)) => (row, now),
                Ok((None, _)) => return Err(ending(runs::EXIT_USAGE, format!("no run {id}"))),
                Err(error) => {
                    unread = Some(error);
                    break;
                }
            };
            let shown = shown_of(home, &row, now).to_owned();
            if state::is_final(&shown)
                || (until == Until::EndOrQuestion && shown == state::INPUT_REQUIRED)
            {
                return Ok(row);
            }
            going.push((row, shown));
        }
        let now = clock::now_ms();
        let timed_out = limits
            .timeout
            .is_some_and(|timeout| now.saturating_sub(started) >= millis(timeout));
        if let Some(error) = unread {
            // A database that is busy or briefly away says nothing of the run.
            let since = *unread_since.get_or_insert_with(std::time::Instant::now);
            if timed_out {
                return Err(ending(
                    runs::EXIT_TIMEOUT,
                    format!("--timeout passed; the runs could not be read: {error}"),
                ));
            }
            if since.elapsed() >= READ_RETRY {
                return Err(ending(
                    runs::EXIT_UNREADABLE,
                    format!("the runs could not be read: {error}"),
                ));
            }
            std::thread::sleep(POLL);
            continue;
        }
        unread_since = None;
        if let Some(idle) = limits.idle {
            for (row, shown) in &going {
                let at = row.last_at.unwrap_or(row.created);
                if now.saturating_sub(at) >= millis(idle) {
                    return Err(ending(
                        runs::EXIT_IDLE,
                        format!(
                            "run {} is {shown} and its agent has sent nothing for {} seconds (--idle): {}",
                            row.id,
                            idle.as_secs(),
                            last_heard(row, now)
                        ),
                    ));
                }
            }
        }
        if timed_out {
            let each: Vec<String> = going
                .iter()
                .map(|(row, shown)| {
                    format!("run {} is still {shown}: {}", row.id, last_heard(row, now))
                })
                .collect();
            return Err(ending(
                runs::EXIT_TIMEOUT,
                format!("--timeout passed; {}", each.join("; ")),
            ));
        }
        std::thread::sleep(POLL);
    }
}

/// The task the row last saw, as A2A wrote it.
pub(super) fn task_of(row: &Run) -> Option<Task> {
    serde_json::from_str::<Task>(row.task.as_deref()?).ok()
}

/// What a run's agent waits on: a permission its tool asked (`permission`), or a question it asked through `ask` (`ask`).
#[derive(Debug, Default, Serialize)]
pub(super) struct Question {
    /// The id of the status message that asked it, which an answer names.
    pub(super) id: String,
    pub(super) kind: String,
    pub(super) text: String,
    pub(super) options: Vec<Choice>,
}

/// One option of a question.
#[derive(Clone, Debug, Default, Serialize)]
pub(super) struct Choice {
    /// Its number in the order offered, from 1, which answers it.
    pub(super) key: usize,
    pub(super) id: String,
    pub(super) name: String,
}

/// The question the task's status asks, when it is `input_required`.
pub(super) fn question_of(task: &Task) -> Option<Question> {
    if task.status.state != coqui_a2a::model::TaskState::InputRequired {
        return None;
    }
    let message = task.status.message.as_ref()?;
    let data = message.parts.iter().find_map(|part| part.data.as_ref());
    let text_of = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    let options = |list: Option<&Value>, id: &str, name: &str| -> Vec<Choice> {
        list.and_then(Value::as_array)
            .into_iter()
            .flatten()
            .enumerate()
            .map(|(at, option)| match option {
                Value::String(text) => Choice {
                    key: at + 1,
                    id: text.clone(),
                    name: text.clone(),
                },
                other => Choice {
                    key: at + 1,
                    id: text_of(&other[id]),
                    name: text_of(&other[name]),
                },
            })
            .collect()
    };
    let (kind, text, choices) = match data {
        Some(data) if data.get("toolCall").is_some() => (
            "permission",
            text_of(&data["toolCall"]["title"]),
            options(data.get("options"), "optionId", "name"),
        ),
        Some(data) if data.get("question").is_some() => (
            "ask",
            text_of(&data["question"]),
            options(data.get("options"), "id", "name"),
        ),
        _ => ("ask", message.joined_text(), Vec::new()),
    };
    Some(Question {
        id: message.message_id.clone(),
        kind: kind.to_owned(),
        text,
        options: choices,
    })
}

/// The questions the task's agent asked and went on without an answer to, oldest first; none once the task ended.
pub(super) fn unanswered_of(task: &Task) -> Vec<Question> {
    if task.status.state.is_terminal() {
        return Vec::new();
    }
    runner::listed_unanswered(task)
        .into_iter()
        .map(|asked| Question {
            id: asked.id,
            kind: if asked.permission {
                "permission"
            } else {
                "ask"
            }
            .to_owned(),
            text: asked.question,
            options: asked
                .options
                .into_iter()
                .enumerate()
                .map(|(at, option)| Choice {
                    key: at + 1,
                    id: option.clone(),
                    name: option,
                })
                .collect(),
        })
        .collect()
}

/// What the run's agent said, as `--json` gives it apart from the host's own words and beside `reply`: its last status message,
/// the question it waits on, the ones it went on without, the names of its artifacts, all it said in the turn that replied when
/// that is more, the background work it waits for and what was still running when it was left.
#[derive(Debug, Default, Serialize)]
struct FromAgent {
    #[serde(skip_serializing_if = "Option::is_none")]
    status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    question: Option<Question>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    unanswered: Vec<Question>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    artifacts: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    said: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    waits_on: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    left_running: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    stopped_on_move: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    refused_unasked: Vec<String>,
}

fn from_agent(task: &Task) -> FromAgent {
    let question = question_of(task);
    FromAgent {
        status: runner::status_text(task).filter(|_| question.is_none()),
        said: runner::said_text(task),
        waits_on: runner::waits_on(task),
        left_running: runner::left_running(task),
        stopped_on_move: runner::stopped_on_move(task),
        refused_unasked: runner::refused_unasked(task),
        question,
        unanswered: unanswered_of(task),
        artifacts: task
            .artifacts
            .iter()
            .flatten()
            .filter_map(|artifact| artifact.name.clone())
            .collect(),
    }
}

/// Whether `text` is a number.
fn is_number(text: &str) -> bool {
    let text = text.trim();
    text.ends_with(|last: char| last.is_ascii_digit()) && text.parse::<f64>().is_ok()
}

impl Question {
    /// Whether an option is answered by its key: not where the options are themselves numbers, whose keys would be mistaken
    /// for them.
    fn keyed(&self) -> bool {
        !self.options.iter().all(|option| is_number(&option.name))
    }

    /// `option` as a person reads it: its key when that answers it, and its name, escaped.
    fn shown(&self, option: &Choice) -> String {
        let name = said::shown(&option.name);
        if self.keyed() {
            format!("{} {name}", option.key)
        } else {
            name
        }
    }
}

/// The lines that show a question: its words, then each option as `KEY  NAME`, or as its name alone when no key answers it,
/// escaped.
fn question_lines(question: &Question) -> String {
    lines_of("asks", question)
}

/// [`question_lines`] for a question the agent no longer waits on, which `--send` and `--answer` still reach.
fn unanswered_lines(question: &Question) -> String {
    let head = format!(
        "unanswered {} (the agent went on without it)",
        said::shown(&question.id)
    );
    lines_of(&head, question)
}

fn lines_of(head: &str, question: &Question) -> String {
    let mut lines = format!("{head}: {}", said::shown(&question.text));
    for option in &question.options {
        let name = said::shown(&option.name);
        if question.keyed() {
            lines.push_str(&format!("\n  {}  {name}", option.key));
        } else {
            lines.push_str(&format!("\n  {name}"));
        }
    }
    lines
}

/// The option of `question` that `said` names: by its whole name, else by its key where one answers it, its id, or its whole
/// name in any case. Never by a beginning of one.
fn option_named<'a>(question: &'a Question, said: &str) -> Option<&'a Choice> {
    let said = said.trim();
    let only = |names: &dyn Fn(&Choice) -> bool| {
        let mut found = question.options.iter().filter(|option| names(option));
        match (found.next(), found.next()) {
            (Some(option), None) => Some(option),
            _ => None,
        }
    };
    let lower = said.to_lowercase();
    only(&|option| option.name.trim() == said)
        .or_else(|| {
            let key = said.parse::<usize>().ok().filter(|_| question.keyed())?;
            only(&|option| option.key == key)
        })
        .or_else(|| only(&|option| option.id == said))
        .or_else(|| only(&|option| option.name.trim().to_lowercase() == lower))
}

/// Whether `--answer` refuses `said`, which names no option of `question`: a permission takes nothing else, and a number was
/// meant for an option there is not.
fn refuses(question: &Question, said: &str) -> bool {
    question.kind != "ask" || (!question.options.is_empty() && is_number(said))
}

/// Why `said` names no option of `question`, with those that there are.
fn not_an_option(question: &Question, said: &str) -> String {
    let options: Vec<String> = question
        .options
        .iter()
        .map(|option| question.shown(option))
        .collect();
    let by = if question.keyed() {
        "the number or the whole name"
    } else {
        "the whole name"
    };
    let words = if question.kind == "ask" {
        "; --send gives it as your own words"
    } else {
        ""
    };
    format!(
        "{said:?} is not an option of the question: answer with {by} of one ({}){words}",
        options.join(", ")
    )
}

/// Says each part of its profile the run's agent started without, and each job still running when its agent was left, beside the reply,
/// which a caller may be reading alone.
fn say_left_out(front: &dyn Front, task: Option<&Task>) {
    for line in task.into_iter().flat_map(runner::left_out) {
        front.say(&format!(
            "{}: {}",
            canoa::brand::PROGRAM,
            said::shown(&line)
        ));
    }
    for call in task.into_iter().flat_map(runner::refused_unasked) {
        front.say(&format!(
            "{}: refused without asking anybody: {}",
            canoa::brand::PROGRAM,
            said::shown(&call)
        ));
    }
    for job in task.into_iter().flat_map(runner::stopped_on_move) {
        front.say(&format!(
            "{}: stopped when the run left {}",
            canoa::brand::PROGRAM,
            said::shown(&job)
        ));
    }
    for job in task.into_iter().flat_map(runner::left_running) {
        front.say(&format!(
            "{}: still running when the run ended, and stopped with it: {}",
            canoa::brand::PROGRAM,
            said::shown(&job)
        ));
    }
}

/// `read` of the runs, tried again for as long as a wait goes on trying: a database that is busy or briefly away says nothing of the
/// run.
///
/// # Errors
///
/// It still fails after [`READ_RETRY`].
fn read_again<T, E: core::fmt::Display>(
    mut read: impl FnMut() -> Result<T, E>,
) -> Result<T, Failed> {
    let started = std::time::Instant::now();
    loop {
        match read() {
            Ok(read) => return Ok(read),
            Err(error) if started.elapsed() >= READ_RETRY => return Err(Failed::run(error)),
            Err(_) => std::thread::sleep(POLL),
        }
    }
}

/// Prints the run's reply (to `out` when named), or the question it waits on, and ends with the status its state gives.
pub(super) fn finish(
    front: &dyn Front,
    home: &Home,
    row: &Run,
    rows: &Runs,
    (json, out): (bool, Option<&Path>),
) -> Result<(), Failed> {
    let now = read_again(|| rows.now())?;
    let shown = shown_of(home, row, now).to_owned();
    let task = task_of(row);
    say_left_out(front, task.as_ref());
    let reply = task.as_ref().and_then(runner::result_text);
    if let (Some(out), Some(reply)) = (out, &reply) {
        std::fs::write(out, reply).map_err(Failed::run)?;
    }
    if json {
        print(front, &row_json(row, &shown)?)?;
    } else if let Some(question) = task.as_ref().and_then(question_of) {
        print(front, &question_lines(&question))?;
    } else if out.is_none()
        && let Some(reply) = &reply
    {
        print(front, &said::shown(reply))?;
    }
    exit_failure(row, &shown, task.as_ref())
}

/// The failure, with its status and why, that the run's `shown` state ends a command with; none for a run that completed or goes
/// on.
pub(super) fn exit_failure(row: &Run, shown: &str, task: Option<&Task>) -> Result<(), Failed> {
    match runs::exit_of(shown, row.last_kind.as_deref()) {
        Some(runs::EXIT_COMPLETED) | None => Ok(()),
        Some(status) => Err(ending(status, why_of(row, shown, task))),
    }
}

/// The run `id` of `home`, as its row holds it: refused (2) when `id` could not be a run's or the home has no such run.
pub(super) fn look(rows: &Runs, id: &str) -> Result<Run, Failed> {
    if !runs::is_id(id) {
        return Err(Failed::usage(format!("{id:?} is not a run's id")));
    }
    rows.get(id)
        .map_err(Failed::run)?
        .ok_or_else(|| Failed::usage(format!("no run {id}")))
}

/// The state a reader shows for `row` now, and the failure that state ends a command with.
pub(super) fn standing_of(
    home: &Home,
    rows: &Runs,
    row: &Run,
) -> Result<(String, Result<(), Failed>), Failed> {
    let now = read_again(|| rows.now())?;
    let shown = shown_of(home, row, now).to_owned();
    let failure = exit_failure(row, &shown, task_of(row).as_ref());
    Ok((shown, failure))
}

/// Why a run ended the way it did, in words; what its agent said in it is escaped.
fn why_of(row: &Run, shown: &str, task: Option<&Task>) -> String {
    // A script reads the row's one word; a person is also told what failed.
    let reason = task.and_then(runner::status_text);
    let why = match (row.why.as_deref(), &reason) {
        (Some(runs::NOT_STARTED_WHY), Some(reason)) => Some(format!("not started: {reason}")),
        // The status message begins with the row's words and says what happened.
        (Some(runs::STOPPED_SHORT_WHY), Some(reason)) => Some(format!(
            "{reason}; `{} task {} --send \"go on\"` goes on with it",
            canoa::brand::PROGRAM,
            row.id
        )),
        // The status message says the policy stopped it, in the provider's words.
        (Some(runs::POLICY_WHY), Some(reason)) => Some(reason.clone()),
        _ => row.why.clone(),
    };
    // The harness's own name for the failure and its kind, after the words.
    let named = task.and_then(runner::failure).map(|failure| {
        let name = failure.name.map(|name| format!("error {name}"));
        let kind = failure
            .kind
            .map(|kind| format!("kind {}", String::from(kind)));
        let named: Vec<String> = name.into_iter().chain(kind).collect();
        named.join(", ")
    });
    let said = why
        .or(reason)
        .map(|why| match &named {
            Some(named) if !named.is_empty() => format!("{why} ({named})"),
            _ => why,
        })
        .map(|why| format!(": {}", said::shown(&why)))
        .unwrap_or_default();
    match shown {
        state::LOST => format!(
            "run {} was lost: its runner ended without a final state",
            row.id
        ),
        state::INPUT_REQUIRED => {
            let question = task.and_then(question_of);
            let how = match question.as_ref().map(|question| question.kind.as_str()) {
                Some("permission") => "--answer OPTION",
                Some(_)
                    if question
                        .as_ref()
                        .is_some_and(|question| !question.options.is_empty()) =>
                {
                    "--answer OPTION or --send TEXT"
                }
                _ => "--send TEXT",
            };
            format!(
                "run {} waits for an answer and keeps its seat meanwhile ({} task {} {how})",
                row.id,
                canoa::brand::PROGRAM,
                row.id
            )
        }
        _ => format!("run {} is {shown}{said}", row.id),
    }
}

/// A run as `--json` writes it: its reply first, where a parent finds it, then what else its agent said, the row, and its task
/// as A2A writes it.
#[derive(Serialize)]
struct Printed<'a> {
    id: &'a str,
    state: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    reply: Option<String>,
    /// The replies one by one, when `reply` holds several.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    replies: Vec<runner::Reply>,
    #[serde(skip_serializing_if = "Option::is_none")]
    from_agent: Option<FromAgent>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    left_out: Vec<String>,
    /// Why the agent said its turn failed.
    #[serde(skip_serializing_if = "Option::is_none")]
    failure: Option<TurnFailure>,
    #[serde(flatten)]
    row: serde_json::Map<String, Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    task: Option<Task>,
}

/// The row as JSON, with the state a reader shows, every character a terminal acts on escaped.
pub(super) fn row_json(row: &Run, shown: &str) -> Result<String, Failed> {
    let mut fields = match serde_json::to_value(row).map_err(Failed::run)? {
        Value::Object(fields) => fields,
        _ => return Err(Failed::run(format!("run {} has no fields", row.id))),
    };
    for own in ["id", "state", "task"] {
        fields.remove(own);
    }
    if let Some(login) = &row.login {
        let login = crate::run::seats::shown_login(login).into_owned();
        fields.insert("login".to_owned(), Value::String(login));
    }
    let task = task_of(row);
    let printed = Printed {
        id: &row.id,
        state: shown,
        reply: task.as_ref().and_then(runner::result_text),
        replies: task.as_ref().map(runner::replies).unwrap_or_default(),
        from_agent: task.as_ref().map(from_agent),
        left_out: task.as_ref().map(runner::left_out).unwrap_or_default(),
        failure: task.as_ref().and_then(runner::failure),
        row: fields,
        task,
    };
    Ok(said::json_line(
        &serde_json::to_string(&printed).map_err(Failed::run)?,
    ))
}

/// The text of an artifact; `None` for one that holds none.
fn text_of(artifact: &Artifact) -> Option<String> {
    artifact
        .parts
        .iter()
        .any(|part| part.text.is_some())
        .then(|| runner::joined(artifact).replace("\r\n", "\n"))
}

/// The file an attachment was read from, under the run's folder; none for text, or for a path that would leave the folder.
fn file_of(row: &Run, artifact: &Artifact) -> Option<String> {
    let within = Path::new(artifact.metadata.as_ref()?.get(ATTACHED_PATH)?.as_str()?);
    if !within
        .components()
        .all(|part| matches!(part, Component::Normal(_)))
    {
        return None;
    }
    let mut path = PathBuf::from(&row.folder);
    path.extend(within.components());
    Some(path.display().to_string())
}

/// An attachment's text as its run shows it: all of it, or its first [`ATTACHED_SHOWN`] characters and how to read the rest.
fn cut(run: &str, artifact: &str, text: &str) -> String {
    let Some((end, _)) = text.char_indices().nth(ATTACHED_SHOWN) else {
        return said::shown(text);
    };
    // The command is one to copy, so only a name no shell reads anything into goes in it.
    let plain = artifact
        .chars()
        .all(|character| character.is_ascii_alphanumeric() || "._-".contains(character));
    let option = if plain {
        format!("--artifact {artifact}")
    } else {
        "--json".to_owned()
    };
    format!(
        "{}\n[{ATTACHED_SHOWN} of {} characters; all of it: {} task {run} {option}]",
        said::shown(&text[..end]),
        text.chars().count(),
        canoa::brand::PROGRAM
    )
}

/// What a run that ended left: its reply, then each attachment under its id and name, with its text or, for a file, its path.
fn left_by(row: &Run, task: &Task) -> Vec<String> {
    let mut lines: Vec<String> = runner::result_text(task)
        .iter()
        .map(|reply| said::shown(reply))
        .collect();
    if runner::said_text(task).is_some() {
        let which = if runner::replies(task).is_empty() {
            "this reply"
        } else {
            "these replies"
        };
        lines.push(format!(
            "[more was said before {which}: {} task {} --json has all of it, under from_agent.said]",
            canoa::brand::PROGRAM,
            row.id
        ));
    }
    let attached = task
        .artifacts
        .iter()
        .flatten()
        .filter(|artifact| artifact.name.as_deref() != Some("result"));
    for artifact in attached {
        let name = artifact.name.as_deref().unwrap_or_default();
        // One line: a name is the agent's and may hold a line break.
        let head = format!("--- {}: {name}", artifact.artifact_id).replace(['\r', '\n'], " ");
        if let Some(path) = file_of(row, artifact) {
            lines.push(said::shown(&format!("{head} (file: {path})")));
            continue;
        }
        lines.push(said::shown(&head));
        lines.push(text_of(artifact).map_or_else(
            || "(not text: --json has its bytes)".to_owned(),
            |text| cut(&row.id, &artifact.artifact_id, &text),
        ));
    }
    lines
}

/// `task ID --artifact NAME`: all the text of the artifact with that id, else of the one with that name.
fn print_artifact(front: &dyn Front, row: &Run, wanted: &str) -> Result<(), Failed> {
    let task = task_of(row);
    let all: Vec<&Artifact> = task
        .iter()
        .flat_map(|task| task.artifacts.iter().flatten())
        .collect();
    let named: Vec<&Artifact> = all
        .iter()
        .copied()
        .filter(|artifact| artifact.name.as_deref() == Some(wanted))
        .collect();
    let by_id = all
        .iter()
        .copied()
        .find(|artifact| artifact.artifact_id == wanted);
    let found = match (by_id, named.as_slice()) {
        (Some(found), _) | (None, &[found]) => found,
        (None, []) => {
            return Err(Failed::usage(format!(
                "run {} has no artifact {wanted:?}",
                row.id
            )));
        }
        (None, several) => {
            let ids: Vec<String> = several
                .iter()
                .map(|artifact| said::shown(&artifact.artifact_id))
                .collect();
            return Err(Failed::usage(format!(
                "run {} has several artifacts named {wanted:?}: name one by its id ({})",
                row.id,
                ids.join(", ")
            )));
        }
    };
    let Some(text) = text_of(found) else {
        let kept = file_of(row, found)
            .map(|path| format!(": the file is {}", said::shown(&path)))
            .unwrap_or_default();
        return Err(Failed::usage(format!("{wanted:?} is not text{kept}")));
    };
    print(front, &said::shown(&text))
}

/// Prints a run as `task ID` and a wait do: its line, then the question it waits on and, once it ended, what it left; `--json` its row.
/// Ends with the status the run's state gives.
fn told(
    front: &dyn Front,
    (home, rows): (&Home, &Runs),
    row: &Run,
    json: bool,
) -> Result<(), Failed> {
    show(front, home, row, rows, (json, false))?;
    let (shown, failure) = standing_of(home, rows, row)?;
    let task = task_of(row);
    say_left_out(front, task.as_ref());
    if !json && let Some(task) = task {
        if let Some(question) = question_of(&task) {
            print(front, &question_lines(&question))?;
        }
        if !state::is_final(&shown) {
            for question in unanswered_of(&task) {
                print(front, &unanswered_lines(&question))?;
            }
        }
        if state::is_final(&shown) {
            for line in left_by(row, &task) {
                print(front, &line)?;
            }
        }
    }
    failure
}

/// Prints one run's line, or its JSON.
pub(super) fn show(
    front: &dyn Front,
    home: &Home,
    row: &Run,
    rows: &Runs,
    (json, id_only): (bool, bool),
) -> Result<(), Failed> {
    let now = read_again(|| rows.now())?;
    let shown = shown_of(home, row, now);
    if json {
        return print(front, &row_json(row, shown)?);
    }
    if id_only {
        return print(front, &row.id);
    }
    print(front, &line_of(row, shown))
}

fn line_of(row: &Run, shown: &str) -> String {
    let who = row
        .role
        .as_deref()
        .map(|role| format!("role {role}"))
        .into_iter()
        .chain(row.agent.clone())
        .chain(
            row.login
                .as_deref()
                .map(|login| crate::run::seats::shown_login(login).into_owned()),
        )
        .collect::<Vec<_>>()
        .join(" ");
    // A run that waits on its question holds its seat on the login meanwhile, which a reader counting a role's room needs to see.
    let waits = if shown == state::INPUT_REQUIRED {
        "  (keeps its seat while it waits)"
    } else if shown == state::WORKING
        && task_of(row).is_some_and(|task| !runner::waits_on(&task).is_empty())
    {
        "  (waits for its background work)"
    } else {
        ""
    };
    said::shown(&format!(
        "{}  {shown:<14}  {who}  {}{waits}",
        row.id,
        row.title.as_deref().unwrap_or("")
    ))
}

/// `canoa tasks`.
pub(super) fn tasks(args: &TasksArgs, front: &dyn Front) -> Result<(), Failed> {
    let home = home_of(front)?;
    let rows = runs_of(&home)?;
    let kept = listed(&home, &rows, args.all)?;
    if args.json {
        let mut lines = Vec::with_capacity(kept.len());
        for (row, shown) in &kept {
            lines.push(row_json(row, shown)?);
        }
        return print(front, &format!("[{}]", lines.join(",")));
    }
    for (row, shown) in &kept {
        print(front, &line_of(row, shown))?;
    }
    Ok(())
}

/// The runs `tasks` lists, newest first, each with the state a reader shows: those running and those that ended in the last day,
/// or every one (`all`).
pub(super) fn listed(home: &Home, rows: &Runs, all: bool) -> Result<Vec<(Run, String)>, Failed> {
    let (listed, now) = rows.list(LIST).map_err(Failed::run)?;
    let since = runner::now_ms() - RECENT_MS;
    Ok(listed
        .into_iter()
        .map(|row| {
            let shown = shown_of(home, &row, now).to_owned();
            (row, shown)
        })
        .filter(|(row, shown)| {
            all || !state::is_final(shown) || row.ended.unwrap_or(row.created) >= since
        })
        .collect())
}

/// The ids a command names, each checked as a run's.
pub(super) fn ids_of(ids: &[String]) -> Result<Vec<String>, Failed> {
    if ids.is_empty() {
        return Err(Failed::usage("name at least one run"));
    }
    if ids.len() > MAX_IDS {
        return Err(Failed::usage(format!("at most {MAX_IDS} runs at once")));
    }
    for id in ids {
        if !runs::is_id(id) {
            return Err(Failed::usage(format!("{id:?} is not a run's id")));
        }
    }
    let mut kept: Vec<String> = Vec::with_capacity(ids.len());
    for id in ids {
        if !kept.contains(id) {
            kept.push(id.clone());
        }
    }
    Ok(kept)
}

fn seconds(value: Option<u64>) -> Option<Duration> {
    value.map(Duration::from_secs)
}

/// `canoa task`.
pub(super) fn task(args: &TaskArgs, front: &dyn Front) -> Result<(), Failed> {
    match &args.command {
        Some(TaskCommand::Watch { ids }) => return watch(&ids_of(ids)?, front),
        Some(TaskCommand::Report { text, percent }) => {
            let report = super::task_agent::Report {
                text,
                percent: *percent,
            };
            return super::task_agent::call(front, "report", report);
        }
        Some(TaskCommand::Ask { question, options }) => {
            let ask = super::task_agent::Ask { question, options };
            return super::task_agent::call(front, "ask", ask);
        }
        Some(TaskCommand::Attach { path, text, name }) => {
            // A path is the file this shell names, wherever in the folder it stands; the run checks it is inside.
            let path = match path {
                Some(path) => Some(
                    std::env::current_dir()
                        .map_err(|error| Failed::run(format!("this shell's folder: {error}")))?
                        .join(path)
                        .to_string_lossy()
                        .into_owned(),
                ),
                None => None,
            };
            let attach = super::task_agent::Attach {
                path,
                text: text.as_deref(),
                name: name.as_deref(),
            };
            return super::task_agent::call(front, "attach", attach);
        }
        Some(TaskCommand::Wait {
            ids,
            timeout,
            idle,
            json,
        }) => {
            let ids = ids_of(ids)?;
            let home = home_of(front)?;
            let rows = runs_of(&home)?;
            let limits = Limits {
                timeout: seconds(*timeout),
                idle: seconds(*idle),
                canceled: None,
            };
            let ended = wait_for(&home, &rows, &ids, limits, Until::EndOrQuestion)?;
            return told(front, (&home, &rows), &ended, *json);
        }
        None => {}
    }
    let id = args.id.as_deref().unwrap_or_default();
    if !runs::is_id(id) {
        return Err(Failed::usage(format!("{id:?} is not a run's id")));
    }
    let home = home_of(front)?;
    let rows = runs_of(&home)?;
    let row = look(&rows, id)?;
    if let Some(wanted) = &args.artifact {
        return print_artifact(front, &row, wanted);
    }
    if args.stop {
        let ended = stopped(&home, &rows, row)?;
        let now = rows.now().map_err(Failed::run)?;
        let shown = shown_of(&home, &ended, now).to_owned();
        if args.json {
            print(front, &row_json(&ended, &shown)?)?;
        } else {
            print(front, &line_of(&ended, &shown))?;
        }
        return stop_failure(&ended, &shown);
    }
    if let Some(text) = &args.send {
        let left_out = not_of(&args.left_out)?;
        return send(
            front,
            (&home, &rows),
            row,
            Sent::Text(text.clone()),
            (args.wait_for_room, args.json, left_out.as_deref()),
        );
    }
    if let Some(option) = &args.answer {
        return send(
            front,
            (&home, &rows),
            row,
            Sent::Option(option.clone()),
            (false, args.json, None),
        );
    }
    if args.wait {
        let limits = Limits {
            timeout: seconds(args.timeout),
            idle: seconds(args.idle),
            canceled: None,
        };
        let ended = wait_for(&home, &rows, &[id.to_owned()], limits, Until::EndOrQuestion)?;
        return told(front, (&home, &rows), &ended, args.json);
    }
    told(front, (&home, &rows), &row, args.json)
}

/// What reaches the run's runner: its pipe, the home's key and the key the row records for the runner.
pub(super) struct Reach {
    pub(super) name: crate::pipe::PipeName,
    pub(super) identity: cabuya::auth::Identity,
    pub(super) runner: PeerId,
}

pub(super) fn reach_of(home: &Home, row: &Run) -> Result<Reach, Failed> {
    let name = runs::pipe_name(home.dir(), &row.id).map_err(Failed::run)?;
    let identity = home_key(home).map_err(Failed::run)?;
    let runner: PeerId = row
        .runner_key
        .as_deref()
        .and_then(|key| key.parse().ok())
        .ok_or_else(|| Failed::run(format!("run {} has no key on record", row.id)))?;
    Ok(Reach {
        name,
        identity,
        runner,
    })
}

/// How a stop came out once the run `ended` shows `shown`: canceled is what was asked; any other end says how it ended.
pub(super) fn stop_failure(ended: &Run, shown: &str) -> Result<(), Failed> {
    if shown == state::CANCELED {
        Ok(())
    } else {
        Err(ending(
            runs::exit_of(shown, ended.last_kind.as_deref()).unwrap_or(runs::EXIT_FAILED),
            why_of(ended, shown, task_of(ended).as_ref()),
        ))
    }
}

/// Cancels the run's task through its runner's pipe, and waits for the row to say so: the run as it ended.
pub(super) fn stopped(home: &Home, rows: &Runs, row: Run) -> Result<Run, Failed> {
    let now = rows.now().map_err(Failed::run)?;
    let shown = shown_of(home, &row, now).to_owned();
    if state::is_final(&shown) {
        return Err(ending(
            runs::EXIT_USAGE,
            format!("run {} had already ended: {shown}", row.id),
        ));
    }
    let (row, task) = started_task(home, rows, row)?;
    let task_id = task.id;
    let reach = reach_of(home, &row)?;
    let answered = link::dial(&reach.name, (reach.identity, reach.runner), |client| {
        client.cancel_task(&CancelTaskRequest {
            id: task_id,
            ..CancelTaskRequest::default()
        })
    })
    .map_err(|error| match error {
        link::DialError::NotListening => ending(
            runs::EXIT_LOST,
            format!("run {}'s runner is not running", row.id),
        ),
        link::DialError::Failed(why) => Failed::run(why),
    })?;
    answered.map_err(|error| Failed::run(format!("the run refused to stop: {error}")))?;
    // An agent may take a while to end after its cancel: that is said in its own words, never as a --timeout no one gave.
    let limits = Limits {
        timeout: Some(STOP_WAIT),
        idle: None,
        canceled: None,
    };
    let ended = match wait_for(
        home,
        rows,
        core::slice::from_ref(&row.id),
        limits,
        Until::End,
    ) {
        Err(failed) if i32::from(failed.status) == runs::EXIT_TIMEOUT => {
            return Err(ending(
                runs::EXIT_STOPPING,
                format!(
                    "run {} was asked to stop and had not ended {} seconds later; it may still be ending: see `{} task {} --wait`",
                    row.id,
                    STOP_WAIT.as_secs(),
                    canoa::brand::PROGRAM,
                    row.id
                ),
            ));
        }
        other => other?,
    };
    Ok(ended)
}

/// The run's row once its task has begun, and the task: a run just started may not have it yet, since its runner records it
/// once the agent took the brief.
fn started_task(home: &Home, rows: &Runs, row: Run) -> Result<(Run, Task), Failed> {
    let deadline = clock::after(Duration::from_secs(30));
    let mut row = row;
    loop {
        if let Some(task) = task_of(&row) {
            return Ok((row, task));
        }
        let now = rows.now().map_err(Failed::run)?;
        if state::is_final(shown_of(home, &row, now)) || clock::passed(deadline) {
            return Err(Failed::run(format!(
                "run {} has not started its task",
                row.id
            )));
        }
        std::thread::sleep(Duration::from_millis(200));
        row = rows
            .get(&row.id)
            .map_err(Failed::run)?
            .ok_or_else(|| Failed::run(format!("run {} is gone", row.id)))?;
    }
}

/// An option chosen, as the data part of an answer writes it (ACP's permission outcome).
#[derive(Serialize)]
struct Chosen<'a> {
    outcome: ChosenOutcome<'a>,
}

#[derive(Serialize)]
struct ChosenOutcome<'a> {
    outcome: &'static str,
    #[serde(rename = "optionId")]
    option_id: &'a str,
}

/// What `--send` and `--answer` give a run.
pub(super) enum Sent {
    Text(String),
    Option(String),
}

/// What came of words or an option given to a run.
pub(super) enum Delivered {
    /// They answered the question with this id, with the option named, or in their own words when none was.
    Answered {
        question: String,
        option: Option<Choice>,
    },
    /// They answer the question with this id and the agent has not been seen to have them; if it goes on without them, they
    /// are its next prompt.
    OnItsWay {
        question: String,
        option: Option<Choice>,
    },
    /// They answered a question the agent had gone on without: they are a prompt that quotes it, given as `with_report` says.
    Late {
        question: String,
        option: Option<Choice>,
        with_report: bool,
    },
    /// They wait for the agent: its running turn is given them when it takes words then, and `with_report` when the answer of
    /// its next `report` or `attach` call can carry them; else, or when its turn ends first, they are its next prompt.
    /// `already` when the same words already waited, so these were not queued.
    Queued { with_report: bool, already: bool },
    /// The run had ended: they started a follow-up.
    FollowedUp(Box<super::run::Begun>),
}

/// What reached a run, as `--json` writes it.
#[derive(Serialize)]
pub(super) struct Taken<'a> {
    pub(super) id: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) answered: Option<&'a str>,
    /// The option the answer took.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) option: Option<&'a Choice>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) queued: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) with_report: Option<bool>,
    /// The same words already waited for the agent: they are given once.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) already: Option<bool>,
    /// The question the words answer after its agent went on: they are queued, not its call's result.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) late: Option<&'a str>,
    /// The question the words answer while the agent has not been seen to have them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) on_its_way: Option<&'a str>,
}

impl Delivered {
    /// What reached run `id`, as `--json` writes it; `None` for a follow-up, which is shown as the run it started.
    pub(super) fn taken<'a>(&'a self, id: &'a str) -> Option<Taken<'a>> {
        match self {
            Self::Answered { question, option } => Some(Taken {
                id,
                answered: Some(question),
                option: option.as_ref(),
                queued: None,
                with_report: None,
                already: None,
                late: None,
                on_its_way: None,
            }),
            Self::OnItsWay { question, option } => Some(Taken {
                id,
                answered: None,
                option: option.as_ref(),
                queued: None,
                with_report: None,
                already: None,
                late: None,
                on_its_way: Some(question),
            }),
            Self::Late {
                question,
                option,
                with_report,
            } => Some(Taken {
                id,
                answered: None,
                option: option.as_ref(),
                queued: Some(true),
                with_report: Some(*with_report),
                already: None,
                late: Some(question),
                on_its_way: None,
            }),
            Self::Queued {
                with_report,
                already,
            } => Some(Taken {
                id,
                answered: None,
                option: None,
                queued: Some(true),
                with_report: Some(*with_report),
                already: already.then_some(true),
                late: None,
                on_its_way: None,
            }),
            Self::FollowedUp(_) => None,
        }
    }
}

/// The message that gives `sent` to `task`: it names the question it answers when it answers one.
fn message_of(task: &Task, question: Option<&Question>, sent: &Sent) -> coqui_a2a::model::Message {
    use coqui_a2a::model::{Message, Part, Role};
    let mut message = match sent {
        Sent::Text(text) => {
            Message::text(Role::User, format!("send-{}", runs::new_id()), text.clone())
        }
        Sent::Option(option) => Message {
            message_id: format!("answer-{}", runs::new_id()),
            role: Role::User,
            parts: vec![Part::data(
                serde_json::to_value(Chosen {
                    outcome: ChosenOutcome {
                        outcome: "selected",
                        option_id: option,
                    },
                })
                .unwrap_or_default(),
            )],
            ..Message::default()
        },
    };
    message.task_id = Some(task.id.clone());
    message.context_id.clone_from(&task.context_id);
    if let Some(question) = question {
        let mut metadata = serde_json::Map::new();
        metadata.insert(
            crate::delegate::run::ANSWERS.to_owned(),
            Value::String(question.id.clone()),
        );
        message.metadata = Some(metadata);
    }
    message
}

/// The name that stands for no one in `--not`.
const NO_ONE: &str = "none";

/// What `--not` asks of a follow-up: nothing given keeps what its run left out, `none` alone leaves out nothing.
pub(super) fn not_of(names: &[String]) -> Result<Option<Vec<String>>, Failed> {
    if names.iter().any(|name| name == NO_ONE) {
        if names.iter().any(|name| name != NO_ONE) {
            return Err(Failed::usage(format!(
                "`not {NO_ONE}` leaves out nothing, so it stands alone"
            )));
        }
        return Ok(Some(Vec::new()));
    }
    Ok((!names.is_empty()).then(|| names.to_vec()))
}

/// `task ID --send TEXT` and `task ID --answer OPTION`, as [`deliver`] gives them, printed.
fn send(
    front: &dyn Front,
    (home, rows): (&Home, &Runs),
    row: Run,
    sent: Sent,
    (wait, json, left_out): (bool, bool, Option<&[String]>),
) -> Result<(), Failed> {
    let id = row.id.clone();
    let delivered = deliver(front, (home, rows), row, (sent, wait, left_out))?;
    if let Some(taken) = delivered.taken(&id) {
        if json {
            let line = serde_json::to_string(&taken).map_err(Failed::run)?;
            return print(front, &said::json_line(&line));
        }
        let what = match &delivered {
            Delivered::Answered { question, option } => format!(
                "answered {} {}",
                said::shown(question),
                option.as_ref().map_or_else(
                    || "in your words".to_owned(),
                    |option| {
                        let name = said::shown(&option.name);
                        if is_number(&option.name) {
                            format!("with option {name}")
                        } else {
                            format!("with option {} {name}", option.key)
                        }
                    }
                )
            ),
            Delivered::OnItsWay { question, .. } => format!(
                "your answer to {} is on its way: the agent has not taken it yet, and if it goes on without it, it is its next prompt",
                said::shown(question)
            ),
            Delivered::Late {
                question,
                with_report,
                ..
            } => format!(
                "the agent went on without {}: your words are queued with the question, and {}",
                said::shown(question),
                if *with_report {
                    "the agent is given them in the answer of its next report or attach, or as its next prompt if its turn ends first"
                } else {
                    "are its next prompt once its turn ends"
                }
            ),
            Delivered::Queued { already: true, .. } => "the same words already wait for the agent: they are given once, not queued again".to_owned(),
            Delivered::Queued { with_report: true, .. } => "queued: the agent is given it in the turn that runs, when it takes words then, else in the answer of its next report or attach, or as its next prompt if its turn ends first".to_owned(),
            _ => "queued: the agent is given it in the turn that runs, when it takes words then, else as its next prompt once that turn ends".to_owned(),
        };
        return print(front, &format!("run {id}: {what}"));
    }
    let Delivered::FollowedUp(begun) = delivered else {
        return Ok(());
    };
    let shown = super::run::Shown {
        detach: true,
        json,
        out: None,
    };
    super::run::after(front, (home, rows), *begun, shown)
}

/// Gives `sent` to the run `row`, through its runner's pipe while the run's work goes on. Words answer the question the agent
/// asked through `ask`, else they wait for its next `report` or `attach` call, or its next prompt; an option answers the
/// question or permission it waits on. Each answer names the question it answers, so the first of two wins and the other is told. Words to a run that
/// ended are a follow-up, and so is an answer to a question the run ended without. `left_out`, when given, is what that
/// follow-up leaves out of its role; a run still at work takes none.
pub(super) fn deliver(
    front: &dyn Front,
    (home, rows): (&Home, &Runs),
    row: Run,
    (sent, wait, left_out): (Sent, bool, Option<&[String]>),
) -> Result<Delivered, Failed> {
    let now = rows.now().map_err(Failed::run)?;
    let shown = shown_of(home, &row, now).to_owned();
    if state::is_final(&shown) {
        return match sent {
            // A question the run ended without an answer to goes with the words, so the agent knows what they may answer.
            Sent::Text(text) => {
                let text =
                    match task_of(&row).and_then(|task| runner::listed_unanswered(&task).pop()) {
                        Some(asked) if !text.trim().is_empty() => asked.prompt(&text),
                        _ => text,
                    };
                let text = prepend_inbox(home, &row.id, text);
                follow_up_when(front, (home, rows), &row, (&text, wait, left_out))
                    .map(|begun| Delivered::FollowedUp(Box::new(begun)))
            }
            Sent::Option(said) => {
                let left = task_of(&row)
                    .and_then(|task| runner::listed_unanswered(&task).pop())
                    .filter(|asked| asked.options.contains(&said));
                let Some(asked) = left else {
                    return Err(ending(
                        runs::EXIT_USAGE,
                        format!("run {} has ended ({shown}): it asks nothing", row.id),
                    ));
                };
                front.say(&format!(
                    "run {} ended without an answer to {}: yours starts a follow-up with it",
                    row.id,
                    said::shown(&asked.id)
                ));
                follow_up_when(
                    front,
                    (home, rows),
                    &row,
                    (&asked.prompt(&said), wait, left_out),
                )
                .map(|begun| Delivered::FollowedUp(Box::new(begun)))
            }
        };
    }
    if left_out.is_some() {
        return Err(ending(
            runs::EXIT_USAGE,
            format!(
                "run {} is still going: `not` sets what its follow-up leaves out, so send it once the run ended",
                row.id
            ),
        ));
    }
    let (row, task) = started_task(home, rows, row)?;
    let waiting = question_of(&task);
    // The one asked last is the one an answer that came late is for; words answer no permission.
    let left = unanswered_of(&task)
        .into_iter()
        .rfind(|asked| matches!(sent, Sent::Option(_)) || asked.kind == "ask");
    let answers = match (&sent, &waiting) {
        (Sent::Option(_), Some(question)) => Some(question),
        (Sent::Text(_), Some(question)) if question.kind == "ask" => Some(question),
        (Sent::Option(_), None) if left.is_none() => {
            return Err(ending(
                runs::EXIT_USAGE,
                format!(
                    "run {} asks nothing now: --send TEXT gives its agent a prompt",
                    row.id
                ),
            ));
        }
        _ => left.as_ref(),
    };
    let went_on =
        answers.is_some_and(|answers| left.as_ref().is_some_and(|left| left.id == answers.id));
    // What names an option is sent as that option's id; other words are the answer to a question of the agent's, as they are,
    // and answer no permission.
    let (sent, option) = match (answers, sent) {
        (Some(question), Sent::Option(said)) => match option_named(question, &said) {
            Some(option) => (Sent::Option(option.id.clone()), Some(option.clone())),
            None if refuses(question, &said) => {
                return Err(ending(runs::EXIT_USAGE, not_an_option(question, &said)));
            }
            None => (Sent::Text(said), None),
        },
        (Some(question), Sent::Text(said)) => match option_named(question, &said) {
            Some(option) => (Sent::Text(option.id.clone()), Some(option.clone())),
            None => (Sent::Text(said), None),
        },
        (_, sent) => (sent, None),
    };
    // Words to a working run are written and the command returns. The runner queues them. A question is still answered
    // over the pipe, and so is an empty send.
    if answers.is_none()
        && let Sent::Text(text) = &sent
        && !text.is_empty()
    {
        let posted =
            runs::inbox::post(&runs::run_dir(home.dir(), &row.id), text).map_err(|error| {
                Failed::run(format!(
                    "run {}: the words were not queued: {error}",
                    row.id
                ))
            })?;
        // A run whose work just ended takes none: its runner says so below, and the words start a follow-up.
        if posted != runs::inbox::Posted::Closed {
            return Ok(Delivered::Queued {
                with_report: task
                    .metadata
                    .as_ref()
                    .and_then(|said| said.get(crate::delegate::run::WITH_REPORT))
                    .is_some_and(|tooled| tooled == true),
                already: posted == runs::inbox::Posted::Already,
            });
        }
    }
    let message = message_of(&task, answers, &sent);
    let answered = dialled(home, &row, &message)?;
    let refused = match answered {
        Ok(Ok(response)) => {
            return Ok(match answers {
                Some(question) => {
                    // The runner says which it was: the call may have ended since the row was read.
                    if marked(&response, crate::delegate::run::ON_ITS_WAY) {
                        return Ok(Delivered::OnItsWay {
                            question: question.id.clone(),
                            option,
                        });
                    }
                    seen_answered(home, rows, &row.id, &question.id);
                    if marked(&response, crate::delegate::run::LATE) {
                        Delivered::Late {
                            question: question.id.clone(),
                            option,
                            with_report: marked(&response, crate::delegate::run::WITH_REPORT),
                        }
                    } else {
                        Delivered::Answered {
                            question: question.id.clone(),
                            option,
                        }
                    }
                }
                None => Delivered::Queued {
                    with_report: marked(&response, crate::delegate::run::WITH_REPORT),
                    already: marked(&response, crate::delegate::run::ALREADY),
                },
            });
        }
        Ok(Err(coqui_a2a::ClientError::Remote(error))) => error.message,
        Ok(Err(error)) => return Err(Failed::run(format!("run {}: {error}", row.id))),
        Err(link::DialError::NotListening) => "its runner has ended".to_owned(),
        Err(link::DialError::Failed(why)) => return Err(Failed::run(why)),
    };
    // Words that came as the run's work ended start a follow-up once its row says it ended.
    let ended = refused.starts_with("the task has ended") || refused == "its runner has ended";
    let text = match (&sent, answers) {
        (Sent::Text(text), None) => Some(text.clone()),
        // A late answer is not lost to the run's end: it goes on with the question it answers.
        (Sent::Text(text) | Sent::Option(text), Some(question)) if went_on => Some(
            crate::delegate::run::Unanswered {
                id: question.id.clone(),
                question: question.text.clone(),
                options: Vec::new(),
                permission: question.kind == "permission",
            }
            .prompt(text),
        ),
        _ => None,
    };
    if let (Some(text), true) = (&text, ended) {
        // A refusal as one attempt's work ends is not the run's end: while the row does not end, the runner is asked again, so
        // the words are never refused for hours by a run that shows as working.
        let mut taken = None;
        let ended = ended_row(
            home,
            rows,
            &row.id,
            ENDING_QUIET,
            &|line| front.say(line),
            &mut || {
                let again = dialled(home, &row, &message_of(&task, answers, &sent))?;
                if let Ok(Ok(response)) = again {
                    taken = Some(marked(&response, crate::delegate::run::WITH_REPORT));
                }
                Ok(taken.is_some())
            },
        )?;
        let Some(row) = ended else {
            let with_report = taken.unwrap_or_default();
            return Ok(match answers {
                Some(question) => Delivered::Late {
                    question: question.id.clone(),
                    option,
                    with_report,
                },
                None => Delivered::Queued {
                    with_report,
                    already: false,
                },
            });
        };
        return follow_up_when(front, (home, rows), &row, (text, wait, None))
            .map(|begun| Delivered::FollowedUp(Box::new(begun)));
    }
    // An answer that came after the run ended: its question was answered, or ended with it.
    if let (Some(question), true) = (answers, ended) {
        return Err(ending(
            runs::EXIT_USAGE,
            format!(
                "run {} has ended: its question {} was answered or ended with it",
                row.id,
                said::shown(&question.id)
            ),
        ));
    }
    Err(ending(
        runs::EXIT_USAGE,
        format!("run {} refused it: {}", row.id, said::shown(&refused)),
    ))
}

/// Words that were sent while run `id` worked, ahead of `text`. A file that cannot be read leaves `text` as it was.
fn prepend_inbox(home: &Home, id: &str, text: String) -> String {
    let lines = match runs::inbox::take(&runs::run_dir(home.dir(), id)) {
        Ok(lines) => lines,
        Err(error) => {
            tracing::warn!("run {id}: words waiting for it were not read: {error}");
            return text;
        }
    };
    if lines.is_empty() {
        return text;
    }
    let mut all = lines.join("\n\n");
    if !text.trim().is_empty() {
        all.push_str("\n\n");
        all.push_str(&text);
    }
    all
}

/// What the runner of `row` says to `message`.
fn dialled(
    home: &Home,
    row: &Run,
    message: &coqui_a2a::model::Message,
) -> Result<Result<Result<SendMessageResponse, coqui_a2a::ClientError>, link::DialError>, Failed> {
    let reach = reach_of(home, row)?;
    Ok(link::dial(
        &reach.name,
        (reach.identity, reach.runner),
        |client| client.send_message(&coqui_a2a::model::SendMessageRequest::new(message.clone())),
    ))
}

/// Whether the task a runner answered a message with has `key` in its metadata.
fn marked(response: &SendMessageResponse, key: &str) -> bool {
    matches!(response, SendMessageResponse::Task(task) if task
        .metadata
        .as_ref()
        .is_some_and(|metadata| metadata.contains_key(key)))
}

/// Waits, up to [`ANSWER_SEEN`], until run `id`'s row no longer shows the question `asked`, waited on or unanswered, so a `wait` or `task` started after
/// the answer reads what came of it, never the question it answered.
fn seen_answered(home: &Home, rows: &Runs, id: &str, asked: &str) {
    let until = std::time::Instant::now() + ANSWER_SEEN;
    while std::time::Instant::now() < until {
        let (Ok(Some(row)), Ok(now)) = (rows.get(id), rows.now()) else {
            return;
        };
        let shown = shown_of(home, &row, now);
        let still = !state::is_final(shown)
            && task_of(&row).is_some_and(|task| {
                let waited = question_of(&task).filter(|_| shown == state::INPUT_REQUIRED);
                waited
                    .into_iter()
                    .chain(unanswered_of(&task))
                    .any(|question| question.id == asked)
            });
        if !still {
            return;
        }
        std::thread::sleep(POLL);
    }
}

/// How long the row of a run whose work ended may stay unwritten before the wait for it is said.
const ENDING_QUIET: Duration = Duration::from_secs(5);

/// The ended row of run `id`, whose runner says its work has ended, or `None` once `taken` says the runner took the words
/// after all. The runner writes the row only once it has stopped serving, so the wait has no limit: words given up on here
/// would be lost. A run that goes on with another attempt refuses them for a moment only, so it is asked again after each
/// `quiet`.
fn ended_row(
    home: &Home,
    rows: &Runs,
    id: &str,
    quiet: Duration,
    say: &dyn Fn(&str),
    taken: &mut dyn FnMut() -> Result<bool, Failed>,
) -> Result<Option<Run>, Failed> {
    let ids = [id.to_owned()];
    let mut said = false;
    loop {
        let limits = Limits {
            timeout: Some(quiet),
            ..Limits::default()
        };
        match wait_for(home, rows, &ids, limits, Until::End) {
            Err(failed) if i32::from(failed.status) == runs::EXIT_TIMEOUT => {
                if taken()? {
                    return Ok(None);
                }
                if !said {
                    said = true;
                    say(&format!(
                        "run {id}'s work has ended and its runner is still ending: waiting for its row before the follow-up starts"
                    ));
                }
            }
            read => return read.map(Some),
        }
    }
}

/// How long a `--wait-for-room` waits between two looks, and how long a refused try is left before the next.
const ROOM_STEP: Duration = Duration::from_secs(30);
/// How long a follow-up of a run given to an agent waits at most for its login's provider to answer a usage reading.
const LOGIN_READ_LIMIT: Duration = Duration::from_secs(10);

/// Why a run given to an agent by name cannot be followed up yet: its login is out of usage until `until` (Unix seconds).
#[derive(Clone, Debug, PartialEq, Eq)]
struct LoginUsedUp {
    what: String,
    until: i64,
}

/// Milliseconds of a database `Timestamp`.
fn read_ms(at: coqui_acp_api::guatiao::Timestamp) -> i64 {
    at.seconds()
        .saturating_mul(1000)
        .saturating_add(i64::from(at.nanoseconds() / 1_000_000))
}

/// Whether the login of a run given to an agent by name is known to be out of usage at `now_secs` (Unix seconds on the run's
/// clock), and until when. A newest reading taken after the run ended that shows room lifts any refill the row named; a time
/// that has passed, or none known, starts the follow-up (`None`).
fn login_used_up(
    row_ran_out: Option<&crate::delegate::run::RanOut>,
    row_ended_ms: i64,
    last: Option<&runs::readings::Last>,
    limits: &[runs::readings::Limit],
    model: Option<&str>,
    now_secs: i64,
) -> Option<LoginUsedUp> {
    let row_refill = row_ran_out.and_then(|out| {
        out.refills_at
            .filter(|&at| at > now_secs)
            .map(|until| LoginUsedUp {
                what: out.what.clone(),
                until,
            })
    });
    if let Some(last) = last
        && let Some(report) = last.report.as_ref().filter(|report| report.supported)
    {
        let newer_than_row = read_ms(last.read_at) > row_ended_ms;
        if runs::readings::shows_room(report, model, now_secs) {
            if row_ran_out.is_none() || newer_than_row {
                return None;
            }
        } else if let Some(reason) = runs::readings::blocker(report, model, now_secs)
            && let Some(until) = reason.until().filter(|&at| at > now_secs)
        {
            let from_reading = LoginUsedUp {
                what: reason.text(),
                until,
            };
            return Some(match row_refill {
                Some(from_row) if !newer_than_row => from_row,
                _ => from_reading,
            });
        }
    }
    if let Some(from_row) = row_refill {
        return Some(from_row);
    }
    // Nobody said when it refills, so the time kept for the roles is a guess and the person's own message is tried.
    if row_ran_out.is_some_and(|out| out.refills_at.is_none()) {
        return None;
    }
    limits
        .iter()
        .filter(|limit| limit.holds(model, last, now_secs) && limit.until != i64::MAX)
        .map(|limit| limit.until)
        .max()
        .map(|until| LoginUsedUp {
            what: "a turn on it was refused for a limit".to_owned(),
            until,
        })
}

/// An account a follow-up may go to, as canoa.cfg names it, to read its usage by.
type Account = (String, crate::config::AccountConfig);

/// The logins a follow-up of a run given to `agent`, which ran on `login`, may go to: every account of the pool the entry runs
/// on when `login` is one of them, since a pool moves a session to its next account; else `login` alone. No account where
/// canoa.cfg has none for the login or `agent` is no harness: then only what is already kept of it is read.
fn follow_up_logins(
    config: &crate::config::Config,
    agent: &str,
    login: &str,
) -> Vec<(String, Option<Account>)> {
    use crate::config::{AccountConfig, EntryKind};
    let Some(EntryKind::Harness {
        harness,
        options,
        accounts,
        ..
    }) = config
        .entries
        .iter()
        .find(|entry| entry.name == agent)
        .map(|entry| &entry.kind)
    else {
        return vec![(login.to_owned(), None)];
    };
    let account_of = |name: &str| -> Option<(String, Option<Account>)> {
        let account = if name == coqui_acp_api::LOCAL_ACCOUNT {
            let mut local = AccountConfig::local(harness);
            if let Some(folder) = &options.login_dir {
                local.id = crate::kind::login_dir::usage_id(folder, harness);
            }
            local
        } else {
            config.accounts.get(name)?.clone()
        };
        let login = runs::seats::account_login(name, &account);
        Some((login, Some((name.to_owned(), account))))
    };
    let pool = accounts.first().and_then(|name| config.pools.get(name));
    let pooled: Vec<_> = pool
        .into_iter()
        .flat_map(|pool| &pool.accounts)
        .filter_map(|name| account_of(name))
        .collect();
    if pooled.iter().any(|(each, _)| each == login) {
        return pooled;
    }
    let own = account_of(login)
        .or_else(|| account_of(coqui_acp_api::LOCAL_ACCOUNT).filter(|(each, _)| each == login));
    vec![own.unwrap_or_else(|| (login.to_owned(), None))]
}

/// Asks the provider of `account` for its newest usage reading, bounded by [`LOGIN_READ_LIMIT`], and keeps a report that came
/// back under `login` for every process of the home. A timeout here only ends the wait for the reading.
fn refresh_login_reading(
    config: &crate::config::Config,
    home: &Home,
    (login, (name, account)): (&str, &Account),
) {
    let Ok(store) = crate::accounts::Accounts::open(config, home.dir()) else {
        return;
    };
    let Ok(book) = runs::seats::SeatBook::open(&runs::dir(home.dir()), "follow-usage", None) else {
        return;
    };
    let (config, name, account, login) = (
        config.clone(),
        name.clone(),
        account.clone(),
        login.to_owned(),
    );
    let (sender, receiver) = mpsc::channel();
    let _ = std::thread::Builder::new()
        .name("canoa-follow-usage".to_owned())
        .spawn(move || {
            let _ = book.ask_usage(&login, true, || {
                crate::options::usage_report_for(
                    &config,
                    (&name, &account),
                    &store,
                    &crate::options::limits::Endpoints::default(),
                )
            });
            let _ = sender.send(());
        });
    let _ = receiver.recv_timeout(LOGIN_READ_LIMIT);
}

/// Waits up to [`ROOM_STEP`] in [`POLL`] steps, ending early once `until` (Unix seconds on the run's clock) has passed or `ready`
/// says to look again now.
fn wait_step(until: Option<i64>, mut ready: impl FnMut() -> bool) {
    let end = std::time::Instant::now() + ROOM_STEP;
    while std::time::Instant::now() < end {
        if until.is_some_and(|at| clock::now_ms() / 1000 >= at) || ready() {
            return;
        }
        let left = end.saturating_duration_since(std::time::Instant::now());
        std::thread::sleep(left.min(POLL));
    }
}

/// Holds back the follow-up of a run given to an agent by name (`row.role.is_none()`) while every login it may go to is known to
/// be out of usage: refuses with [`runs::EXIT_USED_UP`] without `wait`, or waits with `wait` until the first refill, or a newer
/// reading that shows room.
fn wait_for_named_login(
    front: &dyn Front,
    (home, rows): (&Home, &Runs),
    config: &crate::config::Config,
    row: &Run,
    wait: bool,
) -> Result<(), Failed> {
    let row_ran_out = task_of(row).and_then(|task| {
        let kept = task.metadata.as_ref()?.get(crate::delegate::run::RAN_OUT)?;
        serde_json::from_value::<crate::delegate::run::RanOut>(kept.clone()).ok()
    });
    let row_ended_ms = row.ended.unwrap_or(row.created);
    let agent = row.agent.as_deref().unwrap_or_default();
    let ran_on = row
        .login
        .clone()
        .or_else(|| runs::seats::login_of(config, agent, None))
        .unwrap_or_default();
    let logins = follow_up_logins(config, agent, &ran_on);
    let readings = runs::readings::Readings::new().ok();
    let last_of = |login: &str| readings.as_ref()?.last(rows, login).ok().flatten();
    let mut tried = std::collections::BTreeMap::<&str, std::time::Instant>::new();
    let mut said = false;
    loop {
        let mut out = Vec::new();
        for (login, account) in &logins {
            let ran_out = row_ran_out.as_ref().filter(|_| *login == ran_on);
            let mut last = last_of(login);
            let stale = last.as_ref().is_none_or(|last| {
                !last.fresh() || (ran_out.is_some() && read_ms(last.read_at) <= row_ended_ms)
            });
            let may_try = tried
                .get(login.as_str())
                .is_none_or(|at| at.elapsed() >= runs::readings::FRESH);
            if stale
                && may_try
                && readings.is_some()
                && let Some(account) = account
            {
                refresh_login_reading(config, home, (login, account));
                tried.insert(login, std::time::Instant::now());
                last = last_of(login);
            }
            let limits = readings
                .as_ref()
                .and_then(|readings| readings.limits(rows, login).ok())
                .unwrap_or_default();
            let Some(blocked) = login_used_up(
                ran_out,
                row_ended_ms,
                last.as_ref(),
                &limits,
                row.model.as_deref(),
                clock::now_ms() / 1000,
            ) else {
                return Ok(());
            };
            out.push((blocked, login.as_str(), last.map(|last| last.read_at)));
        }
        // The one that refills first says until when.
        let Some((blocked, login, _)) = out.iter().min_by_key(|(blocked, ..)| blocked.until) else {
            return Ok(());
        };
        let shown = if login.is_empty() {
            "the run's login".to_owned()
        } else {
            format!("login {}", runs::seats::shown_login(login))
        };
        let until = crate::utc::rfc3339_unix(blocked.until);
        if !wait {
            return Err(ending(
                runs::EXIT_USED_UP,
                format!(
                    "run {} was not followed up: {shown} ran out of usage ({}); it refills at {until}",
                    row.id, blocked.what
                ),
            ));
        }
        if !said {
            said = true;
            front.say(&format!(
                "waiting for room for a follow-up of run {} until {until}: {shown} ran out of usage ({})",
                row.id, blocked.what
            ));
        }
        wait_step(Some(blocked.until), || {
            out.iter()
                .any(|(_, login, seen)| last_of(login).map(|now| now.read_at) != *seen)
        });
    }
}

/// [`follow_up`], taken out again when the role refuses it for lack of room: a refused try leaves no run. With `wait` it is then
/// tried again until a member has room. A run given to an agent by name waits for (or refuses until) its login's refill or a
/// newer reading with room before starting a runner.
fn follow_up_when(
    front: &dyn Front,
    (home, rows): (&Home, &Runs),
    row: &Run,
    (text, wait, left_out): (&str, bool, Option<&[String]>),
) -> Result<super::run::Begun, Failed> {
    if row.role.is_none() {
        let (config, _) = check_follow_up(front, (home, rows), row, (text, left_out, true))?;
        if let Some(already) = &row.followed_by
            && let Some(prior) = rows.get(already).map_err(Failed::run)?
        {
            let now = rows.now().map_err(Failed::run)?;
            if prior.session_id.is_some() || !state::is_final(shown_of(home, &prior, now)) {
                return Err(ending(
                    runs::EXIT_USAGE,
                    format!(
                        "run {} is already followed up by run {already}: send to that one",
                        row.id
                    ),
                ));
            }
        }
        wait_for_named_login(front, (home, rows), &config, row, wait)?;
        return follow_up(front, (home, rows), row, (text, left_out, false));
    }
    let mut said = false;
    // A new list is checked, and warned of, once.
    let mut unchecked = true;
    loop {
        let check = core::mem::take(&mut unchecked);
        let begun = follow_up(front, (home, rows), row, (text, left_out, check))?;
        let refused = match &begun {
            super::run::Begun::Ended(new)
                if new.state == state::REJECTED
                    && matches!(
                        new.last_kind.as_deref(),
                        Some(runs::refusal::NO_ROOM | runs::refusal::USED_UP)
                    ) =>
            {
                new
            }
            _ => return Ok(begun),
        };
        rows.unfollow(&row.id, &refused.id).map_err(Failed::run)?;
        let dir = runs::run_dir(home.dir(), &refused.id);
        if let Err(error) = std::fs::remove_dir_all(&dir) {
            tracing::debug!("the refused run's folder stays: {error}");
        }
        let mut why = refused.why.clone().unwrap_or_default();
        if why.contains(crate::roles::LEFT_OUT_NOTE) {
            why.push_str(
                "; with --send, `--not none` asks every member again and `--not NAME` leaves out another",
            );
        }
        let login = row.login.as_deref().map_or_else(
            || "the run's login".to_owned(),
            |login| format!("login {}", runs::seats::shown_login(login)),
        );
        // The kind of the pick's refusal says whether usage is what keeps the members out.
        let used_up = refused.last_kind.as_deref() == Some(runs::refusal::USED_UP);
        if wait {
            if !said {
                said = true;
                front.say(&format!(
                    "waiting for room for a follow-up of run {}: {why}",
                    row.id
                ));
            }
            wait_step(None, || false);
            continue;
        }
        let (status, what) = if used_up {
            (runs::EXIT_USED_UP, "ran out of usage")
        } else {
            (runs::EXIT_NO_ROOM, "has no room")
        };
        return Err(ending(
            status,
            format!(
                "run {} was not followed up: {login} {what} and no other member can take it: {why}",
                row.id
            ),
        ));
    }
}

/// Checks everything that would refuse a follow-up whatever the room of its login or role: the session, the message, canoa.cfg,
/// `--not` and the depth in runs.
fn check_follow_up(
    front: &dyn Front,
    (_, rows): (&Home, &Runs),
    row: &Run,
    (text, given, check): (&str, Option<&[String]>, bool),
) -> Result<(crate::config::Config, u32), Failed> {
    if row.session_id.is_none() {
        return Err(ending(
            runs::EXIT_USAGE,
            format!(
                "run {} ended before its agent opened a session: there is nothing to follow up; start a new run",
                row.id
            ),
        ));
    }
    if text.trim().is_empty() {
        return Err(Failed::usage("the message is empty"));
    }
    // The follow-up is started under the canoa.cfg its run was, never under whatever this command was given.
    if let Some(gone) = row.config.as_deref().and_then(super::run::missing_config) {
        return Err(ending(
            runs::EXIT_USAGE,
            format!(
                "run {} was started with {}, which is gone: no follow-up was started",
                row.id,
                gone.display()
            ),
        ));
    }
    let config = super::run::config_of(row.config.as_deref(), front)?;
    if check && let Some(names) = given.filter(|names| !names.is_empty()) {
        if row.role.is_none() {
            return Err(Failed::usage(format!(
                "`not` leaves members of a role out: run {} was given to an agent",
                row.id
            )));
        }
        super::run::check_left_out(&config, row.role.as_deref(), names, front)?;
    }
    // As deep as the run it follows, or as this process's place in runs makes it, whichever is deeper.
    let depth = super::run::depth_here(rows)?.max(
        row.depth
            .and_then(|depth| u32::try_from(depth).ok())
            .unwrap_or(1),
    );
    super::run::within_depth(&config, row.role.as_deref(), depth, "this follow-up")?;
    Ok((config, depth))
}

/// Words to a run that ended or was lost: a follow-up, a new run that goes on with the session of the agent, in the same
/// context, on the same login while that has room, under the canoa.cfg the run was started with, through a runner of its own.
/// Its id is printed. A run is followed up once: of two sent at once, one starts and the other is told its id; one that ended
/// before its agent opened the session counts for nothing. It is as deep in runs as the run, or as this process's place makes
/// it, whichever is deeper, and `max_depth` refuses it as it refuses `run`.
fn follow_up(
    front: &dyn Front,
    (home, rows): (&Home, &Runs),
    row: &Run,
    (text, given, check): (&str, Option<&[String]>, bool),
) -> Result<super::run::Begun, Failed> {
    let (_, depth) = check_follow_up(front, (home, rows), row, (text, given, check))?;
    let id = runs::new_id();
    crate::control::owned_dir(&runs::run_dir(home.dir(), &id)).map_err(Failed::run)?;
    let follow_up = Run {
        id: id.clone(),
        context_id: row.context_id.clone(),
        role: row.role.clone(),
        // A role's run names the agent its member ran; the follow-up asks the role again, for that member alone.
        agent: row.agent.clone().filter(|_| row.role.is_none()),
        model: row.model.clone().filter(|_| row.role.is_none()),
        effort: row.effort.clone().filter(|_| row.role.is_none()),
        folder: row.folder.clone(),
        project: row.project.clone(),
        title: row.title.clone(),
        state: state::STARTING.to_owned(),
        created: runner::now_ms(),
        pid: Some(i64::from(std::process::id())),
        pid_started: runs::own_start(),
        follows: Some(row.id.clone()),
        depth: Some(i64::from(depth)),
        strategy: row.strategy.clone(),
        config: row.config.clone(),
        ..Run::default()
    };
    let gone = |row: &Run| runs::runner_gone(home.dir(), row);
    match rows
        .follow(&row.id, &follow_up, gone)
        .map_err(Failed::run)?
    {
        Ok(()) => {}
        Err(already) if already.is_empty() => {
            return Err(Failed::usage(format!("no run {}", row.id)));
        }
        Err(already) => {
            return Err(ending(
                runs::EXIT_USAGE,
                format!(
                    "run {} is already followed up by run {already}: send to that one",
                    row.id
                ),
            ));
        }
    }
    // What the run was told to leave out and where to write its reply hold for its follow-up too.
    let kept = task_of(row)
        .and_then(|task| task.metadata)
        .unwrap_or_default();
    let left_out: Vec<String> = given.map_or_else(
        || {
            kept.get(crate::delegate::run::LEFT_OUT)
                .and_then(|names| serde_json::from_value::<Vec<String>>(names.clone()).ok())
                .unwrap_or_default()
        },
        <[String]>::to_vec,
    );
    let out = kept
        .get(crate::delegate::run::OUT_FILE)
        .and_then(Value::as_str)
        .map(PathBuf::from);
    let ends_with = kept
        .get(crate::delegate::run::ENDS_WITH)
        .and_then(Value::as_str);
    super::run::begin(
        front,
        (home, rows),
        &follow_up,
        text,
        (
            follow_up.config.as_deref(),
            true,
            &left_out,
            out.as_deref(),
            ends_with,
        ),
    )
}

/// One line `watch` prints: an A2A event as A2A writes it, with every character a terminal acts on escaped.
fn event_line(event: &StreamResponse) -> Option<String> {
    serde_json::to_string(event)
        .ok()
        .map(|line| said::json_line(&line))
}

/// `canoa task watch ID...`: each run followed on a thread of its own, its lines printed here as they come.
fn watch(ids: &[String], front: &dyn Front) -> Result<(), Failed> {
    let home = home_of(front)?;
    let (lines, heard) = mpsc::channel::<Result<String, Failed>>();
    let mut failed = None;
    // Threads of their own, not scoped ones: a watch whose reader left ends at once, not at the next event of each run.
    for id in ids {
        let (dir, id, lines) = (home.dir().to_owned(), id.clone(), lines.clone());
        std::thread::Builder::new()
            .name("canoa-watch".to_owned())
            .spawn(move || {
                if let Err(failure) = watch_one(&Home::at(&dir), &id, &lines) {
                    let _ = lines.send(Err(failure));
                }
            })
            .map_err(Failed::run)?;
    }
    drop(lines);
    for line in heard {
        match line.and_then(|line| super::commands::printed(front, &line)) {
            Ok(true) => {}
            Ok(false) => break,
            Err(failure) => {
                failed.get_or_insert(failure);
            }
        }
    }
    failed.map_or(Ok(()), Err)
}

/// Waits, up to [`END_SEEN`], until run `id`'s row says it ended, so a command started after `watch` reads the run as it ended.
fn seen_ended(home: &Home, rows: &Runs, id: &str) {
    let until = std::time::Instant::now() + END_SEEN;
    while std::time::Instant::now() < until {
        let (Ok(Some(row)), Ok(now)) = (rows.get(id), rows.now()) else {
            return;
        };
        if state::is_final(shown_of(home, &row, now)) {
            return;
        }
        std::thread::sleep(POLL);
    }
}

/// Follows one run until its task ends: over its runner's pipe while it runs, else the task its row last saw.
fn watch_one(
    home: &Home,
    id: &str,
    lines: &mpsc::Sender<Result<String, Failed>>,
) -> Result<(), Failed> {
    follow(home, id, None, |seen| {
        let line = match seen {
            Seen::Event(event) => event_line(event),
            // A run that ended (or was lost) has no runner to ask: its row's task is all there is.
            Seen::Row(row, shown) if state::is_final(shown) => task_of(row)
                .map(StreamResponse::Task)
                .as_ref()
                .and_then(event_line),
            Seen::Row(..) => None,
        };
        if let Some(line) = line {
            let _ = lines.send(Ok(line));
        }
        true
    })
}

/// What [`follow`] hands on of a run.
pub(super) enum Seen<'a> {
    /// An A2A event of its task, from its runner.
    Event(&'a StreamResponse),
    /// Its row, read before its runner is followed and whenever it cannot be, with the state a reader shows.
    Row(&'a Run, &'a str),
}

/// Follows run `id` of `home` until its task ends, `stop` turns true or `seen` answers false: over its runner's pipe while it runs
/// (each A2A event of its task), else its row, read again every [`POLL`] until it ends, so a runner that was killed is seen once
/// its row reads `lost`.
pub(super) fn follow(
    home: &Home,
    id: &str,
    stop: Option<&AtomicBool>,
    mut seen: impl FnMut(Seen<'_>) -> bool,
) -> Result<(), Failed> {
    let stopped = || stop.is_some_and(|stop| stop.load(Ordering::SeqCst));
    let rows = runs_of(home)?;
    loop {
        if stopped() {
            return Ok(());
        }
        let row = rows
            .get(id)
            .map_err(Failed::run)?
            .ok_or_else(|| Failed::usage(format!("no run {id}")))?;
        let now = rows.now().map_err(Failed::run)?;
        let shown = shown_of(home, &row, now).to_owned();
        if !seen(Seen::Row(&row, &shown)) || state::is_final(&shown) {
            return Ok(());
        }
        let Some(task) = task_of(&row) else {
            std::thread::sleep(POLL);
            continue;
        };
        let reach = reach_of(home, &row)?;
        let followed = link::dial(&reach.name, (reach.identity, reach.runner), |client| {
            let events = client.subscribe_to_task(&SubscribeToTaskRequest {
                id: task.id.clone(),
                ..SubscribeToTaskRequest::default()
            })?;
            for event in events {
                let event = event?;
                if !seen(Seen::Event(&event)) || stopped() || event.ends_task() {
                    return Ok(true);
                }
            }
            Ok::<bool, coqui_a2a::ClientError>(false)
        });
        match followed {
            Ok(Ok(true)) => {
                if !stopped() {
                    seen_ended(home, &rows, id);
                }
                return Ok(());
            }
            // The runner went, or the link broke: the row says what became of the run.
            Ok(Ok(false) | Err(_)) | Err(link::DialError::NotListening) => {
                std::thread::sleep(POLL);
            }
            Err(link::DialError::Failed(why)) => return Err(Failed::run(why)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asks(kind: &str, options: &[&str]) -> Question {
        Question {
            kind: kind.to_owned(),
            options: options
                .iter()
                .enumerate()
                .map(|(at, name)| Choice {
                    key: at + 1,
                    id: (*name).to_owned(),
                    name: (*name).to_owned(),
                })
                .collect(),
            ..Question::default()
        }
    }

    #[test]
    fn options_that_are_numbers_are_answered_by_name_and_a_number_that_names_none_is_refused() {
        let named = |question: &Question, said: &str| {
            option_named(question, said).map(|option| option.name.clone())
        };
        let how_many = asks("ask", &["1", "5", "10"]);
        assert_eq!(named(&how_many, "5").as_deref(), Some("5"));
        for number in ["2", "3", "4"] {
            assert_eq!(named(&how_many, number), None, "{number}");
            assert!(refuses(&how_many, number), "{number}");
        }
        assert!(not_an_option(&how_many, "3").contains("the whole name of one (1, 5, 10)"));
        assert_eq!(question_lines(&how_many), "asks: \n  1\n  5\n  10");

        let when = asks("ask", &["Now", "Later", "Never"]);
        assert_eq!(named(&when, "3").as_deref(), Some("Never"));
        for number in ["0", "4", "-1", "2.5"] {
            assert_eq!(named(&when, number), None, "{number}");
            assert!(refuses(&when, number), "{number}");
        }
        assert!(not_an_option(&when, "4").contains("(1 Now, 2 Later, 3 Never)"));
        // Words answer an `ask`, a number too where no options are offered, and never a permission.
        assert!(!refuses(&when, "in 4 days") && !refuses(&asks("ask", &[]), "4"));
        assert!(refuses(&asks("permission", &["Allow"]), "in 4 days"));
    }

    #[test]
    fn a_read_after_a_wait_that_fails_for_a_moment_is_made_again() {
        let mut reads = 0;
        let read = read_again(|| {
            reads += 1;
            if reads < 3 {
                Err("the database is locked")
            } else {
                Ok(reads)
            }
        });
        assert_eq!(read.map_err(|failed| failed.why), Ok(3));
    }

    #[test]
    fn the_wait_for_the_row_of_a_run_that_ended_outlasts_its_quiet_time_and_says_so() {
        let dir = crate::test_isolation::temp_dir().join(format!("canoa-wait-{}", runs::new_id()));
        let home = Home::at(&dir);
        let rows = Runs::open(&runs::dir(&dir)).expect("opens");
        // This process stands for a runner that is still there.
        let row = Run {
            id: "a".to_owned(),
            folder: ".".to_owned(),
            state: state::WORKING.to_owned(),
            pid: Some(i64::from(std::process::id())),
            pid_started: runs::own_start(),
            ..Run::default()
        };
        rows.put_new(&row).expect("written");
        let other = Runs::open(&runs::dir(&dir)).expect("opens");
        let said = std::sync::Mutex::new(Vec::new());
        let ended = std::thread::scope(|scope| {
            scope.spawn(|| {
                std::thread::sleep(Duration::from_millis(700));
                let text = format!("UPDATE runs SET state = '{}'", state::COMPLETED);
                other
                    .store()
                    .write(|tx| tx.sql(|tx| tx.batch(&text)))
                    .expect("written");
            });
            ended_row(
                &home,
                &rows,
                "a",
                Duration::from_millis(100),
                &|line| {
                    said.lock().expect("not poisoned").push(line.to_owned());
                },
                &mut || Ok(false),
            )
        });
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(
            ended.ok().flatten().map(|row| row.state).as_deref(),
            Some(state::COMPLETED)
        );
        let said = said.into_inner().expect("not poisoned");
        assert!(
            matches!(said.as_slice(), [line] if line.contains("waiting for its row")),
            "{said:?}"
        );
    }

    #[test]
    fn a_run_that_takes_the_words_after_all_is_not_waited_for() {
        let dir = crate::test_isolation::temp_dir().join(format!("canoa-wait-{}", runs::new_id()));
        let home = Home::at(&dir);
        let rows = Runs::open(&runs::dir(&dir)).expect("opens");
        let row = Run {
            id: "a".to_owned(),
            folder: ".".to_owned(),
            state: state::WORKING.to_owned(),
            pid: Some(i64::from(std::process::id())),
            pid_started: runs::own_start(),
            ..Run::default()
        };
        rows.put_new(&row).expect("written");
        let mut asked = 0;
        let ended = ended_row(
            &home,
            &rows,
            "a",
            Duration::from_millis(100),
            &|_| {},
            &mut || {
                asked += 1;
                Ok(asked == 3)
            },
        );
        let _ = std::fs::remove_dir_all(&dir);
        assert!(matches!(ended, Ok(None)));
        assert_eq!(asked, 3);
    }

    #[test]
    fn a_wait_whose_runs_stay_unreadable_ends_with_a_status_of_its_own() {
        let dir = crate::test_isolation::temp_dir().join(format!("canoa-wait-{}", runs::new_id()));
        let home = Home::at(&dir);
        let rows = Runs::open(&runs::dir(&dir)).expect("opens");
        rows.store()
            .write(|tx| tx.sql(|tx| tx.batch("ALTER TABLE runs RENAME TO runs_away")))
            .expect("renamed");
        let ids = ["a".to_owned()];
        let waited = wait_for(&home, &rows, &ids, Limits::default(), Until::End);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(
            waited.err().map(|failed| failed.status),
            u8::try_from(runs::EXIT_UNREADABLE).ok()
        );
    }

    #[test]
    fn a_wait_whose_runs_cannot_be_read_for_a_moment_goes_on() {
        let dir = crate::test_isolation::temp_dir().join(format!("canoa-wait-{}", runs::new_id()));
        let home = Home::at(&dir);
        let rows = Runs::open(&runs::dir(&dir)).expect("opens");
        let row = Run {
            id: "a".to_owned(),
            folder: ".".to_owned(),
            state: state::COMPLETED.to_owned(),
            ..Run::default()
        };
        rows.put_new(&row).expect("written");
        let other = Runs::open(&runs::dir(&dir)).expect("opens");
        let rename = |from: &str, to: &str| {
            let text = format!("ALTER TABLE {from} RENAME TO {to}");
            other
                .store()
                .write(|tx| tx.sql(|tx| tx.batch(&text)))
                .expect("renamed");
        };
        // The table is away for a moment, so every read in it fails.
        rename("runs", "runs_away");
        assert!(rows.get("a").is_err());
        let waited = std::thread::scope(|scope| {
            scope.spawn(|| {
                std::thread::sleep(Duration::from_millis(700));
                rename("runs_away", "runs");
            });
            wait_for(
                &home,
                &rows,
                &["a".to_owned()],
                Limits::default(),
                Until::End,
            )
        });
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(waited.map(|row| row.id).ok().as_deref(), Some("a"));
    }

    #[test]
    fn a_follow_up_looks_at_every_account_of_a_pool_and_else_at_the_login_it_ran_on() {
        let dir = crate::test_isolation::temp_dir()
            .join(format!("canoa-follow-logins-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("made");
        let text = "[host.accounts.ana]\nkind = \"claude-login\"\nid = \"id-ana\"\n\
             [host.accounts.bo]\nkind = \"claude-login\"\nid = \"id-bo\"\n\
             [host.pools.both]\nstandard = \"anthropic-api\"\naccounts = [\"ana\", \"bo\"]\n\
             [host.agents.pooled]\nharness = \"claude\"\naccounts = [\"both\"]\n\
             [host.agents.listed]\nharness = \"claude\"\naccounts = [\"ana\", \"bo\"]\n\
             [host.agents.plain]\nprogram = \"agent\"\n";
        let config = crate::config::Config::from_str_in(text, &dir);
        let _ = std::fs::remove_dir_all(&dir);
        let config = config.expect("parses");
        let logins = |agent: &str, login: &str| {
            super::follow_up_logins(&config, agent, login)
                .into_iter()
                .map(|(login, account)| (login, account.map(|(name, _)| name)))
                .collect::<Vec<_>>()
        };
        let named = |name: &str| (name.to_owned(), Some(name.to_owned()));
        assert_eq!(logins("pooled", "bo"), [named("ana"), named("bo")]);
        // Accounts an entry only lists are a client's choice, not a pool: the run's own alone.
        assert_eq!(logins("listed", "bo"), [named("bo")]);
        assert_eq!(
            logins("listed", "local:claude"),
            [("local:claude".to_owned(), Some("local".to_owned()))]
        );
        assert_eq!(logins("listed", "gone"), [("gone".to_owned(), None)]);
        assert_eq!(
            logins("plain", "agent:plain"),
            [("agent:plain".to_owned(), None)]
        );
    }

    #[test]
    fn named_login_refill_honors_row_reading_and_passed_or_unknown_times() {
        use crate::delegate::run::RanOut;
        use crate::run::readings::Last;
        use coqui_acp_api::guatiao::Timestamp;
        use coqui_acp_api::{Bucket, Refill, UsageReport};

        let now = 1_800_000_000_i64;
        let ended_ms = (now - 10) * 1000;
        let ran_out = |refills_at: Option<i64>| RanOut {
            what: "its five_hour allowance".to_owned(),
            refills_at,
            no_other: None,
            said: None,
            report: None,
        };
        let at = |seconds| Timestamp::from_unix(seconds, 0).expect("a time");
        let reading = |read_at_secs: i64, used: u64, resets_at: Option<i64>| {
            let mut bucket = Bucket::new("five_hour");
            bucket.limit = Some(100);
            bucket.used = Some(used);
            bucket.refill = Refill::FixedWindow {
                length: None,
                resets_at,
            };
            let mut report = UsageReport::new();
            report.buckets = vec![bucket];
            Last {
                report: Some(report),
                read_at: at(read_at_secs),
                now: at(now),
                why: None,
                retry_at: None,
                limited_at: None,
            }
        };

        // Row names a future refill and no reading is present: blocked until that time.
        let out = ran_out(Some(now + 1800));
        assert_eq!(
            login_used_up(Some(&out), ended_ms, None, &[], None, now),
            Some(LoginUsedUp {
                what: "its five_hour allowance".to_owned(),
                until: now + 1800,
            })
        );
        // Passed refill time or none known: starts.
        assert_eq!(
            login_used_up(Some(&ran_out(Some(now))), ended_ms, None, &[], None, now),
            None
        );
        assert_eq!(
            login_used_up(Some(&ran_out(None)), ended_ms, None, &[], None, now),
            None
        );
        // A limit that said no time is kept for the roles, and holds no message to the task that ran into it.
        let guessed = [crate::run::readings::Limit {
            login: "login".to_owned(),
            model: String::new(),
            until: now + 900,
            noted_at: at(now - 10),
            kind: None,
            said: None,
        }];
        assert_eq!(
            login_used_up(Some(&ran_out(None)), ended_ms, None, &guessed, None, now),
            None
        );
        assert_eq!(
            login_used_up(None, ended_ms, None, &guessed, None, now).map(|blocked| blocked.until),
            Some(now + 900)
        );
        // Reading older than when the run ended does not override the row's refill.
        let older_room = reading(now - 60, 20, Some(now + 1800));
        assert_eq!(
            login_used_up(Some(&out), ended_ms, Some(&older_room), &[], None, now)
                .map(|blocked| blocked.until),
            Some(now + 1800)
        );
        // Reading newer than when the run ended that shows room lifts it.
        let newer_room = reading(now - 2, 20, Some(now + 1800));
        assert_eq!(
            login_used_up(Some(&out), ended_ms, Some(&newer_room), &[], None, now),
            None
        );
        // Completed run (no row ran_out), reading says 0 left with a future reset: blocked until reset.
        let full_future = reading(now - 5, 100, Some(now + 900));
        assert_eq!(
            login_used_up(None, ended_ms, Some(&full_future), &[], None, now)
                .map(|blocked| blocked.until),
            Some(now + 900)
        );
        // Same reading once reset has passed, or with no reset known: starts.
        assert_eq!(
            login_used_up(None, ended_ms, Some(&full_future), &[], None, now + 900),
            None
        );
        let full_unknown = reading(now - 5, 100, None);
        assert_eq!(
            login_used_up(None, ended_ms, Some(&full_unknown), &[], None, now),
            None
        );
    }
}
