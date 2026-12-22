//! `canoa run`, `canoa tasks` and `canoa task`: a brief run by a process of its own with nothing else running, and the commands
//! that list it, wait for it and stop it.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "files, processes and the clock are std's"
)]

use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use clap::Args;
use coqui_a2a::model::{CancelTaskRequest, Task};
use coqui_peer_webcrypto::PeerId;

use super::args::{ConfigArgs, Format};
use super::commands::{layers_of, print};
use super::{Failed, Front, home_of};
use crate::config::{Config, EntryKind};
use crate::home::Home;
use crate::run::records::{Run, Runs, state};
use crate::run::runner::{self, Ask, DEFAULT_ROLE};
use crate::run::{self as runs, link};

/// How long the caller waits for the runner's first record.
const FIRST_RECORD: Duration = Duration::from_secs(60);
/// How often a waiting command reads the row.
const POLL: Duration = Duration::from_millis(250);
/// The most runs `tasks` lists.
const LIST: usize = 10_000;
/// How long `tasks` keeps showing a run that ended, without `--all`.
const RECENT_MS: i64 = 24 * 60 * 60 * 1000;

/// `canoa run`.
#[derive(Debug, Args)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "each is a flag of the command line"
)]
pub(super) struct RunArgs {
    /// The role of canoa.cfg to give the brief to: its member with room takes it. With neither --role nor --agent, the role
    /// `default` when canoa.cfg has one, else every account that can run a session, the one with the most left first.
    #[arg(long, conflicts_with = "agent")]
    pub(super) role: Option<String>,
    /// The agent entry of canoa.cfg to give the brief to, on its own account and profile.
    #[arg(long)]
    pub(super) agent: Option<String>,
    /// The model, with --agent.
    #[arg(long, requires = "agent")]
    pub(super) model: Option<String>,
    /// The reasoning effort, with --agent.
    #[arg(long, requires = "agent")]
    pub(super) effort: Option<String>,
    /// The folder the agent works in.
    #[arg(long, required_unless_present = "runner")]
    pub(super) cwd: Option<PathBuf>,
    /// The brief: a file, or `-` for standard input.
    #[arg(long, required_unless_present = "runner")]
    pub(super) brief: Option<String>,
    /// What `tasks` shows for the run; the brief's first line when left out.
    #[arg(long)]
    pub(super) title: Option<String>,
    /// A project the run belongs to, which `tasks` shows.
    #[arg(long)]
    pub(super) project: Option<String>,
    /// How the role's members are ordered for this run: priority, headroom, round-robin or least-recent.
    #[arg(long, conflicts_with = "agent")]
    pub(super) strategy: Option<String>,
    /// Write the agent's reply to this file rather than standard output.
    #[arg(long)]
    pub(super) out: Option<PathBuf>,
    /// Print the run as JSON.
    #[arg(long)]
    pub(super) json: bool,
    /// Print the run's id as soon as it started, and leave it running.
    #[arg(long)]
    pub(super) detach: bool,
    /// canoa.cfg, as `serve` reads it.
    #[arg(long, env = canoa::brand::CONFIG)]
    pub(super) config: Option<String>,
    /// Hold the run ID: what `canoa run` starts. There is nothing for a person to run.
    #[arg(long, hide = true)]
    pub(super) runner: Option<String>,
}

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
pub(super) struct TaskArgs {
    /// The run's id, as `canoa run` printed it.
    pub(super) id: String,
    /// Wait for the run to end, or to ask a question.
    #[arg(long)]
    pub(super) wait: bool,
    /// With --wait, stop waiting after this many seconds (the run goes on).
    #[arg(long, requires = "wait")]
    pub(super) timeout: Option<u64>,
    /// Cancel the run's task.
    #[arg(long, conflicts_with = "wait")]
    pub(super) stop: bool,
    /// Print the run as JSON.
    #[arg(long)]
    pub(super) json: bool,
}

/// A failure that ends a run's command with one of the run's statuses.
fn ending(status: i32, why: impl ToString) -> Failed {
    Failed {
        status: u8::try_from(status).unwrap_or(1),
        why: why.to_string(),
    }
}

fn runs_of(home: &Home) -> Result<Runs, Failed> {
    Runs::open(&runs::dir(home.dir())).map_err(Failed::run)
}

fn config_of(config: Option<&str>, front: &dyn Front) -> Result<Config, Failed> {
    let args = ConfigArgs {
        config: config.map(str::to_owned),
        format: Format::Text,
    };
    let layers = layers_of(&args, front, true)?;
    Config::load_layers(&layers).map_err(Failed::usage)
}

/// The first profile of an agent entry, which a session of it runs with when it names none.
fn first_profile(config: &Config, agent: &str) -> Option<String> {
    config
        .entries
        .iter()
        .find(|entry| entry.name == agent)
        .and_then(|entry| match &entry.kind {
            EntryKind::Agent { profiles, .. } | EntryKind::Harness { profiles, .. } => {
                profiles.first().cloned()
            }
            _ => None,
        })
}

/// `canoa run`.
pub(super) fn run(args: &RunArgs, front: &dyn Front) -> Result<(), Failed> {
    if let Some(id) = &args.runner {
        return hold(id, args.config.as_deref(), front);
    }
    let strategy = args
        .strategy
        .as_deref()
        .map(|text| {
            text.parse::<coqui_acp_pool::Strategy>()
                .map_err(|_| Failed::usage(format!("--strategy {text:?} is not one of priority, headroom, round-robin and least-recent")))
        })
        .transpose()?;
    let folder = args
        .cwd
        .as_deref()
        .ok_or_else(|| Failed::usage("--cwd names the folder the agent works in"))?;
    let folder = std::fs::canonicalize(folder)
        .ok()
        .filter(|folder| folder.is_dir())
        .ok_or_else(|| Failed::usage(format!("--cwd {} is not a folder", folder.display())))?;
    let brief = read_brief(args.brief.as_deref().unwrap_or("-"))?;
    let config = config_of(args.config.as_deref(), front)?;
    let role = match (&args.role, &args.agent) {
        (Some(role), _) => {
            if !config.roles.contains_key(role) {
                return Err(Failed::usage(format!(
                    "{} has no role {role:?}",
                    canoa::brand::CONFIG_FILE
                )));
            }
            Some(role.clone())
        }
        (None, Some(agent)) => {
            if !config.entries.iter().any(|entry| entry.name == *agent) {
                return Err(Failed::usage(format!(
                    "{} has no agent entry {agent:?}",
                    canoa::brand::CONFIG_FILE
                )));
            }
            None
        }
        (None, None) => Some(DEFAULT_ROLE.to_owned()),
    };
    let home = home_of(front)?;
    let id = runs::new_id();
    let dir = runs::run_dir(home.dir(), &id);
    std::fs::create_dir_all(&dir).map_err(Failed::run)?;
    std::fs::write(dir.join(BRIEF), &brief).map_err(Failed::run)?;
    let rows = runs_of(&home)?;
    let title = args.title.clone().or_else(|| {
        brief
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .map(|line| line.chars().take(80).collect())
    });
    let row = Run {
        id: id.clone(),
        role,
        agent: args.agent.clone(),
        model: args.model.clone(),
        effort: args.effort.clone(),
        strategy: args.strategy.clone().filter(|_| strategy.is_some()),
        folder: folder.display().to_string(),
        project: args.project.clone(),
        title,
        state: state::STARTING.to_owned(),
        created: runner::now_ms(),
        ..Run::default()
    };
    // The caller holds the row until the runner takes it, so it does not read as lost meanwhile.
    rows.put_claimed(&row, &format!("caller:{}", std::process::id()))
        .map_err(Failed::run)?;
    let mut child = start_runner(&id, (&dir, args.detach), args.config.as_deref(), front)?;
    let started = Instant::now();
    let row = loop {
        let now = rows.get(&id).map_err(Failed::run)?;
        if let Some(row) = now.filter(|row| row.state != state::STARTING) {
            break row;
        }
        if let Ok(Some(status)) = child.try_wait() {
            return Err(Failed::run(format!(
                "the run's runner ended ({status}) before it started the task: see {}",
                dir.join(LOG).display()
            )));
        }
        if started.elapsed() > FIRST_RECORD {
            return Err(Failed::run(format!(
                "the run's runner did not start the task in {} seconds: see {}",
                FIRST_RECORD.as_secs(),
                dir.join(LOG).display()
            )));
        }
        std::thread::sleep(POLL);
    };
    if args.detach {
        return show(front, &row, &rows, args.json, true);
    }
    let ended = wait(&rows, &id, (None, Until::EndOrQuestion))?;
    finish(front, &ended, &rows, (args.json, args.out.as_deref()))
}

/// The brief's file, under the run's folder.
const BRIEF: &str = "brief.txt";
/// The runner's standard output and error, under the run's folder.
const LOG: &str = "runner.log";

fn read_brief(from: &str) -> Result<String, Failed> {
    let mut text = String::new();
    if from == "-" {
        std::io::stdin()
            .read_to_string(&mut text)
            .map_err(|error| Failed::usage(format!("--brief -: {error}")))?;
    } else {
        text = std::fs::read_to_string(from)
            .map_err(|error| Failed::usage(format!("--brief {from}: {error}")))?;
    }
    if text.trim().is_empty() {
        return Err(Failed::usage("the brief is empty"));
    }
    Ok(text)
}

/// Starts `canoa run --runner ID` detached from this process: its own process group, no console, out of the caller's job; when
/// the job lets no process leave it, inside it if this command waits for the run (`detached` false), else not at all.
fn start_runner(
    id: &str,
    (dir, detached): (&Path, bool),
    config: Option<&str>,
    front: &dyn Front,
) -> Result<std::process::Child, Failed> {
    let program = front
        .program()
        .map_err(|error| Failed::run(format!("this program cannot find itself: {error}")))?;
    let log = std::fs::File::create(dir.join(LOG)).map_err(Failed::run)?;
    let mut command = Command::new(&program.path);
    command
        .args(&program.args)
        .args(["run", "--runner", id])
        .stdin(Stdio::null())
        .stdout(log.try_clone().map_err(Failed::run)?)
        .stderr(log);
    if let Some(config) = config {
        command.env(canoa::brand::CONFIG, config);
    }
    if let Some(home) = front.home() {
        command.env(agentic_peer::home::HOME_ENV, home);
    }
    runs::detach::detach(&mut command, true);
    runs::detach::keep_streams();
    let spawned = match command.spawn() {
        // A run this command waits for may end with it: it starts inside the job.
        Err(error) if runs::detach::refused_by_job(&error) && !detached => {
            runs::detach::detach(&mut command, false);
            command.spawn()
        }
        spawned => spawned,
    };
    spawned.map_err(|error| {
        if runs::detach::refused_by_job(&error) {
            ending(
                runs::EXIT_USAGE,
                "the job this command runs in does not let a process leave it, so a detached run would end with it: run it outside that job (a terminal of its own), or without --detach",
            )
        } else {
            Failed::run(format!("the run's runner could not be started: {error}"))
        }
    })
}

/// `canoa run --runner ID`: holds the run to its end.
fn hold(id: &str, config: Option<&str>, front: &dyn Front) -> Result<(), Failed> {
    if !runs::is_id(id) {
        return Err(Failed::usage("--runner takes a run's id"));
    }
    let home = home_of(front)?;
    let rows = runs_of(&home)?;
    let mut row = rows
        .get(id)
        .map_err(Failed::run)?
        .ok_or_else(|| Failed::usage(format!("no run {id}")))?;
    let holder = format!("runner:{}", std::process::id());
    let fail = |mut row: Run, why: String| -> Failed {
        row.state = state::FAILED.to_owned();
        row.why = Some(why.clone());
        row.ended = Some(runner::now_ms());
        let _ = rows.put_claimed(&row, &holder);
        Failed::run(why)
    };
    let dir = runs::run_dir(home.dir(), id);
    let brief = match std::fs::read_to_string(dir.join(BRIEF)) {
        Ok(brief) => brief,
        Err(error) => return Err(fail(row, format!("the brief: {error}"))),
    };
    let config = match config_of(config, front) {
        Ok(config) => config,
        Err(failed) => return Err(fail(row, failed.why)),
    };
    let ask = Ask {
        role: row.role.clone().filter(|_| row.agent.is_none()),
        agent: row.agent.clone(),
        model: row.model.clone(),
        effort: row.effort.clone(),
        strategy: row.strategy.as_deref().and_then(|text| text.parse().ok()),
    };
    let profile = ask
        .agent
        .as_deref()
        .and_then(|agent| first_profile(&config, agent));
    let served = runner::runner_config(&config, &ask);
    let identity = match home.identity(None) {
        Ok(identity) => identity,
        Err(error) => return Err(fail(row, format!("the home's key: {error}"))),
    };
    let program = match front.program() {
        Ok(program) => program,
        Err(error) => {
            return Err(fail(
                row,
                format!("this program cannot find itself: {error}"),
            ));
        }
    };
    let runs_dir = runs::dir(home.dir());
    let bound = match runner::bind(
        (home.dir(), &runs_dir),
        &served,
        identity.clone(),
        (program.path, program.args),
        (id, PathBuf::from(&row.folder)),
    ) {
        Ok(bound) => bound,
        Err(why) => return Err(fail(row, why)),
    };
    let name = match runs::pipe_name(home.dir(), id) {
        Ok(name) => name,
        Err(error) => return Err(fail(row, format!("the run's pipe: {error}"))),
    };
    let listener = match link::bind(&name) {
        Ok(listener) => listener,
        Err(error) => return Err(fail(row, format!("the run's pipe: {error}"))),
    };
    let key = match link::runner_key(&identity) {
        Ok(key) => key,
        Err(error) => return Err(fail(row, format!("the run's key: {error}"))),
    };
    let runner_key = key.peer_id().to_string();
    let stopping = Arc::new(AtomicBool::new(false));
    let serving = {
        let (seat, stopping, home_key) = (
            Arc::clone(&bound.seat),
            Arc::clone(&stopping),
            identity.peer_id(),
        );
        std::thread::Builder::new()
            .name("canoa-run-pipe".to_owned())
            .spawn(move || link::serve(&listener, (&key, home_key), &seat, &stopping))
            .map_err(Failed::run)?
    };
    row.pid = Some(i64::from(std::process::id()));
    row.pipe = Some(name.to_string());
    row.runner_key = Some(runner_key);
    row.state = state::SUBMITTED.to_owned();
    rows.put_claimed(&row, &holder).map_err(Failed::run)?;
    let request = runner::request(id, &ask, &brief, profile.as_deref());
    let canceled = AtomicBool::new(false);
    let ended = runner::drive(&bound, &rows, row, request, (&holder, &canceled));
    stopping.store(true, core::sync::atomic::Ordering::SeqCst);
    let _ = serving.join();
    bound.stop();
    let ended = ended.map_err(Failed::run)?;
    tracing::info!(run = id, state = ended.state, "the run ended");
    Ok(())
}

/// What ends a wait for a run.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Until {
    /// Its end, or a question of its agent's.
    EndOrQuestion,
    /// Its end only: a stopped run waiting for an answer is still to be canceled.
    End,
}

/// Reads the row of `id` until it ends, waits for a question when `until` says so, or `timeout` passes.
fn wait(rows: &Runs, id: &str, (timeout, until): (Option<Duration>, Until)) -> Result<Run, Failed> {
    let started = Instant::now();
    loop {
        let row = rows
            .get(id)
            .map_err(Failed::run)?
            .ok_or_else(|| ending(runs::EXIT_USAGE, format!("no run {id}")))?;
        let now = rows.now().map_err(Failed::run)?;
        let shown = row.shown_state(now);
        if state::is_final(shown)
            || (until == Until::EndOrQuestion && shown == state::INPUT_REQUIRED)
        {
            return Ok(row);
        }
        if timeout.is_some_and(|timeout| started.elapsed() >= timeout) {
            return Err(ending(
                runs::EXIT_TIMEOUT,
                format!("run {id} is still {shown}: --timeout passed"),
            ));
        }
        std::thread::sleep(POLL);
    }
}

/// The task the row last saw, as A2A wrote it.
fn task_of(row: &Run) -> Option<Task> {
    serde_json::from_str::<Task>(row.task.as_deref()?).ok()
}

/// Prints the run's reply (to `out` when named) and ends with the status its state gives.
fn finish(
    front: &dyn Front,
    row: &Run,
    rows: &Runs,
    (json, out): (bool, Option<&Path>),
) -> Result<(), Failed> {
    let now = rows.now().map_err(Failed::run)?;
    let shown = row.shown_state(now).to_owned();
    let task = task_of(row);
    let reply = task.as_ref().and_then(runner::result_text);
    if let (Some(out), Some(reply)) = (out, &reply) {
        std::fs::write(out, reply).map_err(Failed::run)?;
    }
    if json {
        print(front, &row_json(row, &shown)?)?;
    } else if out.is_none()
        && let Some(reply) = &reply
    {
        print(front, reply)?;
    }
    match runs::exit_of(&shown, row.last_kind.as_deref()) {
        Some(runs::EXIT_COMPLETED) | None => Ok(()),
        Some(status) => Err(ending(status, why_of(row, &shown, task.as_ref()))),
    }
}

/// Why a run ended the way it did, in words.
fn why_of(row: &Run, shown: &str, task: Option<&Task>) -> String {
    let said = row
        .why
        .clone()
        .or_else(|| task.and_then(runner::status_text))
        .map(|why| format!(": {why}"))
        .unwrap_or_default();
    match shown {
        state::LOST => format!(
            "run {} was lost: its runner ended without a final state",
            row.id
        ),
        state::INPUT_REQUIRED => format!("run {} waits for an answer{said}", row.id),
        _ => format!("run {} is {shown}{said}", row.id),
    }
}

/// The row as JSON, with the state a reader shows.
fn row_json(row: &Run, shown: &str) -> Result<String, Failed> {
    let mut shown_row = row.clone();
    shown_row.state = shown.to_owned();
    serde_json::to_string(&shown_row).map_err(Failed::run)
}

/// Prints one run's line, or its JSON.
fn show(
    front: &dyn Front,
    row: &Run,
    rows: &Runs,
    json: bool,
    id_only: bool,
) -> Result<(), Failed> {
    let now = rows.now().map_err(Failed::run)?;
    let shown = row.shown_state(now);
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
        .chain(row.login.clone())
        .collect::<Vec<_>>()
        .join(" ");
    format!(
        "{}  {shown:<14}  {who}  {}",
        row.id,
        row.title.as_deref().unwrap_or("")
    )
}

/// `canoa tasks`.
pub(super) fn tasks(args: &TasksArgs, front: &dyn Front) -> Result<(), Failed> {
    let home = home_of(front)?;
    let rows = runs_of(&home)?;
    let (listed, now) = rows.list(LIST).map_err(Failed::run)?;
    let since = runner::now_ms() - RECENT_MS;
    let kept: Vec<(Run, String)> = listed
        .into_iter()
        .map(|row| {
            let shown = row.shown_state(now).to_owned();
            (row, shown)
        })
        .filter(|(row, shown)| {
            args.all || !state::is_final(shown) || row.ended.unwrap_or(row.created) >= since
        })
        .collect();
    if args.json {
        let rows: Vec<Run> = kept
            .into_iter()
            .map(|(mut row, shown)| {
                row.state = shown;
                row
            })
            .collect();
        return print(front, &serde_json::to_string(&rows).map_err(Failed::run)?);
    }
    for (row, shown) in &kept {
        print(front, &line_of(row, shown))?;
    }
    Ok(())
}

/// `canoa task ID`.
pub(super) fn task(args: &TaskArgs, front: &dyn Front) -> Result<(), Failed> {
    if !runs::is_id(&args.id) {
        return Err(Failed::usage(format!("{:?} is not a run's id", args.id)));
    }
    let home = home_of(front)?;
    let rows = runs_of(&home)?;
    let row = rows
        .get(&args.id)
        .map_err(Failed::run)?
        .ok_or_else(|| Failed::usage(format!("no run {}", args.id)))?;
    if args.stop {
        return stop(&home, &rows, row, args.json, front);
    }
    if args.wait {
        let ended = wait(
            &rows,
            &args.id,
            (args.timeout.map(Duration::from_secs), Until::EndOrQuestion),
        )?;
        return finish(front, &ended, &rows, (args.json, None));
    }
    show(front, &row, &rows, args.json, false)?;
    let now = rows.now().map_err(Failed::run)?;
    let shown = row.shown_state(now).to_owned();
    match runs::exit_of(&shown, row.last_kind.as_deref()) {
        Some(runs::EXIT_COMPLETED) | None => Ok(()),
        Some(status) => Err(ending(status, why_of(&row, &shown, task_of(&row).as_ref()))),
    }
}

/// Cancels the run's task through its runner's pipe, and waits for the row to say so.
fn stop(home: &Home, rows: &Runs, row: Run, json: bool, front: &dyn Front) -> Result<(), Failed> {
    let now = rows.now().map_err(Failed::run)?;
    let shown = row.shown_state(now).to_owned();
    if state::is_final(&shown) {
        return Err(ending(
            runs::EXIT_USAGE,
            format!("run {} had already ended: {shown}", row.id),
        ));
    }
    // A run just started may not have its task yet: its runner records it once the agent took the brief.
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut row = row;
    let task_id = loop {
        if let Some(task) = task_of(&row) {
            break task.id;
        }
        let now = rows.now().map_err(Failed::run)?;
        if state::is_final(row.shown_state(now)) || Instant::now() >= deadline {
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
    };
    let name = runs::pipe_name(home.dir(), &row.id).map_err(Failed::run)?;
    let identity = home.identity(None).map_err(Failed::run)?;
    let runner: PeerId = row
        .runner_key
        .as_deref()
        .and_then(|key| key.parse().ok())
        .ok_or_else(|| Failed::run(format!("run {} has no key on record", row.id)))?;
    let answered = link::dial(&name, (identity, runner), |client| {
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
    let ended = wait(rows, &row.id, (Some(Duration::from_secs(30)), Until::End))?;
    let now = rows.now().map_err(Failed::run)?;
    let shown = ended.shown_state(now).to_owned();
    if json {
        print(front, &row_json(&ended, &shown)?)?;
    } else {
        print(front, &line_of(&ended, &shown))?;
    }
    if shown == state::CANCELED {
        Ok(())
    } else {
        Err(ending(
            runs::exit_of(&shown, ended.last_kind.as_deref()).unwrap_or(runs::EXIT_FAILED),
            why_of(&ended, &shown, task_of(&ended).as_ref()),
        ))
    }
}
