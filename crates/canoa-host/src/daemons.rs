//! The processes extensions have the host keep (`canoa::host_daemon`): started after the libraries load and their needs are met,
//! watched until they are ready, started again by backoff when they fail, and ended with the host.
//!
//! Each daemon runs on a thread of its own that owns its process. The process is started through [`crate::spawn::Command`] in a
//! process group of its own (a job object on Windows), so ending it ends what it started, and a Windows host that dies takes it
//! along; its standard input is a pipe nothing writes and the host closes, so a program that reads it ends with the host on every
//! system. While a daemon is ready what its plan publishes is in force as a dynamic layer ([`crate::contributions::Collected::publish`]);
//! the moment it is not, that is taken out, so no program is told to use what is down.
//!
//! What stands between a daemon and its start is its needs (a secret of the store, a setting): while one is unmet the daemon stays
//! stopped with the first unmet need as its reason, in the state the host keeps ([`Supervisor::reports`]), and it starts by itself once
//! they are met. A failure is logged at `warn` with the wait before the next start; at the plan's limit the daemon stays down with
//! the last reason.
//!
//! A secret is never in a state, a log or a report: the log names the variable and the secret's id.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "processes, sockets, locks and threads are std's"
)]

use std::collections::BTreeMap;
use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use canoa::config_store::{json_of, value_of};
use canoa::contribution::{EnvAction, EnvOp, fill_port, render};
use canoa::host_daemon::{DaemonPlan, DaemonRequest, HostDaemon, Probe, Restart, port_in};
use canoa::setup::{Need, NeedKind};
use serde_json::Value as Json;

use crate::contributions::{Collected, DaemonSpec, Published, documents_of};
use crate::spawn::{Child, Command, Stdio};
use crate::stored_secrets::Book;

/// How often the supervisor looks at whether the libraries' contributions changed.
const TICK: Duration = Duration::from_millis(100);
/// How often a daemon whose needs are unmet looks at them.
const NEEDS_EVERY: Duration = Duration::from_millis(1_000);
/// How often a running daemon is looked at.
const WATCH_EVERY: Duration = Duration::from_millis(50);
/// How long a daemon has to have run for its earlier failures to be forgotten.
const STABLE: Duration = Duration::from_secs(30);
/// The longest line of a daemon's output that is kept.
const LINE_LIMIT: usize = 4096;

/// Where a daemon is in its life.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum State {
    /// It stays stopped until what it needs is in place: the reason names the first need not met.
    Blocked(String),
    /// Its process is started and not yet ready.
    Starting,
    /// It is ready, on this port when it has one.
    Ready(Option<u16>),
    /// It ended; the host starts it again after the wait (`attempt` is how many failures in a row).
    Restarting {
        /// The failures in a row.
        attempt: u32,
        /// Why the last one ended.
        reason: String,
    },
    /// It ended and stays down: it is not to be started again, or the plan's limit is reached.
    Failed(String),
    /// The host ended it.
    Stopped,
}

impl State {
    /// What a person is told: one line.
    pub(crate) fn describe(&self) -> String {
        match self {
            Self::Blocked(reason) => format!("stopped: {reason}"),
            Self::Starting => "starting".to_owned(),
            Self::Ready(Some(port)) => format!("ready on port {port}"),
            Self::Ready(None) => "ready".to_owned(),
            Self::Restarting { attempt, reason } => {
                format!("restarting, failure {attempt}: {reason}")
            }
            Self::Failed(reason) => format!("down: {reason}"),
            Self::Stopped => "stopped".to_owned(),
        }
    }
}

/// One daemon as the host keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Report {
    /// The extension that declared it.
    pub(crate) extension: String,
    /// Its name.
    pub(crate) name: String,
    /// What a person calls it.
    pub(crate) title: String,
    /// Whether the host waits for it before it serves.
    pub(crate) required: bool,
    /// Where it is.
    pub(crate) state: State,
}

struct Slot {
    report: Report,
}

/// What the supervisor and every daemon's thread share.
struct Shared {
    states: Mutex<BTreeMap<String, Slot>>,
    changed: Condvar,
    /// What each ready daemon publishes, put again on whatever the host holds when that is read anew.
    published: Mutex<BTreeMap<String, Published>>,
    /// What the libraries contribute now.
    source: Box<dyn Fn() -> Arc<Collected> + Send + Sync>,
    /// The host's secrets.
    book: Arc<dyn Book>,
    /// Whether a need that is not a secret of the store is met: a key of canoa.cfg that holds a value, a store that is open, an
    /// account that is signed in.
    held: Box<dyn Fn(&Need) -> bool + Send + Sync>,
    stopping: AtomicBool,
    /// When a stop with a limit is over: no daemon is given past it to end.
    ends_by: std::sync::OnceLock<Instant>,
    /// Where the host logs, which each of its threads logs to as well.
    dispatch: tracing::Dispatch,
}

impl Shared {
    /// How long of `within` a daemon still has to end.
    fn left(&self, within: Duration) -> Duration {
        self.ends_by.get().map_or(within, |by| {
            within.min(by.saturating_duration_since(Instant::now()))
        })
    }

    fn set(&self, key: &str, state: State) {
        let mut states = self.states.lock().unwrap_or_else(PoisonError::into_inner);
        let mut moved = false;
        if let Some(slot) = states.get_mut(key)
            && slot.report.state != state
        {
            moved = true;
            match &state {
                State::Failed(_) => {
                    tracing::warn!(daemon = key, "it is {}", state.describe());
                }
                State::Blocked(_) | State::Ready(_) => {
                    tracing::info!(daemon = key, "it is {}", state.describe());
                }
                _ => {}
            }
            slot.report.state = state;
        }
        drop(states);
        self.changed.notify_all();
        if moved {
            // What the setup says is stopped, and why, follows the daemon.
            crate::setup::changed();
        }
    }

    fn publish(&self, key: &str, published: Option<Published>) {
        {
            let mut held = self
                .published
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            match &published {
                Some(published) => {
                    held.insert(key.to_owned(), published.clone());
                }
                None => {
                    held.remove(key);
                }
            }
        }
        (self.source)().publish(key, published);
    }
}

/// A daemon's thread.
struct Runner {
    fingerprint: String,
    stop: Arc<AtomicBool>,
    handle: JoinHandle<()>,
}

/// Starts, watches and ends the daemons of the loaded libraries.
pub(crate) struct Supervisor {
    shared: Arc<Shared>,
    tick: Mutex<Option<JoinHandle<()>>>,
}

impl core::fmt::Debug for Supervisor {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Supervisor").finish_non_exhaustive()
    }
}

impl Supervisor {
    /// Starts the daemons `source` declares, and keeps up with it as it changes. `book` holds the secrets and `held` says whether
    /// any other need is met.
    pub(crate) fn start(
        source: Box<dyn Fn() -> Arc<Collected> + Send + Sync>,
        book: Arc<dyn Book>,
        held: Box<dyn Fn(&Need) -> bool + Send + Sync>,
    ) -> Arc<Self> {
        let shared = Arc::new(Shared {
            states: Mutex::new(BTreeMap::new()),
            changed: Condvar::new(),
            published: Mutex::new(BTreeMap::new()),
            source,
            book,
            held,
            stopping: AtomicBool::new(false),
            ends_by: Default::default(),
            dispatch: tracing::dispatcher::get_default(Clone::clone),
        });
        let mut runners = BTreeMap::new();
        let first = (shared.source)();
        reconcile(&shared, &first, &mut runners);
        let own = Arc::clone(&shared);
        let spawned = thread::Builder::new()
            .name("canoa-daemons".to_owned())
            .spawn(move || {
                let dispatch = own.dispatch.clone();
                tracing::dispatcher::with_default(&dispatch, || supervise(&own, first, runners));
            });
        let tick = match spawned {
            Ok(handle) => Some(handle),
            Err(error) => {
                tracing::warn!("the daemons cannot be kept up with: {error}");
                None
            }
        };
        Arc::new(Self {
            shared,
            tick: Mutex::new(tick),
        })
    }

    /// A supervisor that starts no daemon, for a serving that keeps none (a standalone run's): nothing is started, published
    /// or made for one, and stopping it ends nothing.
    pub(crate) fn idle(book: Arc<dyn Book>, ground: Arc<dyn crate::setup::Ground>) -> Arc<Self> {
        Arc::new(Self {
            shared: Arc::new(Shared {
                states: Mutex::new(BTreeMap::new()),
                changed: Condvar::new(),
                published: Mutex::new(BTreeMap::new()),
                source: Box::new(crate::contributions::current),
                book,
                held: Box::new(move |need| ground.held(need)),
                stopping: AtomicBool::new(false),
                ends_by: Default::default(),
                dispatch: tracing::dispatcher::get_default(Clone::clone),
            }),
            tick: Mutex::new(None),
        })
    }

    /// Starts the daemons of the libraries this process holds, with its secrets and what else `ground` holds.
    pub(crate) fn of_host(book: Arc<dyn Book>, ground: Arc<dyn crate::setup::Ground>) -> Arc<Self> {
        Self::start(
            Box::new(crate::contributions::current),
            book,
            Box::new(move |need| ground.held(need)),
        )
    }

    /// Every daemon and where it is, in name order: what the host keeps for whatever shows what is not running and why.
    #[cfg_attr(
        not(test),
        allow(
            dead_code,
            reason = "the state the host keeps; a screen or a command reads it"
        )
    )]
    pub(crate) fn reports(&self) -> Vec<Report> {
        self.shared
            .states
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .values()
            .map(|slot| slot.report.clone())
            .collect()
    }

    /// Waits until every `required` daemon that is on its way up is ready, or `longest` has passed. A daemon stopped by an unmet
    /// need, or down, is not waited for. Returns the daemons still on their way up (`EXTENSION/NAME`).
    pub(crate) fn wait_required(&self, longest: Duration) -> Vec<String> {
        let until = Instant::now() + longest;
        let mut states = self
            .shared
            .states
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        loop {
            let pending: Vec<String> = states
                .iter()
                .filter(|(_, slot)| {
                    slot.report.required
                        && matches!(
                            slot.report.state,
                            State::Starting | State::Restarting { .. }
                        )
                })
                .map(|(key, _)| key.clone())
                .collect();
            let left = until.saturating_duration_since(Instant::now());
            if pending.is_empty() || left.is_zero() {
                return pending;
            }
            states = self
                .shared
                .changed
                .wait_timeout(states, left.min(Duration::from_millis(100)))
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    /// [`Supervisor::stop`], with every daemon's tree killed at `by` at the latest.
    pub(crate) fn stop_by(&self, by: Instant) {
        let _ = self.shared.ends_by.set(by);
        self.stop();
    }

    /// Ends every daemon: each has its plan's `stop_seconds` to end before its whole tree is killed. Returns once none is left.
    pub(crate) fn stop(&self) {
        self.shared.stopping.store(true, Ordering::SeqCst);
        let handle = self
            .tick
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(handle) = handle {
            let _ = handle.join();
        }
    }
}

impl Drop for Supervisor {
    fn drop(&mut self) {
        self.stop();
    }
}

/// The supervisor's thread: keeps the daemons the libraries declare running and what they publish in force, until it is stopped.
fn supervise(
    shared: &Arc<Shared>,
    mut bound: Arc<Collected>,
    mut runners: BTreeMap<String, Runner>,
) {
    while !shared.stopping.load(Ordering::SeqCst) {
        thread::sleep(TICK);
        let now = (shared.source)();
        if !Arc::ptr_eq(&bound, &now) {
            reconcile(shared, &now, &mut runners);
            let held = shared
                .published
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone();
            for (key, published) in held {
                now.publish(&key, Some(published));
            }
            bound = now;
        }
    }
    for runner in runners.values() {
        runner.stop.store(true, Ordering::SeqCst);
    }
    for (_, runner) in runners {
        let _ = runner.handle.join();
    }
    let keys: Vec<String> = shared
        .published
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .keys()
        .cloned()
        .collect();
    for key in keys {
        shared.publish(&key, None);
    }
}

/// Makes the daemons running the ones `collected` declares: one whose declaration or settings changed is ended and started anew, one
/// no longer declared is ended, a new one is started.
fn reconcile(shared: &Arc<Shared>, collected: &Collected, runners: &mut BTreeMap<String, Runner>) {
    let wanted: Vec<DaemonSpec> = collected.daemons();
    let gone: Vec<String> = runners
        .iter()
        .filter(|(key, runner)| {
            !wanted
                .iter()
                .any(|spec| &spec.key() == *key && spec.fingerprint() == runner.fingerprint)
        })
        .map(|(key, _)| key.clone())
        .collect();
    for key in gone {
        if let Some(runner) = runners.remove(&key) {
            runner.stop.store(true, Ordering::SeqCst);
            let _ = runner.handle.join();
        }
        shared
            .states
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&key);
        shared.publish(&key, None);
    }
    for spec in wanted {
        let key = spec.key();
        if runners.contains_key(&key) {
            continue;
        }
        shared
            .states
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(
                key.clone(),
                Slot {
                    report: Report {
                        extension: spec.extension.clone(),
                        name: spec.decl.name.clone(),
                        title: spec
                            .decl
                            .title
                            .clone()
                            .unwrap_or_else(|| spec.decl.name.clone()),
                        required: spec.decl.required,
                        state: State::Starting,
                    },
                },
            );
        let fingerprint = spec.fingerprint();
        let stop = Arc::new(AtomicBool::new(false));
        let own = Arc::clone(shared);
        let flag = Arc::clone(&stop);
        let spawned = thread::Builder::new()
            .name(format!("canoa-daemon-{key}"))
            .spawn(move || {
                let dispatch = own.dispatch.clone();
                tracing::dispatcher::with_default(&dispatch, || live(&own, &spec, &flag));
            });
        match spawned {
            Ok(handle) => {
                runners.insert(
                    key,
                    Runner {
                        fingerprint,
                        stop,
                        handle,
                    },
                );
            }
            Err(error) => shared.set(
                &key,
                State::Failed(format!("its thread cannot start: {error}")),
            ),
        }
    }
    shared.changed.notify_all();
}

/// How one run of a daemon went.
enum Cycle {
    /// The host is ending it.
    Stop,
    /// An unmet need kept it from starting.
    Blocked,
    /// It ended, or never came up.
    Ended {
        reason: String,
        ran: Duration,
        restart: Restart,
    },
}

/// A daemon's life: needs, plan, start, ready, watch, and again after a failure by the plan's backoff.
fn live(shared: &Shared, spec: &DaemonSpec, stop: &AtomicBool) {
    let key = spec.key();
    let mut failures = 0_u32;
    loop {
        match cycle(shared, spec, stop) {
            Cycle::Stop => break,
            Cycle::Blocked => nap(stop, NEEDS_EVERY),
            Cycle::Ended {
                reason,
                ran,
                restart,
            } => {
                shared.publish(&key, None);
                if ran >= STABLE {
                    failures = 0;
                }
                failures += 1;
                if !restart.on_failure {
                    shared.set(&key, State::Failed(reason));
                    return;
                }
                if restart.max.is_some_and(|max| failures > max) {
                    shared.set(
                        &key,
                        State::Failed(format!(
                            "{reason}; it ended {failures} times in a row, which is its limit"
                        )),
                    );
                    return;
                }
                let wait = restart.wait_ms(failures);
                tracing::warn!(
                    daemon = key,
                    "it ended: {reason}; starting it again in {wait} ms (failure {failures})"
                );
                shared.set(
                    &key,
                    State::Restarting {
                        attempt: failures,
                        reason,
                    },
                );
                nap(stop, Duration::from_millis(wait));
            }
        }
        if stop.load(Ordering::SeqCst) {
            break;
        }
    }
    shared.publish(&key, None);
    shared.set(&key, State::Stopped);
}

/// Sleeps `total`, less when `stop` is raised.
fn nap(stop: &AtomicBool, total: Duration) {
    let until = Instant::now() + total;
    while !stop.load(Ordering::SeqCst) {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return;
        }
        thread::sleep(left.min(Duration::from_millis(20)));
    }
}

/// The first need `needs` names that is not met, as a sentence.
fn unmet(shared: &Shared, needs: &[Need]) -> Option<String> {
    needs.iter().find_map(|need| {
        let (met, what) = match need.kind {
            NeedKind::Secret => (
                matches!(shared.book.read(&need.target), Ok(Some(_))),
                format!("the secret {} is not in the store", need.target),
            ),
            NeedKind::Setting => ((shared.held)(need), format!("{} is not set", need.target)),
            NeedKind::Unlock => (
                (shared.held)(need),
                format!("the store {} is locked", need.target),
            ),
            NeedKind::SignIn => (
                (shared.held)(need),
                format!("{} is not signed in", need.target),
            ),
            _ => (true, String::new()),
        };
        (!met).then(|| format!("it needs {}: {what}", need.title))
    })
}

/// The plan of the daemon, asked of its provider now.
fn plan_of(spec: &DaemonSpec) -> Result<DaemonPlan, String> {
    let offer = spec
        .registry
        .offers::<dyn HostDaemon>()
        .find(|each| each.id() == spec.decl.provider)
        .ok_or_else(|| format!("no provider {} serves host_daemon", spec.decl.provider))?;
    let provider = offer
        .default_instance()
        .ok_or_else(|| format!("{} has no instance to ask", spec.decl.provider))?;
    let request = DaemonRequest::new(
        &spec.decl.name,
        std::env::consts::OS,
        std::env::consts::ARCH,
        value_of(&spec.settings),
    );
    let plan = provider
        .plan(request, &crate::reach::host())
        .map_err(|why| format!("its plan: {why}"))?;
    match plan.problem() {
        Some(problem) => Err(format!("its plan: {problem}")),
        None => Ok(plan),
    }
}

/// A value of a plan's variable, read from the store when it is a secret or a template.
fn value_of_op(shared: &Shared, op: &EnvOp) -> Result<Option<String>, String> {
    if let Some(text) = &op.value {
        return Ok(Some(text.clone()));
    }
    if let Some(id) = &op.secret {
        return match shared.book.read(id) {
            Ok(Some(found)) => Ok(Some(found.to_string())),
            Ok(None) => Err(format!(
                "{} needs the secret {id}, which the store does not hold",
                op.name
            )),
            Err(why) => Err(format!("{} needs the secret {id}: {why}", op.name)),
        };
    }
    if let Some(template) = &op.template {
        return render(template, None, &mut |id| {
            shared
                .book
                .read(id)
                .ok()
                .flatten()
                .map(|found| found.to_string())
        })
        .map(Some)
        .map_err(|id| format!("{} needs {id}, which it does not have", op.name));
    }
    Ok(None)
}

/// Secrets written as files for one process, in a folder only the person can enter; the folder and what is in it go when this does.
struct PrivateFiles {
    dir: std::path::PathBuf,
}

impl PrivateFiles {
    fn make() -> std::io::Result<Self> {
        /// Counts the folders this process made, so two made in the same instant get different names.
        static MADE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let unique = format!(
            "canoa-daemon-{}-{}-{}",
            std::process::id(),
            MADE.fetch_add(1, Ordering::SeqCst),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |elapsed| elapsed.as_nanos())
        );
        let dir = std::env::temp_dir().join(unique);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt as _;
            std::fs::DirBuilder::new().mode(0o700).create(&dir)?;
        }
        #[cfg(not(unix))]
        std::fs::create_dir(&dir)?;
        Ok(Self { dir })
    }

    /// Writes `content` to a new file named for `variable` and answers its path.
    fn put(&self, variable: &str, content: &str) -> std::io::Result<std::path::PathBuf> {
        let name: String = variable
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        let path = self.dir.join(name);
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            options.mode(0o600);
        }
        options.open(&path)?.write_all(content.as_bytes())?;
        Ok(path)
    }
}

impl Drop for PrivateFiles {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A process the host started, and what ends its tree.
struct Running {
    child: Child,
    /// The secrets it was given as files, removed when it is dropped.
    _files: Option<PrivateFiles>,
    #[cfg(windows)]
    job: Option<win32job::Job>,
    /// What it wrote to its standard output, until ready.
    lines: Option<Receiver<String>>,
}

impl Running {
    /// Ends it and what it started: its input closes, a termination signal goes to its group where the system has one, and the tree is
    /// killed when it has not ended in `within`.
    fn end(&mut self, within: Duration) {
        drop(self.child.stdin.take());
        #[cfg(unix)]
        terminate_group(self.child.id());
        let until = Instant::now() + within;
        loop {
            match self.child.try_wait() {
                Ok(Some(_)) | Err(_) => break,
                Ok(None) if Instant::now() >= until => {
                    let _ = self.child.kill();
                    let _ = self.child.wait();
                    break;
                }
                Ok(None) => thread::sleep(Duration::from_millis(10)),
            }
        }
        self.child.end_group_after_exit();
        #[cfg(windows)]
        drop(self.job.take());
    }
}

#[cfg(unix)]
fn terminate_group(pid: u32) {
    if let Some(group) = i32::try_from(pid)
        .ok()
        .filter(|pid| *pid > 1)
        .and_then(rustix::process::Pid::from_raw)
    {
        let _ = rustix::process::kill_process_group(group, rustix::process::Signal::TERM);
    }
}

/// Starts the plan's process, its standard output read line by line.
fn launch(shared: &Shared, key: &str, plan: &DaemonPlan) -> Result<Running, String> {
    for id in &plan.generate {
        crate::stored_secrets::ensure(&*shared.book, id)
            .map_err(|why| format!("the secret {id} cannot be made: {why}"))?;
    }
    let files = if plan.secret_files.is_empty() {
        None
    } else {
        Some(
            PrivateFiles::make()
                .map_err(|error| format!("its secret files cannot be made: {error}"))?,
        )
    };
    let mut command = Command::new(&plan.program);
    command.of_the_host();
    for file in &plan.secret_files {
        let value = match shared.book.read(&file.secret) {
            Ok(Some(found)) => found,
            Ok(None) => {
                return Err(format!(
                    "{} needs the secret {}, which the store does not hold",
                    file.variable, file.secret
                ));
            }
            Err(why) => {
                return Err(format!(
                    "{} needs the secret {}: {why}",
                    file.variable, file.secret
                ));
            }
        };
        let path = files
            .as_ref()
            .map(|files| files.put(&file.variable, &value))
            .transpose()
            .map_err(|error| format!("the file of {} cannot be written: {error}", file.variable))?;
        if let Some(path) = path {
            command.env(&file.variable, path);
        }
    }
    command
        .args(&plan.args)
        .stdin(Stdio::Piped)
        .stdout(Stdio::Piped)
        .stderr(Stdio::Piped)
        .own_group();
    if let Some(dir) = &plan.working_dir {
        command.current_dir(dir);
    }
    for op in &plan.env {
        match op.action {
            EnvAction::Remove => {
                command.env_remove(&op.name);
            }
            _ => {
                if let Some(value) = value_of_op(shared, op)? {
                    command.env(&op.name, value);
                }
            }
        }
    }
    let mut child = command
        .spawn()
        .map_err(|error| format!("{} cannot be started: {error}", plan.program))?;
    #[cfg(windows)]
    let job = match crate::spawn::job::contain(&mut child) {
        Ok(job) => job,
        Err(error) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("its job object cannot be made: {error}"));
        }
    };
    let (sender, lines) = channel();
    if let Some(out) = child.stdout.take() {
        let spawned = thread::Builder::new()
            .name("canoa-daemon-output".to_owned())
            .spawn(move || {
                for line in lines_of(out) {
                    let _ = sender.send(line);
                }
            });
        if let Err(error) = spawned {
            tracing::warn!(daemon = key, "its output cannot be read: {error}");
        }
    }
    if let Some(err) = child.stderr.take() {
        let name = key.to_owned();
        let dispatch = shared.dispatch.clone();
        let _ = thread::Builder::new()
            .name("canoa-daemon-errors".to_owned())
            .spawn(move || {
                tracing::dispatcher::with_default(&dispatch, || {
                    for line in lines_of(err) {
                        tracing::debug!(daemon = name, "stderr: {line}");
                    }
                });
            });
    }
    Ok(Running {
        child,
        _files: files,
        #[cfg(windows)]
        job,
        lines: Some(lines),
    })
}

/// The lines `source` gives, each cut at [`LINE_LIMIT`] bytes.
fn lines_of(source: impl std::io::Read + Send + 'static) -> impl Iterator<Item = String> {
    let mut reader = BufReader::new(source);
    core::iter::from_fn(move || {
        let mut line = Vec::new();
        match (&mut reader)
            .take(LINE_LIMIT as u64)
            .read_until(b'\n', &mut line)
        {
            Ok(0) | Err(_) => None,
            Ok(_) => Some(String::from_utf8_lossy(&line).trim_end().to_owned()),
        }
    })
}

/// Whether a request for `path` on loopback at `port` is answered with a success.
fn http_ok(port: u16, path: &str) -> bool {
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let Ok(mut stream) = TcpStream::connect_timeout(&address, Duration::from_millis(300)) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
    let request = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n");
    if stream.write_all(request.as_bytes()).is_err() {
        return false;
    }
    let mut head = [0_u8; 16];
    let mut got = 0;
    while got < head.len() {
        match stream.read(&mut head[got..]) {
            Ok(0) | Err(_) => break,
            Ok(read) => got += read,
        }
    }
    String::from_utf8_lossy(&head[..got])
        .split_whitespace()
        .nth(1)
        .is_some_and(|code| code.starts_with('2'))
}

fn tcp_ok(port: u16) -> bool {
    TcpStream::connect_timeout(
        &SocketAddr::from((Ipv4Addr::LOCALHOST, port)),
        Duration::from_millis(300),
    )
    .is_ok()
}

/// Waits for the process to be ready by the plan's probe: its port (when it has one), or why it is not.
fn ready(
    running: &mut Running,
    plan: &DaemonPlan,
    stop: &AtomicBool,
) -> Result<Option<u16>, String> {
    let within = Duration::from_secs(plan.ready_within());
    let until = Instant::now() + within;
    let lines = running.lines.take();
    let outcome = loop {
        if stop.load(Ordering::SeqCst) {
            break Err(String::new());
        }
        if let Ok(Some(status)) = running.child.try_wait() {
            break Err(format!("it ended with {status} before it was ready"));
        }
        let found = match plan.ready.probe {
            Probe::Immediately => Some(None),
            Probe::Tcp => plan.ready.port.filter(|port| tcp_ok(*port)).map(Some),
            Probe::Http => plan
                .ready
                .port
                .zip(plan.ready.path.as_deref())
                .filter(|(port, path)| http_ok(*port, path))
                .map(|(port, _)| Some(port)),
            Probe::Line => {
                let pattern = plan.ready.line.as_deref().unwrap_or_default();
                match lines
                    .as_ref()
                    .map(|each| each.recv_timeout(WATCH_EVERY))
                    .unwrap_or(Err(RecvTimeoutError::Disconnected))
                {
                    Ok(line) => port_in(pattern, &line).map(Some),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => {
                        thread::sleep(WATCH_EVERY);
                        None
                    }
                }
            }
            _ => Some(None),
        };
        if let Some(port) = found {
            break Ok(port);
        }
        if Instant::now() >= until {
            break Err(format!(
                "it was not ready after {} seconds",
                within.as_secs()
            ));
        }
        if !matches!(plan.ready.probe, Probe::Line) {
            thread::sleep(WATCH_EVERY);
        }
    };
    drop(lines);
    outcome
}

/// What the plan says is in force while the daemon is ready, with its port in it.
fn published_of(spec: &DaemonSpec, plan: &DaemonPlan, port: Option<u16>) -> Published {
    let fill = |value: &coqui_acp_api::guatiao::Value| -> coqui_acp_api::guatiao::Value {
        let mut document = json_of(value).unwrap_or(Json::Null);
        if let Some(port) = port {
            fill_port(&mut document, port);
        }
        value_of(&document)
    };
    let env: Vec<EnvOp> = plan
        .publishes
        .env
        .iter()
        .filter(|op| op.problem().is_none())
        .cloned()
        .map(|mut op| {
            if let Some(port) = port {
                let text = port.to_string();
                op.value = op.value.map(|value| value.replace("{port}", &text));
                op.template = op.template.map(|value| value.replace("{port}", &text));
            }
            op
        })
        .collect();
    let (defaults, enforced) = documents_of(
        &spec.extension,
        &fill(&plan.publishes.defaults),
        &fill(&plan.publishes.shared),
        &fill(&plan.publishes.enforced),
    );
    Published {
        extension: spec.extension.clone(),
        title: spec.title.clone(),
        daemon: spec.decl.name.clone(),
        env,
        defaults,
        enforced,
    }
}

/// One run: wait for the needs, plan, start, wait for ready, publish, watch, and end.
fn cycle(shared: &Shared, spec: &DaemonSpec, stop: &AtomicBool) -> Cycle {
    let key = spec.key();
    if stop.load(Ordering::SeqCst) {
        return Cycle::Stop;
    }
    if let Some(reason) = unmet(shared, &spec.decl.needs) {
        shared.set(&key, State::Blocked(reason));
        return Cycle::Blocked;
    }
    let ended = |reason: String, ran: Duration, restart: Restart| Cycle::Ended {
        reason,
        ran,
        restart,
    };
    shared.set(&key, State::Starting);
    let plan = match plan_of(spec) {
        Ok(plan) => plan,
        Err(why) => return ended(why, Duration::ZERO, Restart::standard()),
    };
    let began = Instant::now();
    let mut running = match launch(shared, &key, &plan) {
        Ok(running) => running,
        Err(why) => return ended(why, began.elapsed(), plan.restart),
    };
    let stop_after = Duration::from_secs(plan.stop_after());
    let port = match ready(&mut running, &plan, stop) {
        Ok(port) => port,
        Err(why) => {
            running.end(shared.left(stop_after));
            if stop.load(Ordering::SeqCst) {
                return Cycle::Stop;
            }
            return ended(why, began.elapsed(), plan.restart);
        }
    };
    let up = Instant::now();
    shared.publish(&key, Some(published_of(spec, &plan, port)));
    shared.set(&key, State::Ready(port));
    let outcome = loop {
        if stop.load(Ordering::SeqCst) {
            break None;
        }
        match running.child.try_wait() {
            Ok(Some(status)) => break Some(format!("it ended with {status}")),
            Err(error) => break Some(format!("it cannot be watched: {error}")),
            Ok(None) => thread::sleep(WATCH_EVERY),
        }
    };
    shared.publish(&key, None);
    running.end(shared.left(stop_after));
    match outcome {
        None => Cycle::Stop,
        Some(why) => ended(why, up.elapsed(), plan.restart),
    }
}

#[cfg(test)]
mod tests;
