//! The runner: the process that holds one run. It binds a serving of canoa.cfg with no state folder and every entry served only
//! inside this process (no listener, no control channel, no lock of the home), opens one session of the person's own in its
//! delegation, hands the brief to it as one task, and keeps the run's row as the task goes, until the task ends.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "paths, threads and the clock are std's"
)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use cabuya::auth::Identity;
use coqui_a2a::error::{A2aError, ErrorKind};
use coqui_a2a::model::{
    Artifact, CancelTaskRequest, Message, Role, SendMessageConfiguration, SendMessageRequest,
    SendMessageResponse, Task, TaskState,
};
use coqui_a2a::{Agent as _, Caller, Watch};
use coqui_acp_api::{FailureKind, TurnFailure};
use coqui_peer::storage::Folder;
use coqui_peer_webcrypto::TrustStore;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::records::{self, Run, Runs, state};
use crate::config::{Config, EntryKind, RoleConfig, RoleMember};
use crate::delegate::run::{FAILURE, RAN_OUT, RanOut, RunRule, RunSeat, UNANSWERED, Unanswered};
use crate::serve::{ServeOptions, Serving, Stopper};

/// How often the runner looks at its task.
const LOOK: Duration = Duration::from_millis(200);
/// The role a run with neither a role nor an agent goes to.
pub(crate) const DEFAULT_ROLE: &str = "default";

/// What a run asks for, as the caller wrote it in the run's row.
#[derive(Clone, Debug, Default)]
pub(crate) struct Ask {
    pub(crate) role: Option<String>,
    pub(crate) agent: Option<String>,
    pub(crate) model: Option<String>,
    pub(crate) effort: Option<String>,
    /// How the role's members are ordered, in place of the role's own `strategy`.
    pub(crate) strategies: Option<coqui_acp_pool::Strategies>,
    /// The names whose members the run leaves out of its role.
    pub(crate) left_out: Vec<String>,
    /// The word the run's last message ends with, in place of the role's `ends_with`.
    pub(crate) ends_with: Option<String>,
}

/// canoa.cfg as a runner serves it: every entry inside this process only, no control channel and no web app, the delegation on
/// with every source and role the session may use, and, for a run that names neither a role nor an agent and a file with no
/// `default` role, a `default` role of every agent entry and each account it offers, most left first.
pub(crate) fn runner_config(config: &Config, ask: &Ask) -> Config {
    let mut served = config.clone();
    for entry in &mut served.entries {
        entry.local = true;
        // The login is the one canoa.cfg names, never whichever the command that started the run had in its environment.
        if let EntryKind::Harness { options, .. } = &mut entry.kind {
            options.usual_login = true;
        }
    }
    if let Some(control) = &mut served.control {
        control.listen = None;
    }
    served.web = None;
    served.delegate.enabled = true;
    served.delegate.sources = None;
    served.delegate.roles = None;
    // The caller records the role `default` for a run that named none, and refuses a `--role default` canoa.cfg lacks.
    let to_default = ask.role.as_deref().is_none_or(|role| role == DEFAULT_ROLE);
    if to_default && ask.agent.is_none() && !served.roles.contains_key(DEFAULT_ROLE) {
        served
            .roles
            .insert(DEFAULT_ROLE.to_owned(), every_account(&served));
    }
    if let Some(strategies) = &ask.strategies {
        let role = ask.role.as_deref().unwrap_or(DEFAULT_ROLE);
        if ask.agent.is_none()
            && let Some(config) = served.roles.get_mut(role)
        {
            config.strategies = strategies.clone();
        }
    }
    served
}

/// What the run `ask` names may do through its task tools, and how deep runs go: its role's settings, or the defaults for a run
/// that names an agent.
pub(crate) fn limits_of(served: &Config, ask: &Ask) -> crate::config::RunLimits {
    role_of(served, ask)
        .map(|role| role.run)
        .unwrap_or_default()
}

/// The word the last message of the run `ask` names ends with: its own, else its role's.
pub(crate) fn ends_with_of(served: &Config, ask: &Ask) -> Option<String> {
    ask.ends_with
        .clone()
        .or_else(|| role_of(served, ask)?.ends_with.clone())
}

/// The role of the run `ask` names; none for a run that names an agent.
fn role_of<'a>(served: &'a Config, ask: &Ask) -> Option<&'a RoleConfig> {
    let role = match (&ask.role, &ask.agent) {
        (Some(role), _) => Some(role.as_str()),
        (None, None) => Some(DEFAULT_ROLE),
        (None, Some(_)) => None,
    };
    role.and_then(|role| served.roles.get(role))
}

/// A role of every agent entry that can run a session, each account a harness entry offers a member of its own (the login the
/// program has where it runs when it offers none), taken by headroom: the one with the most left first.
fn every_account(config: &Config) -> RoleConfig {
    let mut members = Vec::new();
    for entry in &config.entries {
        match &entry.kind {
            EntryKind::Harness { accounts, .. } if !accounts.is_empty() => {
                for account in accounts {
                    members.push(RoleMember {
                        agent: entry.name.clone(),
                        account: Some(account.clone()),
                        ..RoleMember::default()
                    });
                }
            }
            EntryKind::Harness { .. } | EntryKind::Agent { .. } | EntryKind::Provider { .. } => {
                members.push(RoleMember {
                    agent: entry.name.clone(),
                    ..RoleMember::default()
                });
            }
            _ => {}
        }
    }
    RoleConfig {
        title: Some("Every account".to_owned()),
        strategies: coqui_acp_pool::Strategy::Headroom.into(),
        needs: Vec::new(),
        stick: false,
        handover: crate::config::Handover::default(),
        resume_prompt: None,
        retry_task: true,
        ends_with: None,
        run: crate::config::RunLimits::default(),
        members,
    }
}

/// What each `[host.profiles]` profile asks before acting, for the run's rule.
fn approvals(config: &Config) -> BTreeMap<String, coqui_acp_harness::Approvals> {
    config
        .profiles
        .iter()
        .filter_map(|(name, profile)| {
            profile
                .profile
                .access
                .approvals
                .map(|approvals| (name.clone(), approvals))
        })
        .collect()
}

/// A runner's serving and its seat.
pub(crate) struct Bound {
    pub(crate) seat: Arc<RunSeat>,
    stopper: Stopper,
    running: Option<thread::JoinHandle<()>>,
}

impl Bound {
    /// Ends the serving and every agent it runs, and waits for it.
    pub(crate) fn stop(self) {
        drop(self);
    }
}

impl Drop for Bound {
    /// Also as a runner panics: only the host's stop ends its agents and the programs its routes started.
    fn drop(&mut self) {
        self.seat.stop_now();
        self.stopper.stop();
        if let Some(running) = self.running.take() {
            let _ = running.join();
        }
    }
}

/// What a run is held to: its role's limits, how deep it is, the members it leaves out and the word it ends with.
pub(crate) type Terms = (crate::config::RunLimits, u32, Vec<String>, Option<String>);

/// Binds `config` as a runner serves it, for the run `id` working in `folder`. `home` is where `[accounts]` are read from and
/// nothing else; `runs` is the folder the host's bundled script files are kept in. `program` and `args` are this program, which
/// a provider, a tool and the delegation's bridge are started as.
///
/// # Errors
///
/// Why the serving could not be bound, in words.
pub(crate) fn bind(
    (home, runs): (&Path, &Path),
    config: &Config,
    identity: Identity,
    (program, args): (PathBuf, Vec<std::ffi::OsString>),
    (id, folder, (limits, depth, left_out, ends_with)): (&str, PathBuf, Terms),
    seats: Option<Arc<super::seats::SeatBook>>,
) -> Result<Bound, String> {
    crate::scripts::use_home(runs);
    let trust = TrustStore::open(Folder::at(runs.join(id).join("peers").join("peers")));
    let options = ServeOptions::new(program)
        .with_program_args(args)
        .with_nothing_to_serve(true)
        .with_accounts_home(home)
        .with_seats(seats)
        .without_daemons();
    let rule = RunRule::new(approvals(config))
        .with_limits(limits)
        .with_depth(depth)
        .with_left_out(left_out)
        .with_ends_with(ends_with);
    // A run opens one session: a process kept ahead for the next would be started for nothing.
    let mut config = config.clone();
    config.warm.ahead = 0;
    let serving =
        Serving::bind(&config, identity, trust, &options).map_err(|error| error.to_string())?;
    let seat = serving
        .run_seat(id, folder, 0, rule)
        .ok_or("the delegation is off")?;
    let stopper = serving.stopper();
    let running = thread::Builder::new()
        .name("canoa-run-serving".to_owned())
        .spawn(move || serving.run())
        .map_err(|error| error.to_string())?;
    Ok(Bound {
        seat,
        stopper,
        running: Some(running),
    })
}

/// The task a run's brief starts: `brief`, shown by the run's `title`, for the agent or role `ask` names, the agent's choices in
/// A2A's metadata.
pub(crate) fn request(
    (id, title): (&str, Option<&str>),
    ask: &Ask,
    brief: &str,
    profile: Option<&str>,
) -> SendMessageRequest {
    let mut metadata = Map::new();
    let mut set = |key: &str, value: Option<&str>| {
        if let Some(value) = value {
            metadata.insert(key.to_owned(), Value::String(value.to_owned()));
        }
    };
    set("title", title);
    let role = match (&ask.role, &ask.agent) {
        (Some(role), _) => Some(role.as_str()),
        (None, None) => Some(DEFAULT_ROLE),
        (None, Some(_)) => None,
    };
    set("role", role);
    if role.is_none() {
        set("model", ask.model.as_deref());
        set("effort", ask.effort.as_deref());
        set("profile", profile);
    }
    let configuration = SendMessageConfiguration {
        return_immediately: Some(true),
        ..SendMessageConfiguration::default()
    };
    SendMessageRequest {
        tenant: ask.agent.clone().filter(|_| role.is_none()),
        configuration: Some(configuration),
        metadata: (!metadata.is_empty()).then_some(metadata),
        ..SendMessageRequest::new(Message::text(Role::User, format!("run-{id}"), brief))
    }
}

/// A run's state as the row names it, from A2A's.
pub(crate) fn state_of(task: &TaskState) -> &'static str {
    match task {
        TaskState::Submitted => state::SUBMITTED,
        TaskState::Working => state::WORKING,
        TaskState::Completed => state::COMPLETED,
        TaskState::Failed => state::FAILED,
        TaskState::Canceled => state::CANCELED,
        TaskState::Rejected => state::REJECTED,
        TaskState::InputRequired | TaskState::AuthRequired => state::INPUT_REQUIRED,
        _ => state::WORKING,
    }
}

/// The `result` artifact of a task.
fn result_artifact(task: &Task) -> Option<&Artifact> {
    task.artifacts
        .iter()
        .flatten()
        .find(|artifact| artifact.name.as_deref() == Some("result"))
}

/// The reply of the last turn that gave one, with no heading.
pub(crate) fn last_reply(task: &Task) -> Option<String> {
    result_artifact(task)
        .and_then(|artifact| replies_of(artifact).pop())
        .map(|reply| reply.reply)
}

/// What a reply after the first answers, as the metadata of its part of the `result` artifact says. A first reply has none.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Heading {
    /// The words the turn was given, on one line and cut short.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) answers: Option<String>,
    /// The question those words answered once the agent had gone on without them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) question: Option<String>,
    /// The task had started again on another member, after the replies before this one.
    #[serde(default, skip_serializing_if = "core::ops::Not::not")]
    pub(crate) again: bool,
    /// The turn is one the agent's program began by itself once background work ended: that work's names, when it gave any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) after: Option<String>,
    /// The turn answered the host's question of whether the agent still waits for its background work.
    #[serde(default, skip_serializing_if = "core::ops::Not::not")]
    pub(crate) asked: bool,
    /// The turn answered the host's asking a run to go on, its reply not ending with the run's word.
    #[serde(default, skip_serializing_if = "core::ops::Not::not")]
    pub(crate) gone_on: bool,
}

impl Heading {
    /// The line above the reply where all of them are shown together.
    fn line(&self) -> Option<String> {
        match (&self.answers, &self.question) {
            (Some(words), Some(id)) => Some(format!("--- reply to your answer to {id}: {words}")),
            (Some(words), None) => Some(format!("--- reply to: {words}")),
            (None, _) if self.asked => {
                Some("--- reply to the host asking about its background work".to_owned())
            }
            (None, _) if self.gone_on => {
                Some("--- reply to the host asking it to finish".to_owned())
            }
            (None, _) if self.after.is_some() => Some(match self.after.as_deref() {
                Some("") | None => "--- reply of a turn the agent began by itself".to_owned(),
                Some(work) => format!("--- reply after background work ended: {work}"),
            }),
            (None, _) => self
                .again
                .then(|| "--- reply of the task started again on another member".to_owned()),
        }
    }
}

/// One turn's reply, as `--json` lists them when there are several.
#[derive(Debug, Serialize)]
pub(crate) struct Reply {
    pub(crate) reply: String,
    #[serde(flatten)]
    pub(crate) heading: Heading,
    /// Set on the final reply of a task that has ended.
    pub(crate) last: bool,
}

/// The replies the parts of an artifact hold, in order: a part that says what it answers begins one, and any other goes on with
/// the one before it, as the chunks of a streamed artifact do.
pub(crate) fn replies_of(artifact: &Artifact) -> Vec<Reply> {
    let mut replies: Vec<Reply> = Vec::new();
    for part in &artifact.parts {
        let Some(text) = part.text.as_deref() else {
            continue;
        };
        let heading = part
            .metadata
            .clone()
            .and_then(|metadata| Heading::deserialize(Value::Object(metadata)).ok())
            .unwrap_or_default();
        match replies.last_mut() {
            Some(reply) if heading == Heading::default() => reply.reply.push_str(text),
            _ => replies.push(Reply {
                reply: text.to_owned(),
                heading,
                last: false,
            }),
        }
    }
    replies
}

/// All the text of an artifact: one reply as it is, and several in order, each after the first under what it answers.
pub(crate) fn joined(artifact: &Artifact) -> String {
    let replies = replies_of(artifact);
    if let [only] = replies.as_slice()
        && only.heading.line().is_none()
    {
        return only.reply.clone();
    }
    let each: Vec<String> = replies
        .iter()
        .map(|reply| match reply.heading.line() {
            Some(line) => format!("{line}\n{}", reply.reply.trim_end()),
            None => reply.reply.trim_end().to_owned(),
        })
        .collect();
    each.join("\n\n")
}

/// The reply of a task: the text of its `result` artifact, every turn's in order.
pub(crate) fn result_text(task: &Task) -> Option<String> {
    result_artifact(task).map(joined)
}

/// The replies of a task one by one, when it has more than a single first one.
pub(crate) fn replies(task: &Task) -> Vec<Reply> {
    let mut replies = result_artifact(task).map(replies_of).unwrap_or_default();
    if matches!(replies.as_slice(), [only] if only.heading == Heading::default()) {
        return Vec::new();
    }
    if task.status.state.is_terminal()
        && let Some(last) = replies.last_mut()
    {
        last.last = true;
    }
    replies
}

/// The metadata key of a `result` artifact holding all the agent said in its turn, a blank line at each tool call, when that
/// is more than the reply.
pub(crate) const SAID: &str = "said";

/// All the task's agent said in the turns that replied, when that is more than [`result_text`].
pub(crate) fn said_text(task: &Task) -> Option<String> {
    result_artifact(task)?
        .metadata
        .as_ref()?
        .get(SAID)?
        .as_str()
        .map(str::to_owned)
}

/// What the task's status message says, when it says something.
pub(crate) fn status_text(task: &Task) -> Option<String> {
    task.status
        .message
        .as_ref()
        .map(Message::joined_text)
        .filter(|text| !text.is_empty())
}

/// The key of a task's metadata that lists the overlays its session started without.
const LEFT_OUT: &str = "left_out";
/// The key of a task's metadata that lists the background work it waits for.
const WAITS_ON: &str = "waits_on";
/// The key of a task's metadata that lists what was still running when its agent was left.
const LEFT_RUNNING: &str = "left_running";
/// The key of a task's metadata that lists what still ran for a member it moved on from.
const STOPPED_ON_MOVE: &str = "stopped_on_move";

/// The key of a task's metadata that lists the tool calls refused with nobody asked.
const REFUSED_UNASKED: &str = "refused_unasked";

/// The questions the task lists as ones its agent went on without an answer to, whatever its state.
pub(crate) fn listed_unanswered(task: &Task) -> Vec<Unanswered> {
    task.metadata
        .as_ref()
        .and_then(|metadata| metadata.get(UNANSWERED))
        .and_then(|listed| Vec::<Unanswered>::deserialize(listed).ok())
        .unwrap_or_default()
}

/// The overlays the task's session started without, each with why.
pub(crate) fn left_out(task: &Task) -> Vec<String> {
    listed(task, LEFT_OUT)
}

/// The background work the task waits for, while it does.
pub(crate) fn waits_on(task: &Task) -> Vec<String> {
    listed(task, WAITS_ON)
}

/// What was still running when the task's agent was left.
pub(crate) fn left_running(task: &Task) -> Vec<String> {
    listed(task, LEFT_RUNNING)
}

/// The tool calls refused with nobody asked.
pub(crate) fn refused_unasked(task: &Task) -> Vec<String> {
    listed(task, REFUSED_UNASKED)
}

/// What still ran for a member the task moved on from, each under that member's id.
pub(crate) fn stopped_on_move(task: &Task) -> Vec<String> {
    listed(task, STOPPED_ON_MOVE)
}

/// The lines of the list under `key` in the task's metadata.
fn listed(task: &Task, key: &str) -> Vec<String> {
    task.metadata
        .as_ref()
        .and_then(|metadata| metadata.get(key))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|line| line.as_str().map(str::to_owned))
        .collect()
}

/// Whether no agent was ever sent the task.
fn not_started(task: &Task) -> bool {
    task.metadata
        .as_ref()
        .is_some_and(|metadata| metadata.contains_key(crate::delegate::run::NOT_STARTED))
}

/// Whether the agent's last turn gave no reply after its last tool call.
fn stopped_short(task: &Task) -> bool {
    task.metadata
        .as_ref()
        .is_some_and(|metadata| metadata.contains_key(crate::delegate::run::STOPPED_SHORT))
}

/// Why the agent said the task's turn failed, from its metadata.
pub(crate) fn failure(task: &Task) -> Option<TurnFailure> {
    TurnFailure::deserialize(task.metadata.as_ref()?.get(FAILURE)?).ok()
}

/// Why a task failed for lack of usage, from its metadata.
fn ran_out(task: &Task) -> Option<RanOut> {
    let kept = task.metadata.as_ref()?.get(RAN_OUT)?;
    serde_json::from_value::<RanOut>(kept.clone()).ok()
}

/// The line that says a run ran out of usage: the login, what ran out, when it refills, and what the service said.
fn used_up_line(login: Option<&str>, ran_out: &RanOut) -> String {
    let login = login.map_or_else(
        || "the run's login".to_owned(),
        |login| format!("login {}", super::seats::shown_login(login)),
    );
    let said = ran_out
        .said
        .as_deref()
        .map_or_else(String::new, |said| format!(" (it said: {said})"));
    format!("{login} ran out of usage: {}{said}", ran_out.words())
}

/// Who a role task was given to, from the task's `served` metadata.
struct Served {
    agent: Option<String>,
    account: Option<String>,
    model: Option<String>,
    member: String,
}

/// The member a role task was given to, from the task's `served` metadata: its agent, account, model and id.
fn served(task: &Task) -> Option<Served> {
    let served = task.metadata.as_ref()?.get("served")?;
    let text = |key: &str| served.get(key).and_then(Value::as_str).map(str::to_owned);
    let member = [
        text("agent"),
        text("account"),
        text("model"),
        text("effort"),
        text("profile"),
    ]
    .iter()
    .map(|part| part.clone().unwrap_or_default())
    .collect::<Vec<_>>()
    .join("/");
    Some(Served {
        agent: text("agent"),
        account: text("account"),
        model: text("model"),
        member,
    })
}

/// Unix milliseconds now, by the run's clock.
pub(crate) fn now_ms() -> i64 {
    super::clock::now_ms()
}

/// How long the runner keeps trying to write its run's last row before it ends without it.
const LAST_WRITE: Duration = Duration::from_secs(60);
/// How long the runner waits between two tries of a write that failed.
const RETRY: Duration = Duration::from_secs(1);

/// The runner's hold on its run's row: the claim it took, renewed from a thread of its own every [`records::RENEW`] until the
/// runner ends, whatever the runner is doing meanwhile (choosing a member, starting the agent); and the row's writes, each of
/// which renews the claim too. A write or a renewal that fails is logged and tried again: a record that cannot be written never
/// stops the agent. Only another holder having the row ends the hold ([`Keeper::lost`]).
pub(crate) struct Keeper {
    runs: Runs,
    id: String,
    holder: String,
    /// The run's folder, `HOME/runs/ID`, where words sent while it works wait.
    folder: PathBuf,
    lost: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    renewing: Option<thread::JoinHandle<()>>,
}

impl Keeper {
    /// Keeps the run `id`, which `holder` claimed in `runs` (the rows under `dir`), renewing from now on, and the seats this process
    /// holds in `seats` with it.
    pub(crate) fn start(
        runs: Runs,
        dir: &Path,
        (id, holder): (&str, &str),
        seats: Option<Arc<super::seats::SeatBook>>,
    ) -> Self {
        let lost = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let renewing = {
            let (dir, id, holder) = (dir.to_owned(), id.to_owned(), holder.to_owned());
            let (lost, stop) = (Arc::clone(&lost), Arc::clone(&stop));
            thread::Builder::new()
                .name("canoa-run-claim".to_owned())
                .spawn(move || renew(&dir, (&id, &holder), seats.as_deref(), (&lost, &stop)))
                .map_err(|error| {
                    tracing::warn!("the run's claim is renewed with each write only: {error}")
                })
                .ok()
        };
        Self {
            runs,
            id: id.to_owned(),
            holder: holder.to_owned(),
            folder: dir.join(id),
            lost,
            stop,
            renewing,
        }
    }

    /// Whether another holder has the row: the runner stops.
    pub(crate) fn lost(&self) -> bool {
        self.lost.load(Ordering::SeqCst)
    }

    /// Writes `row`; false when it was not written (logged), or the row is another's.
    pub(crate) fn write(&self, row: &Run) -> bool {
        match self.runs.update(row, &self.holder) {
            Ok(true) => true,
            Ok(false) => {
                tracing::warn!(
                    run = self.id,
                    "another runner holds the run: this one stops"
                );
                self.lost.store(true, Ordering::SeqCst);
                false
            }
            Err(error) => {
                tracing::warn!(
                    run = self.id,
                    "the run's row was not written, and is tried again: {error}"
                );
                false
            }
        }
    }

    /// Writes the agent's last update, `kind` at `at`, on the row, its two columns alone; false when it was not written (logged).
    /// Another holder having the row is the renewing thread's to find.
    pub(crate) fn note(&self, (kind, at): (&str, i64)) -> bool {
        match self.runs.note_activity(&self.id, &self.holder, (kind, at)) {
            Ok(written) => written,
            Err(error) => {
                tracing::warn!(
                    run = self.id,
                    "the agent's last update was not written, and is tried again: {error}"
                );
                false
            }
        }
    }

    /// Writes `row`, the run's last, trying again for up to [`LAST_WRITE`], and stops renewing. True when it was written.
    pub(crate) fn finish(self, row: &Run) -> bool {
        let until = Instant::now() + LAST_WRITE;
        let written = loop {
            if self.write(row) {
                break true;
            }
            if self.lost() || Instant::now() >= until {
                break false;
            }
            thread::sleep(RETRY);
        };
        self.end();
        written
    }

    /// Stops renewing, and waits for the thread that did.
    pub(crate) fn end(mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(renewing) = self.renewing.take() {
            let _ = renewing.join();
        }
    }
}

/// The renewing thread: a claim another holds ends it and marks the hold lost; a renewal that fails is logged and tried at the
/// next turn.
fn renew(
    dir: &Path,
    (id, holder): (&str, &str),
    seats: Option<&super::seats::SeatBook>,
    (lost, stop): (&AtomicBool, &AtomicBool),
) {
    let mut runs = None;
    let mut last = Instant::now();
    while !stop.load(Ordering::SeqCst) {
        thread::sleep(LOOK);
        // The seats are renewed every 20 seconds by the same thread, whatever the claim's own renewal comes to.
        if let Some(seats) = seats {
            seats.renew_due();
        }
        if last.elapsed() < records::RENEW {
            continue;
        }
        last = Instant::now();
        if runs.is_none() {
            match Runs::open(dir) {
                Ok(opened) => runs = Some(opened),
                Err(error) => {
                    tracing::warn!(
                        run = id,
                        "the run's claim was not renewed, and is tried again: {error}"
                    );
                    continue;
                }
            }
        }
        let Some(runs) = &runs else { continue };
        match runs.renew(id, holder) {
            Ok(true) => {}
            Ok(false) => {
                tracing::warn!(run = id, "another runner holds the run: this one stops");
                lost.store(true, Ordering::SeqCst);
                return;
            }
            Err(error) => {
                tracing::warn!(
                    run = id,
                    "the run's claim was not renewed, and is tried again: {error}"
                );
            }
        }
    }
}

/// Why a `SendMessage` was refused, as the run's row names it ([`super::refusal`]): the reason a role's pick gave, else a
/// failure of the serving's own, else a refusal of what the run asked.
pub(crate) fn refusal_of(error: &A2aError) -> &'static str {
    let named = error
        .data
        .first()
        .and_then(|info| info.get("metadata"))
        .and_then(|metadata| metadata.get(crate::delegate::role::NO_PICK))
        .and_then(Value::as_str);
    match (named, error.kind()) {
        (Some("no_room"), _) => super::refusal::NO_ROOM,
        (Some("used_up"), _) => super::refusal::USED_UP,
        (Some("failed"), _) | (None, Some(ErrorKind::Internal)) => super::refusal::FAILED,
        _ => super::refusal::REFUSED,
    }
}

/// How often, at most, the kind of the agent's last update is written on its own: `task wait --idle` counts whole seconds, so
/// a second tells its readings apart.
const ACTIVITY_EVERY: Duration = Duration::from_secs(1);

/// The agent's last update as the runner heard it, and what of it the row holds.
#[derive(Debug, Default)]
struct Activity {
    /// The kind of the last update and when, in Unix milliseconds.
    heard: Option<(String, i64)>,
    /// What the row was last written with.
    written: Option<(String, i64)>,
    /// When it was last tried.
    tried: Option<Instant>,
}

impl Activity {
    /// Takes in what the agent last sent; nothing yet changes nothing.
    fn hear(&mut self, seen: Option<(String, i64)>) {
        if seen.is_some() {
            self.heard = seen;
        }
    }

    /// The update heard that the row does not hold yet, which a whole row written now carries.
    fn unwritten(&self) -> Option<(String, i64)> {
        self.heard.clone().filter(|_| self.heard != self.written)
    }

    /// The update to write on its own at `now`: one the row does not hold yet, once [`ACTIVITY_EVERY`] passed since the last try.
    fn due(&self, now: Instant) -> Option<(String, i64)> {
        let rested = self
            .tried
            .is_none_or(|tried| now.saturating_duration_since(tried) >= ACTIVITY_EVERY);
        self.unwritten().filter(|_| rested)
    }

    /// A write was tried at `now`, carrying what was heard; `written` when it was.
    fn tried(&mut self, now: Instant, written: bool) {
        self.tried = Some(now);
        if written {
            self.written.clone_from(&self.heard);
        }
    }
}

/// How a run's driving ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ended {
    /// The task reached a final state, which the row holds.
    Final,
    /// Another runner holds the row: nothing more is written.
    Lost,
}

/// Runs the task of `row` on `bound` to its end, keeping the row through `keeper` as it goes; `stopped` ends it early (the task
/// is canceled first), and so does losing the row to another holder. `config` is the configuration served, which names the
/// login each agent runs on. The row as it ended, which the caller writes last with [`Keeper::finish`].
pub(crate) fn drive(
    bound: &Bound,
    keeper: &Keeper,
    (config, mut row): (&Config, Run),
    (request, out): (SendMessageRequest, Option<&std::path::Path>),
    stopped: &AtomicBool,
) -> (Run, Ended) {
    let watch = Watch::new();
    let claims = BTreeMap::new();
    let parameters = coqui_a2a::wire::ServiceParameters::default();
    let caller = Caller::local(bound.seat.peer(), &claims, &parameters, &watch);
    let sent = bound.seat.send_message(&caller, request);
    if keeper.lost() {
        return (row, Ended::Lost);
    }
    let task_id = match sent {
        Ok(SendMessageResponse::Task(task)) => {
            row.context_id.clone_from(&task.context_id);
            task.id
        }
        Ok(_) => {
            row.state = state::FAILED.to_owned();
            row.last_kind = Some(super::refusal::FAILED.to_owned());
            row.why = Some("the delegation answered with no task".to_owned());
            row.ended = Some(now_ms());
            return (row, Ended::Final);
        }
        Err(error) => {
            row.state = state::REJECTED.to_owned();
            row.last_kind = Some(refusal_of(&error).to_owned());
            row.ended = Some(now_ms());
            row.why = Some(error.message);
            return (row, Ended::Final);
        }
    };
    let mut seen = String::new();
    let mut activity = Activity::default();
    let mut unwritten = false;
    loop {
        if keeper.lost() {
            let _ = bound.seat.cancel_task(
                &caller,
                CancelTaskRequest {
                    id: task_id,
                    ..CancelTaskRequest::default()
                },
            );
            return (row, Ended::Lost);
        }
        if stopped.load(Ordering::SeqCst) {
            let _ = bound.seat.cancel_task(
                &caller,
                CancelTaskRequest {
                    id: task_id.clone(),
                    ..CancelTaskRequest::default()
                },
            );
            stopped.store(false, Ordering::SeqCst);
        }
        // The agent's session, which a follow-up goes on with.
        if let Some(session) = bound.seat.agent_session(&task_id)
            && row.session_id.as_deref() != Some(session.as_str())
        {
            row.session_id = Some(session);
            unwritten = true;
        }
        if let Some(mut task) = bound.seat.snapshot(&task_id) {
            // The history begins with the brief, of which no file keeps more than the run's title.
            task.history = None;
            let left_out = bound.seat.left_out(&task_id);
            if !left_out.is_empty() {
                task.metadata
                    .get_or_insert_with(Map::new)
                    .insert(LEFT_OUT.to_owned(), Value::from(left_out));
            }
            if let Some(out) = out.and_then(std::path::Path::to_str) {
                task.metadata
                    .get_or_insert_with(Default::default)
                    .insert(crate::delegate::run::OUT_FILE.to_owned(), out.into());
            }
            for (key, listed) in [
                (WAITS_ON, bound.seat.waiting(&task_id)),
                (LEFT_RUNNING, bound.seat.left_running(&task_id)),
                (STOPPED_ON_MOVE, bound.seat.stopped_on_move(&task_id)),
                (REFUSED_UNASKED, bound.seat.refused(&task_id)),
            ] {
                if !listed.is_empty() {
                    task.metadata
                        .get_or_insert_with(Map::new)
                        .insert(key.to_owned(), Value::from(listed));
                }
            }
            let unanswered = bound.seat.unanswered(&task_id);
            if !unanswered.is_empty()
                && let Ok(listed) = serde_json::to_value(unanswered)
            {
                task.metadata
                    .get_or_insert_with(Map::new)
                    .insert(UNANSWERED.to_owned(), listed);
            }
            let spend = super::spending::record_run(task.metadata.as_mut(), config);
            let text = serde_json::to_string(&task).unwrap_or_default();
            if text != seen {
                seen = text.clone();
                row.state = state_of(&task.status.state).to_owned();
                row.last_kind = Some(row.state.clone());
                row.last_at = Some(now_ms());
                if let Some(who) = served(&task) {
                    // A member that opened its own session replaces the earlier one's. One that has not yet keeps the
                    // conversation already opened, so a later member and a follow-up still have it.
                    if row
                        .member
                        .as_deref()
                        .is_some_and(|member| member != who.member)
                    {
                        row.session_id = session_on_move(
                            row.session_id.take(),
                            bound.seat.agent_session(&task_id),
                        );
                        row.model = None;
                    }
                    if who.agent.is_some() {
                        row.agent = who.agent;
                    }
                    row.model = who.model.or(row.model.take());
                    row.member = Some(who.member);
                    row.login = row.agent.as_deref().and_then(|agent| {
                        super::seats::login_of(config, agent, who.account.as_deref())
                    });
                } else if row.login.is_none() {
                    row.login = row
                        .agent
                        .as_deref()
                        .and_then(|agent| super::seats::login_of(config, agent, None));
                }
                if task.status.state.is_terminal() {
                    // The reply's file is the run's, written before the row says it ended, whoever still waits for it.
                    if let (Some(out), Some(reply)) = (out, result_text(&task))
                        && let Err(error) = std::fs::write(out, reply)
                    {
                        tracing::warn!("the reply was not written to {}: {error}", out.display());
                    }
                    row.ended = Some(now_ms());
                    if let Some(ran_out) = ran_out(&task) {
                        row.last_kind = Some(super::USED_UP.to_owned());
                        row.why = Some(used_up_line(row.login.as_deref(), &ran_out));
                    } else if failure(&task)
                        .is_some_and(|failure| failure.kind == Some(FailureKind::Policy))
                    {
                        row.last_kind = Some(super::POLICY.to_owned());
                        row.why = Some(super::POLICY_WHY.to_owned());
                    } else if not_started(&task) {
                        row.last_kind = Some(super::NOT_STARTED.to_owned());
                        row.why = Some(super::NOT_STARTED_WHY.to_owned());
                    } else if stopped_short(&task) {
                        row.last_kind = Some(super::STOPPED_SHORT.to_owned());
                        row.why = Some(super::STOPPED_SHORT_WHY.to_owned());
                    }
                }
                row.spend = spend;
                row.task = Some(text);
                if task.status.state.is_terminal() {
                    return (row, Ended::Final);
                }
                unwritten = true;
            }
        }
        // Words sent while the turn goes on. A task that just ended returned above and left them in the file for its follow-up.
        give_waiting(keeper, bound, &task_id);
        // What the agent last sent, which `task wait --idle` reads: its kind and when, never what it said. A change of the task
        // writes the whole row, with it; the agent's updates alone write its two columns, at most once in [`ACTIVITY_EVERY`].
        activity.hear(bound.seat.activity(&task_id));
        let now = Instant::now();
        if unwritten {
            if let Some((kind, at)) = activity.unwritten() {
                row.last_kind = Some(kind);
                row.last_at = Some(at);
            }
            unwritten = !keeper.write(&row);
            activity.tried(now, !unwritten);
        } else if let Some((kind, at)) = activity.due(now) {
            activity.tried(now, keeper.note((kind.as_str(), at)));
            row.last_kind = Some(kind);
            row.last_at = Some(at);
        }
        thread::sleep(LOOK);
    }
}

/// Queues the words written to the run's inbox. One the task cannot take is put back, so a follow-up still has it.
fn give_waiting(keeper: &Keeper, bound: &Bound, task_id: &str) {
    let lines = match super::inbox::take(&keeper.folder) {
        Ok(lines) => lines,
        Err(error) => {
            tracing::warn!(run = keeper.id, "the run's inbox was not read: {error}");
            return;
        }
    };
    for (index, line) in lines.iter().enumerate() {
        if let Err(error) = bound.seat.give(task_id, line) {
            tracing::warn!(run = keeper.id, "words were not queued: {error}");
            // Later lines go back first, so the one that failed stays at the front.
            for left in lines.iter().skip(index).rev() {
                if let Err(error) = super::inbox::restore(&keeper.folder, left) {
                    tracing::warn!(run = keeper.id, "words could not be put back: {error}");
                }
            }
            break;
        }
    }
}

/// The session id kept when the member that has the task changes. The one it opened replaces what was there; until it opens one, the earlier session stays.
fn session_on_move(had: Option<String>, opened: Option<String>) -> Option<String> {
    opened.or(had)
}

#[cfg(test)]
mod tests {
    use super::{ACTIVITY_EVERY, Activity, session_on_move};
    use std::time::{Duration, Instant};

    #[test]
    fn an_agent_streaming_has_its_last_update_written_once_a_second_and_the_last_one_kept() {
        let start = Instant::now();
        let mut activity = Activity::default();
        assert_eq!(activity.due(start), None, "nothing heard yet");
        let mut writes = Vec::new();
        // Five seconds of a chunk every 50 ms, looked at every 200 ms as the runner does.
        for look in 0..25_i64 {
            let now = start + Duration::from_millis(u64::try_from(look).expect("small") * 200);
            activity.hear(Some(("agent_message_chunk".to_owned(), look * 200)));
            if let Some(due) = activity.due(now) {
                writes.push(due.1);
                activity.tried(now, true);
            }
        }
        assert_eq!(writes, [0, 1000, 2000, 3000, 4000]);
        // The agent stops: what it last sent is written once the second is up, then nothing more.
        activity.hear(None);
        let quiet = start + Duration::from_millis(4800);
        assert_eq!(activity.due(quiet), None);
        let later = start + Duration::from_millis(4000) + ACTIVITY_EVERY;
        assert_eq!(
            activity.due(later),
            Some(("agent_message_chunk".to_owned(), 4800))
        );
        activity.tried(later, true);
        assert_eq!(activity.due(later + ACTIVITY_EVERY), None);
        // A write that failed is tried again a second on; a whole row carries what is not written yet.
        activity.hear(Some(("tool_call".to_owned(), 9000)));
        let failed = later + ACTIVITY_EVERY;
        assert!(activity.due(failed).is_some());
        activity.tried(failed, false);
        assert_eq!(activity.due(failed), None);
        assert_eq!(activity.unwritten(), Some(("tool_call".to_owned(), 9000)));
        assert!(activity.due(failed + ACTIVITY_EVERY).is_some());
    }

    #[test]
    fn a_member_that_opened_nothing_keeps_the_session_already_there() {
        assert_eq!(
            session_on_move(Some("sess-a".to_owned()), None),
            Some("sess-a".to_owned())
        );
        assert_eq!(
            session_on_move(Some("sess-a".to_owned()), Some("sess-b".to_owned())),
            Some("sess-b".to_owned())
        );
        assert_eq!(session_on_move(None, None), None);
    }
}
