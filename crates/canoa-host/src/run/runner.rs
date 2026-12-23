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
    CancelTaskRequest, Message, Role, SendMessageConfiguration, SendMessageRequest,
    SendMessageResponse, Task, TaskState,
};
use coqui_a2a::{Agent as _, Caller, Watch};
use coqui_peer_webcrypto::TrustStore;
use serde_json::{Map, Value};

use super::records::{self, Run, Runs, state};
use crate::config::{Config, EntryKind, RoleConfig, RoleMember};
use crate::delegate::run::{RunRule, RunSeat};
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
    let role = match (&ask.role, &ask.agent) {
        (Some(role), _) => Some(role.as_str()),
        (None, None) => Some(DEFAULT_ROLE),
        (None, Some(_)) => None,
    };
    role.and_then(|role| served.roles.get(role))
        .map(|role| role.run)
        .unwrap_or_default()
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
    pub(crate) fn stop(mut self) {
        self.seat.stop_now();
        self.stopper.stop();
        if let Some(running) = self.running.take() {
            let _ = running.join();
        }
    }
}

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
    (id, folder, (limits, depth)): (&str, PathBuf, (crate::config::RunLimits, u32)),
    seats: Option<Arc<super::seats::SeatBook>>,
) -> Result<Bound, String> {
    crate::scripts::use_home(runs);
    let trust =
        TrustStore::open(&runs.join(id).join("peers")).map_err(|error| error.to_string())?;
    let options = ServeOptions::new(program)
        .with_program_args(args)
        .with_nothing_to_serve(true)
        .with_accounts_home(home)
        .with_seats(seats)
        .without_daemons();
    let rule = RunRule::new(approvals(config))
        .with_limits(limits)
        .with_depth(depth);
    let serving =
        Serving::bind(config, identity, trust, &options).map_err(|error| error.to_string())?;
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

/// The reply of a task: the text of its `result` artifact.
pub(crate) fn result_text(task: &Task) -> Option<String> {
    task.artifacts
        .as_ref()?
        .iter()
        .find(|artifact| artifact.name.as_deref() == Some("result"))
        .map(|artifact| {
            artifact
                .parts
                .iter()
                .filter_map(|part| part.text.as_deref())
                .collect::<String>()
        })
}

/// What the task's status message says, when it says something.
pub(crate) fn status_text(task: &Task) -> Option<String> {
    task.status
        .message
        .as_ref()
        .map(Message::joined_text)
        .filter(|text| !text.is_empty())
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
        (Some("failed"), _) | (None, Some(ErrorKind::Internal)) => super::refusal::FAILED,
        _ => super::refusal::REFUSED,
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
    request: SendMessageRequest,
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
    let mut heard: Option<(String, i64)> = None;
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
        if row.session_id.is_none()
            && let Some(session) = bound.seat.agent_session(&task_id)
        {
            row.session_id = Some(session);
            unwritten = true;
        }
        if let Some(mut task) = bound.seat.snapshot(&task_id) {
            // The history begins with the brief, of which no file keeps more than the run's title.
            task.history = None;
            let text = serde_json::to_string(&task).unwrap_or_default();
            if text != seen {
                seen = text.clone();
                row.state = state_of(&task.status.state).to_owned();
                row.last_kind = Some(row.state.clone());
                row.last_at = Some(now_ms());
                if let Some(who) = served(&task) {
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
                    row.ended = Some(now_ms());
                }
                row.task = Some(text);
                if task.status.state.is_terminal() {
                    return (row, Ended::Final);
                }
                unwritten = true;
            }
        }
        // What the agent last sent, which `task wait --idle` reads: its kind and when, never what it said.
        let activity = bound.seat.activity(&task_id);
        if activity.is_some() && activity != heard {
            heard.clone_from(&activity);
            if let Some((kind, at)) = activity {
                row.last_kind = Some(kind);
                row.last_at = Some(at);
                unwritten = true;
            }
        }
        if unwritten {
            unwritten = !keeper.write(&row);
        }
        thread::sleep(LOOK);
    }
}
