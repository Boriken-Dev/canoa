//! `canoa run`: a brief run by a process of its own with nothing else running, and the runner that holds it (`--runner`). What
//! reads, waits for, stops and answers a run is `cli/task.rs`.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "files, processes and the clock are std's"
)]

use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use clap::Args;

use super::args::{ConfigArgs, Format};
use super::commands::layers_of;
use super::{Failed, Front, home_of, task};
use crate::config::{Config, EntryKind};
use crate::home::Home;
use crate::run::records::{Claimed, Run, Runs, state};
use crate::run::runner::{self, Ask, DEFAULT_ROLE};
use crate::run::{self as runs, link};

/// How long the caller waits for the runner's first record.
const FIRST_RECORD: Duration = Duration::from_secs(60);
/// How often a waiting command reads the row.
pub(super) const POLL: Duration = Duration::from_millis(250);
/// The first wait for a run's start, which doubles up to [`POLL`]: a start that is quick is seen at once.
const FIRST_POLL: Duration = Duration::from_millis(10);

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
    /// A project the run belongs to, which `tasks` shows and `roles --spent` sums by; the name of the folder of the git
    /// repository the run works in when left out, else of its folder.
    #[arg(long)]
    pub(super) project: Option<String>,
    /// How the role's members are ordered for this run: priority, headroom, round_robin or least_recent, or several with commas,
    /// each settling the ties of the ones before it.
    #[arg(long, conflicts_with = "agent")]
    pub(super) strategy: Option<String>,
    /// Leave a member of the role out of this run: every member on the agent entry or the account of this name. May be given
    /// more than once.
    #[arg(long = "not", value_name = "NAME", conflicts_with = "agent")]
    pub(super) left_out: Vec<String>,
    /// The run is finished only when its last message ends with this word: one that does not is asked once to go on, and then
    /// has stopped half way (status 13). The role's `ends_with` when left out.
    #[arg(long, value_name = "WORD")]
    pub(super) ends_with: Option<String>,
    /// Write the agent's reply to this file rather than standard output. The run writes it when it ends, also with --detach,
    /// and so do its follow-ups.
    #[arg(long)]
    pub(super) out: Option<PathBuf>,
    /// Start a detached run also in a folder whose git checkout is in the middle of a rebase, a merge, a cherry-pick, a
    /// revert or a bisect, which is refused otherwise.
    #[arg(long, requires = "detach")]
    pub(super) start_anyway: bool,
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

/// A failure that ends a run's command with one of the run's statuses.
pub(super) fn ending(status: i32, why: impl ToString) -> Failed {
    Failed {
        status: u8::try_from(status).unwrap_or(1),
        why: why.to_string(),
    }
}

pub(super) fn runs_of(home: &Home) -> Result<Runs, Failed> {
    Runs::open(&runs::dir(home.dir())).map_err(Failed::run)
}

pub(super) fn config_of(config: Option<&str>, front: &dyn Front) -> Result<Config, Failed> {
    let args = ConfigArgs {
        config: config.map(str::to_owned),
        format: Format::Text,
    };
    let layers = layers_of(&args, front, true)?;
    let config = Config::load_layers(&layers).map_err(Failed::usage)?;
    // What a command asks of an account, before or with no host, leaves by the routes this file says.
    crate::network::stand_alone(&config, &layers);
    Ok(config)
}

/// The project of a run in `folder`: the name of the top folder of the git repository it is in, else its own name.
fn project_of(folder: &Path) -> Option<String> {
    let top = folder
        .ancestors()
        .find(|dir| dir.join(".git").exists())
        .unwrap_or(folder);
    top.file_name()
        .map(|name| name.to_string_lossy().into_owned())
}

/// The git work of the checkout holding `folder` that is half done, when its state says one is; nothing when it cannot be
/// told.
fn unsettled(folder: &Path) -> Option<&'static str> {
    let top = folder.ancestors().find(|dir| dir.join(".git").exists())?;
    let git = top.join(".git");
    // A linked worktree and a submodule keep their state in the folder their `.git` file names.
    let state = if git.is_dir() {
        git
    } else {
        let named = std::fs::read_to_string(git).ok()?;
        top.join(named.strip_prefix("gitdir:")?.trim())
    };
    [
        ("rebase-merge", "a rebase"),
        ("rebase-apply", "a rebase or `git am`"),
        ("MERGE_HEAD", "a merge"),
        ("CHERRY_PICK_HEAD", "a cherry-pick"),
        ("REVERT_HEAD", "a revert"),
        ("BISECT_LOG", "a bisect"),
    ]
    .into_iter()
    .find(|(name, _)| state.join(name).exists())
    .map(|(_, what)| what)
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

/// The strategies `--strategy` names, by the rules of a role's own `strategy`; it names at least one.
fn strategies_of(text: &str) -> Result<coqui_acp_pool::Strategies, String> {
    let strategies: coqui_acp_pool::Strategies = text
        .parse()
        .map_err(|error: coqui_acp_pool::UnknownStrategy| error.to_string())?;
    if strategies.as_slice().is_empty() {
        return Err("no strategy is named".to_owned());
    }
    coqui_acp_pool::check_strategies(strategies.as_slice()).map_err(|issue| issue.to_string())?;
    Ok(strategies)
}

/// What a run is started with: `canoa run`'s options, or the arguments of `mcp-tasks`' `run` tool.
#[derive(Clone, Copy)]
pub(super) struct Start<'a> {
    pub(super) role: Option<&'a str>,
    pub(super) agent: Option<&'a str>,
    pub(super) model: Option<&'a str>,
    pub(super) effort: Option<&'a str>,
    pub(super) cwd: Option<&'a Path>,
    pub(super) title: Option<&'a str>,
    pub(super) project: Option<&'a str>,
    pub(super) strategy: Option<&'a str>,
    /// The names whose members the run leaves out of its role.
    pub(super) left_out: &'a [String],
    /// The word the last message ends with, in place of the role's `ends_with`.
    pub(super) ends_with: Option<&'a str>,
    /// Whether a folder whose git work is half done is refused: a run nobody watches, not told to start anyway.
    pub(super) refuse_unsettled: bool,
    /// canoa.cfg, as `--config` or `CANOA_CONFIG` names it.
    pub(super) config: Option<&'a str>,
}

/// `canoa run`.
pub(super) fn run(args: &RunArgs, front: &dyn Front) -> Result<(), Failed> {
    if let Some(id) = &args.runner {
        return hold(
            id,
            (
                args.config.as_deref(),
                &args.left_out,
                args.out.as_deref(),
                args.ends_with.as_deref(),
            ),
            front,
        );
    }
    let start = Start {
        role: args.role.as_deref(),
        agent: args.agent.as_deref(),
        model: args.model.as_deref(),
        effort: args.effort.as_deref(),
        cwd: args.cwd.as_deref(),
        title: args.title.as_deref(),
        project: args.project.as_deref(),
        strategy: args.strategy.as_deref(),
        left_out: &args.left_out,
        ends_with: args.ends_with.as_deref(),
        refuse_unsettled: args.detach && !args.start_anyway,
        config: args.config.as_deref(),
    };
    let (home, rows, row, brief) = prepare(
        &start,
        || read_brief(args.brief.as_deref().unwrap_or("-")),
        front,
    )?;
    let shown = Shown {
        detach: args.detach,
        json: args.json,
        out: args.out.as_deref(),
    };
    launch(
        front,
        (&home, &rows),
        &row,
        &brief,
        (
            row.config.as_deref(),
            shown,
            &args.left_out,
            args.ends_with.as_deref(),
        ),
    )
}

/// Everything `canoa run` checks and writes before its runner starts, with the brief `brief` gives: the strategy, the folder, the
/// role or agent, how deep in runs it would be, the home's key and the run's row. The home, its runs, the row and the brief.
pub(super) fn prepare(
    start: &Start<'_>,
    brief: impl FnOnce() -> Result<String, Failed>,
    front: &dyn Front,
) -> Result<(Home, Runs, Run, String), Failed> {
    if let Some(text) = start.strategy {
        strategies_of(text).map_err(|why| Failed::usage(format!("--strategy: {why}")))?;
    }
    if start.ends_with.is_some_and(|word| word.trim().is_empty()) {
        return Err(Failed::usage("--ends-with takes a word"));
    }
    let folder = start
        .cwd
        .ok_or_else(|| Failed::usage("--cwd names the folder the agent works in"))?;
    // The folder as programs name it: Windows' verbatim form (`\\?\C:\...`) is not one every program takes.
    let folder = std::fs::canonicalize(folder)
        .ok()
        .filter(|folder| folder.is_dir())
        .map(|folder| crate::share::plain(&folder).into_owned())
        .ok_or_else(|| Failed::usage(format!("--cwd {} is not a folder", folder.display())))?;
    if start.refuse_unsettled
        && let Some(what) = unsettled(&folder)
    {
        let folder = folder.display();
        return Err(Failed::usage(format!(
            "{folder} is in the middle of {what}: finish or abort it first (`git -C {folder} status` says how), or start the run there anyway with --start-anyway"
        )));
    }
    let brief = brief()?;
    let config = config_of(start.config, front)?;
    let role = match (start.role, start.agent) {
        (Some(_), Some(_)) => {
            return Err(Failed::usage("a run names a role or an agent, not both"));
        }
        (Some(role), _) => {
            if !config.roles.contains_key(role) {
                return Err(Failed::usage(format!(
                    "{} has no role {role:?}",
                    canoa::brand::CONFIG_FILE
                )));
            }
            Some(role.to_owned())
        }
        (None, Some(agent)) => {
            if !config.entries.iter().any(|entry| entry.name == agent) {
                return Err(Failed::usage(format!(
                    "{} has no agent entry {agent:?}",
                    canoa::brand::CONFIG_FILE
                )));
            }
            None
        }
        (None, None) => Some(DEFAULT_ROLE.to_owned()),
    };
    if start.agent.is_none() && (start.model.is_some() || start.effort.is_some()) {
        return Err(Failed::usage(
            "a model or an effort is given with an agent, not a role",
        ));
    }
    if start.agent.is_some() && start.strategy.is_some() {
        return Err(Failed::usage(
            "a strategy orders a role's members: it is not given with an agent",
        ));
    }
    if !start.left_out.is_empty() && start.agent.is_some() {
        return Err(Failed::usage(
            "`not` leaves members of a role out: it is not given with an agent",
        ));
    }
    check_left_out(&config, role.as_deref(), start.left_out, front)?;
    let home = home_of(front)?;
    // A home a run makes is this user's alone, as the runs in it are.
    if !home.dir().exists() {
        crate::control::owned_dir(home.dir()).map_err(Failed::run)?;
    }
    let rows = runs_of(&home)?;
    let depth = depth_here(&rows)?;
    within_depth(&config, role.as_deref(), depth, "this run")?;
    let id = runs::new_id();
    let dir = runs::run_dir(home.dir(), &id);
    crate::control::owned_dir(&dir).map_err(Failed::run)?;
    // The home's key, which the runner proves the caller by, is made here when the home has none, one command at a time, so
    // two runs started at once on a new home make one key; the runner only reads it.
    rows.one_at_a_time(|| {
        home.identity(None)
            .map(drop)
            .map_err(|error| error.to_string())
    })
    .map_err(Failed::run)?
    .map_err(|why| Failed::run(format!("the home's key: {why}")))?;
    let title = start.title.map(str::to_owned).or_else(|| {
        brief
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .map(|line| line.chars().take(80).collect())
    });
    let row = Run {
        id: id.clone(),
        role,
        agent: start.agent.map(str::to_owned),
        model: start.model.map(str::to_owned),
        effort: start.effort.map(str::to_owned),
        strategy: start.strategy.map(str::to_owned),
        folder: folder.display().to_string(),
        project: start
            .project
            .map(str::to_owned)
            .or_else(|| project_of(&folder)),
        title,
        state: state::STARTING.to_owned(),
        created: runner::now_ms(),
        // This command answers for the run until its runner holds it, so a reader does not take it for lost meanwhile.
        pid: Some(i64::from(std::process::id())),
        pid_started: runs::own_start(),
        depth: Some(i64::from(depth)),
        config: start
            .config
            .filter(|value| !value.is_empty())
            .map(absolute_config),
        ..Run::default()
    };
    rows.put_new(&row).map_err(Failed::run)?;
    Ok((home, rows, row, brief))
}

/// Refuses a name canoa.cfg has nothing called, which would leave nothing out without a word, and warns of one no member of
/// `role` runs on. The role `default` made for a run that names none is not in canoa.cfg: its members are not checked.
pub(super) fn check_left_out(
    config: &Config,
    role: Option<&str>,
    names: &[String],
    front: &dyn Front,
) -> Result<(), Failed> {
    if let Some(name) = names
        .iter()
        .find(|name| !crate::roles::is_named(config, name))
    {
        return Err(Failed::usage(format!(
            "{} has no agent entry or account {name:?} to leave out",
            canoa::brand::CONFIG_FILE
        )));
    }
    let Some((role, members)) =
        role.and_then(|role| Some((role, &config.roles.get(role)?.members)))
    else {
        return Ok(());
    };
    for name in names.iter().filter(|name| {
        !members
            .iter()
            .any(|member| crate::roles::runs_on(config, member, name))
    }) {
        front.say(&format!(
            "warning: no member of role {role} runs on {name:?}, so leaving it out changes nothing"
        ));
    }
    Ok(())
}

/// The character between two files of a `--config` or `CANOA_CONFIG` value.
const CONFIG_SEPARATOR: char = if cfg!(windows) { ';' } else { ':' };

/// A `--config` or `CANOA_CONFIG` value with each file by its absolute path, so a follow-up started from another folder reads the
/// same files. A `+` in front, which puts the files on top of the usual layers, stays.
pub(super) fn absolute_config(value: &str) -> String {
    let (on_top, list) = value
        .strip_prefix('+')
        .map_or(("", value), |rest| ("+", rest));
    let files: Vec<String> = list
        .split(CONFIG_SEPARATOR)
        .map(|file| {
            std::path::absolute(file)
                .map_or_else(|_| file.to_owned(), |path| path.display().to_string())
        })
        .collect();
    format!("{on_top}{}", files.join(&CONFIG_SEPARATOR.to_string()))
}

/// The first file a canoa.cfg value a run was started with names that is no longer there.
pub(super) fn missing_config(value: &str) -> Option<PathBuf> {
    value
        .strip_prefix('+')
        .unwrap_or(value)
        .split(CONFIG_SEPARATOR)
        .map(PathBuf::from)
        .find(|file| !file.is_file())
}

/// Refuses, with 2, `what` (a run or a follow-up) at `depth` in runs when the `max_depth` of its role in `config` (the default
/// for a run of an agent) is less.
pub(super) fn within_depth(
    config: &Config,
    role: Option<&str>,
    depth: u32,
    what: &str,
) -> Result<(), Failed> {
    let most = role
        .and_then(|role| config.roles.get(role))
        .map(|role| role.run.max_depth)
        .unwrap_or(crate::config::RunLimits::default().max_depth);
    if depth > most {
        return Err(Failed::usage(format!(
            "{what} would be {depth} deep in runs, and its role's max_depth is {most}: a run's agent starts no run deeper than that"
        )));
    }
    Ok(())
}

/// The most runs read to find the one this process was started below.
const MOST_RUNS_READ: usize = 10_000;

/// How deep in runs a run this process starts is: one more than the run its agent was started from, which the agent's
/// environment says ([`canoa::brand::RUN_DEPTH`]) and, should a program have left that out, a run whose runner is among the
/// processes this one was started from; 1 below none.
pub(super) fn depth_here(rows: &Runs) -> Result<u32, Failed> {
    let told = std::env::var(canoa::brand::RUN_DEPTH)
        .ok()
        .and_then(|depth| depth.trim().parse::<u32>().ok())
        .unwrap_or(0);
    let line = crate::usage_splice::ancestors(std::process::id());
    let mut below = 0_u32;
    if !line.is_empty() {
        let (every, _) = rows.list(MOST_RUNS_READ).map_err(Failed::run)?;
        for run in every.iter().filter(|run| !state::is_final(&run.state)) {
            let Some(pid) = run.pid.and_then(|pid| u32::try_from(pid).ok()) else {
                continue;
            };
            if line.contains(&pid) && runs::seats::alive(pid, run.pid_started.unwrap_or(0)) {
                let depth = run
                    .depth
                    .and_then(|depth| u32::try_from(depth).ok())
                    .unwrap_or(1);
                below = below.max(depth);
            }
        }
    }
    Ok(told.max(below).saturating_add(1))
}

/// How the command that starts a run ends: at once with the run's id (`detach`), or with its end or question, as JSON or text,
/// its reply to `out`.
#[derive(Clone, Copy)]
pub(super) struct Shown<'a> {
    pub(super) detach: bool,
    pub(super) json: bool,
    pub(super) out: Option<&'a Path>,
}

/// Starts the runner of `row`, whose row is written, with `brief` on its standard input and `config` as canoa.cfg, and ends as
/// `shown` says.
pub(super) fn launch(
    front: &dyn Front,
    (home, rows): (&Home, &Runs),
    row: &Run,
    brief: &str,
    (config, shown, left_out, ends_with): (Option<&str>, Shown<'_>, &[String], Option<&str>),
) -> Result<(), Failed> {
    let begun = begin(
        front,
        (home, rows),
        row,
        brief,
        (config, shown.detach, left_out, shown.out, ends_with),
    )?;
    after(front, (home, rows), begun, shown)
}

/// How a run's start came out, once the command that started it may leave it.
pub(super) enum Begun {
    /// It ended before its task began, or was refused as its runner chose a member: the run as it ended.
    Ended(Run),
    /// Its task began (and may since have ended): the run as it was then.
    Going(Run),
}

/// Ends the command that started a run as `shown` says, once it `begun`: a run that ended at its start with its own status, a
/// detached one with its id, else once it ends or asks.
pub(super) fn after(
    front: &dyn Front,
    (home, rows): (&Home, &Runs),
    begun: Begun,
    shown: Shown<'_>,
) -> Result<(), Failed> {
    let row = match begun {
        Begun::Ended(row) => {
            return task::finish(front, home, &row, rows, (shown.json, shown.out));
        }
        Begun::Going(row) => row,
    };
    if shown.detach {
        return task::show(front, home, &row, rows, (shown.json, true));
    }
    let ended = task::wait_for(
        home,
        rows,
        core::slice::from_ref(&row.id),
        task::Limits::default(),
        task::Until::EndOrQuestion,
    )?;
    task::finish(front, home, &ended, rows, (shown.json, shown.out))
}

/// Starts the runner of `row`, whose row is written, with `brief` on its standard input and `config` as canoa.cfg, and waits for
/// its first record; a `detached` start waits on until its task began or was refused, so a start the role refuses (no member
/// with room, a follow-up's login full) ends with its own status.
pub(super) fn begin(
    front: &dyn Front,
    (home, rows): (&Home, &Runs),
    row: &Run,
    brief: &str,
    (config, detached, left_out, out, ends_with): (
        Option<&str>,
        bool,
        &[String],
        Option<&Path>,
        Option<&str>,
    ),
) -> Result<Begun, Failed> {
    // The runner is told the whole path: it does not work where this command does.
    let out = out
        .map(std::path::absolute)
        .transpose()
        .map_err(Failed::run)?;
    let id = row.id.clone();
    let dir = runs::run_dir(home.dir(), &id);
    let mut child = start_runner(
        &id,
        (&dir, detached),
        (config, left_out, out.as_deref(), ends_with),
        front,
    )?;
    // The brief goes to the runner over its standard input, never through a file another process could change meanwhile; a
    // runner that refused before reading it ends, which the loop below reports.
    if let Some(mut input) = child.stdin.take() {
        let _ = input.write_all(brief.as_bytes());
    }
    let started = Instant::now();
    let mut wait = FIRST_POLL;
    let row = loop {
        let now = rows.get(&id).map_err(Failed::run)?;
        if let Some(row) = now.filter(|row| row.state != state::STARTING) {
            break row;
        }
        if let Ok(Some(status)) = child.try_wait() {
            if let Some(row) = rows
                .get(&id)
                .map_err(Failed::run)?
                .filter(|row| row.state != state::STARTING)
            {
                break row;
            }
            let why = format!(
                "the run's runner ended ({status}) before it held the run: see {}",
                dir.join(LOG).display()
            );
            let _ = rows.fail_unheld(&id, &why, runner::now_ms());
            return Err(Failed::run(why));
        }
        if started.elapsed() > FIRST_RECORD {
            return Err(Failed::run(format!(
                "the run's runner did not start the task in {} seconds: see {}",
                FIRST_RECORD.as_secs(),
                dir.join(LOG).display()
            )));
        }
        std::thread::sleep(wait);
        wait = (wait * 2).min(POLL);
    };
    // A run that ended before its runner answered (refused, or failed as it started) ends this command as it ended.
    if state::is_final(&row.state) {
        return Ok(Begun::Ended(row));
    }
    // A detached run is shown once its task began or was refused, so a start the role refuses (no member with room, a follow-up's
    // login full) ends this command with its own status; a task that began and already ended is shown by its id as any other.
    let mut row = row;
    let mut wait = FIRST_POLL;
    while detached && row.state == state::SUBMITTED && started.elapsed() <= FIRST_RECORD {
        let ended = child.try_wait().is_ok_and(|status| status.is_some());
        std::thread::sleep(wait);
        wait = (wait * 2).min(POLL);
        if let Some(now) = rows.get(&id).map_err(Failed::run)? {
            row = now;
        }
        if ended {
            break;
        }
    }
    if row.state == state::REJECTED {
        return Ok(Begun::Ended(row));
    }
    Ok(Begun::Going(row))
}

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
    brief_of(text)
}

/// A brief as a run takes it: refused when it holds nothing but white space.
pub(super) fn brief_of(text: String) -> Result<String, Failed> {
    if text.trim().is_empty() {
        return Err(Failed::usage("the brief is empty"));
    }
    Ok(text)
}

/// Starts `canoa run --runner ID` detached from this process: on Windows its own process group, a console with no window, out of the caller's
/// job (when the job lets no process leave it, inside it if this command waits for the run, `detached` false, else not at all);
/// on Unix it leaves the caller's session itself. Its standard input is a pipe the brief is written to.
fn start_runner(
    id: &str,
    (dir, detached): (&Path, bool),
    (config, left_out, out, ends_with): (Option<&str>, &[String], Option<&Path>, Option<&str>),
    front: &dyn Front,
) -> Result<std::process::Child, Failed> {
    let program = front
        .program()
        .map_err(|error| Failed::run(format!("this program cannot find itself: {error}")))?;
    let path = dir.join(LOG);
    crate::control::owned_file(&path).map_err(Failed::run)?;
    let log = std::fs::OpenOptions::new()
        .write(true)
        .truncate(true)
        .open(&path)
        .map_err(Failed::run)?;
    let mut command = Command::new(&program.path);
    command
        .args(&program.args)
        .args(["run", "--runner", id])
        // Told to the runner and kept nowhere: a follow-up runs on the member that ran.
        .args(left_out.iter().map(|name| format!("--not={name}")))
        .args(out.map(|out| {
            let mut argument = std::ffi::OsString::from("--out=");
            argument.push(out);
            argument
        }))
        .args(ends_with.map(|word| format!("--ends-with={word}")))
        // A run started from a run's agent's shell hands its task's bearer to nothing it starts.
        .env_remove(canoa::brand::TASK_URL)
        .env_remove(canoa::brand::TASK_TOKEN)
        .stdin(Stdio::piped())
        .stdout(log.try_clone().map_err(Failed::run)?)
        .stderr(log);
    // The runner reads the canoa.cfg its run was started with, never one this command's own environment names.
    match config {
        Some(config) => command.env(canoa::brand::CONFIG, config),
        None => command.env_remove(canoa::brand::CONFIG),
    };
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

/// The home's key as it is, never made: the command that started the run made it.
pub(super) fn home_key(home: &Home) -> Result<cabuya::auth::Identity, String> {
    let method = home
        .recorded()
        .map_err(|error| error.to_string())?
        .ok_or("the home has no key yet")?;
    cabuya::auth::Identity::read(
        &coqui_peer::storage::Folder::at(home.dir()),
        agentic_peer::home::identity_file(method),
    )
    .map_err(|error| error.to_string())?
    .ok_or("the home has no key yet")?
    .of_method(method)
    .map_err(|error| error.to_string())
}

/// `canoa run --runner ID`: takes the run, then holds it to its end. A run another runner holds, or that ended, is refused.
fn hold(
    id: &str,
    (config, left_out, out, ends_with): (Option<&str>, &[String], Option<&Path>, Option<&str>),
    front: &dyn Front,
) -> Result<(), Failed> {
    if !runs::is_id(id) {
        return Err(Failed::usage("--runner takes a run's id"));
    }
    // Out of the caller's session first, so neither the runner nor its agents have the caller's terminal.
    if let Err(error) = runs::detach::own_session() {
        tracing::warn!("the runner stays in its caller's session: {error}");
    }
    let home = home_of(front)?;
    let runs_dir = runs::dir(home.dir());
    let rows = runs_of(&home)?;
    let pid = std::process::id();
    let holder = format!("runner:{pid}:{}", runs::new_id());
    let row = match rows
        .claim(id, &holder, (i64::from(pid), runs::own_start()))
        .map_err(Failed::run)?
    {
        Claimed::Held(row) => *row,
        Claimed::Missing => return Err(Failed::usage(format!("no run {id}"))),
        Claimed::Taken => {
            return Err(Failed::usage(format!(
                "run {id} is held by another runner, or was: a run is held once"
            )));
        }
        Claimed::Over(ended) => {
            return Err(Failed::usage(format!("run {id} already ended: {ended}")));
        }
    };
    // The run counts on its login in every process of the home; a runs' database whose seats cannot be read leaves it counting
    // in this runner only, which the log says.
    let seats = match runs::seats::SeatBook::open(&runs_dir, "runner", row.project.as_deref()) {
        Ok(seats) => Some(seats),
        Err(error) => {
            tracing::warn!(run = id, "the run counts on no shared seat: {error}");
            None
        }
    };
    let keeper = runner::Keeper::start(rows, &runs_dir, (id, &holder), seats.clone());
    let mut row = row;
    match serve_run(
        id,
        &home,
        (config, left_out, out, ends_with),
        front,
        (&keeper, &mut row),
        seats,
    ) {
        Ok((ended, runner::Ended::Final)) => {
            if !keeper.finish(&ended) {
                tracing::warn!(run = id, "the run's last row was not written");
            }
            tracing::info!(run = id, state = ended.state, "the run ended");
            Ok(())
        }
        Ok((_, runner::Ended::Lost)) => {
            keeper.end();
            Err(Failed::run(format!(
                "run {id} is held by another runner: this one stopped"
            )))
        }
        Err(why) => {
            row.state = state::FAILED.to_owned();
            row.why = Some(why.clone());
            row.ended = Some(runner::now_ms());
            let _ = keeper.finish(&row);
            Err(Failed::run(why))
        }
    }
}

/// The run `id` that `keeper` holds, served to its end: the brief from standard input, the serving, the pipe, then the task. The
/// row as it ended, and how; an error for a run that failed before its task began.
fn serve_run(
    id: &str,
    home: &Home,
    (config, left_out, out, ends_with): (Option<&str>, &[String], Option<&Path>, Option<&str>),
    front: &dyn Front,
    (keeper, row): (&runner::Keeper, &mut Run),
    seats: Option<std::sync::Arc<runs::seats::SeatBook>>,
) -> Result<(Run, runner::Ended), String> {
    let mut brief = String::new();
    std::io::stdin()
        .read_to_string(&mut brief)
        .map_err(|error| format!("the brief: {error}"))?;
    if brief.trim().is_empty() {
        return Err("the brief is empty".to_owned());
    }
    let config = config_of(config, front).map_err(|failed| failed.why)?;
    let ask = Ask {
        role: row.role.clone().filter(|_| row.agent.is_none()),
        agent: row.agent.clone(),
        model: row.model.clone(),
        effort: row.effort.clone(),
        strategies: row.strategy.as_deref().map(strategies_of).transpose()?,
        left_out: left_out.to_vec(),
        ends_with: ends_with.map(str::to_owned),
    };
    let profile = ask
        .agent
        .as_deref()
        .and_then(|agent| first_profile(&config, agent));
    let served = runner::runner_config(&config, &ask);
    let identity = home_key(home).map_err(|why| format!("the home's key: {why}"))?;
    let program = front
        .program()
        .map_err(|error| format!("this program cannot find itself: {error}"))?;
    let runs_dir = runs::dir(home.dir());
    // A request to end this process cancels the run, as `task stop` does, and the run's last row says so.
    let canceled = Arc::new(AtomicBool::new(false));
    let asked = Arc::clone(&canceled);
    front
        .when_asked_to_end(Box::new(move || {
            asked.store(true, core::sync::atomic::Ordering::SeqCst);
        }))
        .map_err(|error| format!("the requests to end could not be watched: {error}"))?;
    let bound = runner::bind(
        (home.dir(), &runs_dir),
        &served,
        identity.clone(),
        (program.path, program.args),
        (
            id,
            PathBuf::from(&row.folder),
            (
                runner::limits_of(&served, &ask),
                row.depth
                    .and_then(|depth| u32::try_from(depth).ok())
                    .unwrap_or(1),
                ask.left_out.clone(),
                runner::ends_with_of(&served, &ask),
            ),
        ),
        seats,
    )?;
    let fail = |bound: runner::Bound, why: String| {
        bound.stop();
        why
    };
    let name = match runs::pipe_name(home.dir(), id) {
        Ok(name) => name,
        Err(error) => return Err(fail(bound, format!("the run's pipe: {error}"))),
    };
    let listener = match link::bind(&name) {
        Ok(listener) => listener,
        Err(error) => return Err(fail(bound, format!("the run's pipe: {error}"))),
    };
    let key = match link::runner_key(&identity) {
        Ok(key) => key,
        Err(error) => return Err(fail(bound, format!("the run's key: {error}"))),
    };
    row.runner_key = Some(key.peer_id().to_string());
    let stopping = Arc::new(AtomicBool::new(false));
    let serving = {
        let (seat, stopping, home_key) = (
            Arc::clone(&bound.seat),
            Arc::clone(&stopping),
            identity.peer_id(),
        );
        match std::thread::Builder::new()
            .name("canoa-run-pipe".to_owned())
            .spawn(move || link::serve(&listener, (&key, home_key), &seat, &stopping))
        {
            Ok(serving) => serving,
            Err(error) => return Err(fail(bound, format!("the run's pipe: {error}"))),
        }
    };
    row.pipe = Some(name.to_string());
    row.state = state::SUBMITTED.to_owned();
    // The command that started the run waits for this row: it is written before the task begins, tried again until it is.
    let until = Instant::now() + FIRST_RECORD;
    while !keeper.write(row) && !keeper.lost() && Instant::now() < until {
        std::thread::sleep(Duration::from_secs(1));
    }
    let mut request = runner::request((id, row.title.as_deref()), &ask, &brief, profile.as_deref());
    if let Some(earlier) = row.follows.clone() {
        match goes_on(home, &earlier) {
            Ok(goes_on) => {
                request
                    .metadata
                    .get_or_insert_with(serde_json::Map::new)
                    .insert(crate::delegate::run::FOLLOW.to_owned(), goes_on);
            }
            Err(why) => return Err(fail(bound, why)),
        }
    }
    let ended = if keeper.lost() {
        (row.clone(), runner::Ended::Lost)
    } else {
        runner::drive(
            &bound,
            keeper,
            (&served, row.clone()),
            (request, out),
            &canceled,
        )
    };
    stopping.store(true, core::sync::atomic::Ordering::SeqCst);
    let _ = serving.join();
    // The agent's processes end with the serving, and this process with the run.
    bound.stop();
    Ok(ended)
}

/// What a follow-up of the run `earlier` goes on with, as its request's metadata carries it: the agent's session, its context,
/// the member of its role that ran it, until when that one is out of usage, and what the run last wrote.
fn goes_on(home: &Home, earlier: &str) -> Result<serde_json::Value, String> {
    let rows = runs_of(home).map_err(|failed| failed.why)?;
    let row = rows
        .get(earlier)
        .map_err(|error| error.to_string())?
        .ok_or_else(|| {
            format!("run {earlier}, which this one follows up, is not in the records")
        })?;
    let session = row.session_id.clone().ok_or_else(|| {
        format!("run {earlier} has no session of its agent to go on with: it ended before its agent opened one")
    })?;
    let task = row
        .task
        .as_deref()
        .and_then(|task| serde_json::from_str::<coqui_a2a::model::Task>(task).ok());
    serde_json::to_value(crate::delegate::run::GoesOn {
        session,
        context: row.context_id.clone(),
        member: member_of(&row).filter(|_| row.role.is_some()),
        said: task.as_ref().and_then(last_written),
        limit: task
            .as_ref()
            .and_then(ran_out_of)
            .and_then(|out| out.report),
    })
    .map_err(|error| error.to_string())
}

/// What the task of a run that ran out says of it.
fn ran_out_of(task: &coqui_a2a::model::Task) -> Option<crate::delegate::run::RanOut> {
    let ran_out = task.metadata.as_ref()?.get(crate::delegate::run::RAN_OUT)?;
    serde_json::from_value::<crate::delegate::run::RanOut>(ran_out.clone()).ok()
}

/// The last words of a run: its last turn's reply, else what it wrote last before it stopped, cut short.
fn last_written(task: &coqui_a2a::model::Task) -> Option<String> {
    let progress = || {
        let artifact =
            task.artifacts.as_ref()?.iter().find(|artifact| {
                artifact.name.as_deref() == Some(crate::delegate::run::PROGRESS)
            })?;
        let last = artifact
            .parts
            .iter()
            .rev()
            .find_map(|part| part.text.as_deref())?;
        Some(last.trim_start().to_owned())
    };
    let text = runner::last_reply(task)
        .filter(|text| !text.is_empty())
        .or_else(progress)?;
    Some(text.chars().take(SAID_CHARS).collect())
}

/// The most of an earlier run's words a follow-up carries.
const SAID_CHARS: usize = 4096;

/// The id of the role's member that ran `row`, as its task's `served` metadata names it (the row's `member` describes it).
fn member_of(row: &Run) -> Option<String> {
    #[derive(serde::Deserialize)]
    struct Served {
        member: String,
    }
    let task = serde_json::from_str::<coqui_a2a::model::Task>(row.task.as_deref()?).ok()?;
    let served = task.metadata?.remove("served")?;
    serde_json::from_value::<Served>(served)
        .ok()
        .map(|served| served.member)
}

#[cfg(test)]
mod tests {
    use super::{CONFIG_SEPARATOR, absolute_config, missing_config, strategies_of};

    #[test]
    fn a_runs_canoa_cfg_is_kept_by_absolute_paths_and_a_file_gone_is_named() {
        let here = std::env::current_dir().expect("a folder");
        let both = format!("+a.cfg{CONFIG_SEPARATOR}b.cfg");
        let kept = absolute_config(&both);
        let files: Vec<&str> = kept
            .strip_prefix('+')
            .expect("still on top")
            .split(CONFIG_SEPARATOR)
            .collect();
        assert_eq!(
            files,
            [
                here.join("a.cfg").display().to_string(),
                here.join("b.cfg").display().to_string()
            ]
        );
        let missing = missing_config(&kept).expect("neither is there");
        assert!(missing.ends_with("a.cfg"), "{}", missing.display());
        let this = std::env::current_exe().expect("this test");
        assert_eq!(missing_config(&this.display().to_string()), None);
    }

    #[test]
    fn a_run_orders_a_role_by_one_strategy_or_several_and_a_wrong_list_is_refused_in_words() {
        for (text, read) in [
            ("headroom", "headroom"),
            ("priority, headroom", "priority,headroom"),
        ] {
            assert_eq!(strategies_of(text).expect("read").to_string(), read);
        }
        for (text, why) in [
            ("round-robin", "round-robin"),
            ("headroom,headroom", "headroom"),
            ("round_robin,headroom", "round_robin"),
            (" ", "no strategy"),
        ] {
            let refused = strategies_of(text).expect_err("refused");
            assert!(refused.contains(why), "{text}: {refused}");
        }
    }
}
