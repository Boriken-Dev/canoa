//! An agent session handing a task to another agent. The host runs one delegation agent (A2A, through `coqui-a2a`): each source
//! it may use is a skill on its card, and each task is an A2A task whose work is a normal host session of that source, opened
//! with [`crate::Local`], whose only prompt is the task.
//!
//! An agent reaches it through three MCP tools (`delegate_task`, `task_status`, `cancel`) on a loopback HTTP server behind a
//! bearer minted for that one session. The bearer is written into the session's `mcpServers` as the host relays `session/new`,
//! revoked when the connection ends, kept in memory only, and never logged. An agent that takes no HTTP MCP server is given the
//! same tools as a stdio server instead, [`bridge`], with the bearer in its environment. Every limit on what a task may be given (its source,
//! its folder, its mode, how many) is checked in [`agent`] before a process starts, so every way in takes one path.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "locks, threads and paths are std's"
)]

mod agent;
pub(crate) mod bridge;
mod channel;
mod child;
mod choice;
mod context;
mod person;
pub(crate) mod privilege;
mod remote;
pub(crate) mod role;
pub(crate) mod run;
mod server;
pub(crate) mod task_tools;
mod tools;

use canoa::brand::CONFIG_FILE;
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError, Weak};
use std::time::Duration;

use cabuya::auth::Proof;
use cabuya::link::{self, Host as LinkHost, Options, Services};
use cabuya::mux::{Heartbeat, Side};
use cabuya::peers::{NoEvents, PeerRecord, PeerStore};
use coqui_a2a::error::{A2aError, ErrorKind};
use coqui_a2a::tasks::TaskStore;
use coqui_a2a::wire::ServiceParameters;
use coqui_a2a::{Caller, Server, Watch};
use coqui_peer_webcrypto::PeerId;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest as _, Sha256};

pub(crate) use channel::{Delegating, Peek};

use crate::config::DelegateConfig;
use crate::local::Link;
use crate::profile::EffectiveDelegate;
use crate::serve::LocalError;
use privilege::Modes;

/// The `_meta` key of `initialize` that asks for the delegation tools, and of a child's permission request that names its task.
pub(crate) const META: &str = "dev.boriken.canoa/delegate";
/// The notification that tells a client what became of a task, and of what a task's agent said.
pub(crate) const DELEGATE_EVENT: &str = "_canoa/delegate/event";
/// The client's request for the updates the host kept of a task.
const DELEGATE_HISTORY: &str = "_canoa/delegate/history";
/// The client's request to stop the tasks of a session, or one of them.
const DELEGATE_STOP: &str = "_canoa/delegate/stop";
/// The client's request to start a task of the person's own, as a task of the session.
const DELEGATE_START: &str = "_canoa/delegate/start";
/// The client's request for what the session may delegate to.
const DELEGATE_TARGETS: &str = "_canoa/delegate/targets";
/// The client's request to narrow what the session may delegate to, and to set its default and its limit.
const DELEGATE_SETUP: &str = "_canoa/delegate/setup";
/// The client's request for what handing its conversation or files on would give a task.
const DELEGATE_CONTEXT: &str = "_canoa/delegate/context";
/// Notifications of a task's updates the outbox holds before the host drops the next ones (the history keeps them).
const MAX_QUEUED_UPDATES: usize = 1024;
/// The name of the MCP server the host adds to a session.
pub(crate) const SERVER_NAME: &str = canoa::brand::DELEGATE_SERVER;
/// Sessions of one connection that hold a bearer at once.
const MAX_SESSIONS: usize = 256;
/// Requests of one connection the host remembers an answer for.
const MAX_PENDING: usize = 64;

/// Who a connection is, for what it may delegate to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Principal {
    /// This process's own link: every source.
    Owner,
    /// A paired key: the entries that list it, or every entry when an entry lists no key.
    Key(PeerId),
    /// A key granted A2A: only the entries that list it by name, since a grant reaches this host's sources from the address of
    /// any entry the key may use, and an entry that lists no key would open its source to every key.
    Remote(PeerId),
}

/// A source the host can run a task on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Source {
    pub(crate) name: String,
    pub(crate) title: Option<String>,
    /// The provider id of a `harness` entry.
    pub(crate) harness: Option<String>,
    /// The working roots of its entry. A task from another machine runs in the first, since it names no folder.
    pub(crate) roots: Vec<PathBuf>,
    /// The `[host.accounts]` names its entry offers: the only accounts a task on it may name.
    pub(crate) accounts: Vec<String>,
    /// The `[host.profiles]` its entry offers, each with the names of its loadouts: the only ones a task on it may name.
    pub(crate) profiles: Vec<(String, Vec<String>)>,
    /// The programs it needs that were not found; it is not ready while any is missing.
    pub(crate) missing: Vec<String>,
    /// Where it runs, when it is another machine's agent.
    pub(crate) remote: Option<Remote>,
}

/// An agent on another machine that a task may be handed to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Remote {
    pub(crate) url: String,
    /// The only key it may prove.
    pub(crate) peer: PeerId,
    /// The source on its card the task names, when the card has several.
    pub(crate) source: Option<String>,
}

/// What a task's connection is given when the host opens it, which a client's messages cannot set.
#[derive(Clone, Debug)]
pub(crate) struct ChildContext {
    pub(crate) principal: Principal,
    pub(crate) roots: Vec<PathBuf>,
    pub(crate) depth: usize,
    /// The session of the agent that started the task, which what the task spends is recorded under.
    pub(crate) parent_session: Option<String>,
    /// What a run's task adds to its agent's environment.
    pub(crate) env: TaskEnv,
    /// The task tools a run's task gives each session of its agent, as an MCP server, when the agent takes one.
    pub(crate) task: Option<TaskServer>,
}

/// The task tools' address and a task's bearer, which each session request of the task's agent is given as the MCP server
/// `canoa-task`. Its `Debug` leaves the bearer out.
#[derive(Clone)]
pub(crate) struct TaskServer {
    pub(crate) url: String,
    pub(crate) token: String,
}

impl core::fmt::Debug for TaskServer {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("TaskServer")
            .field("url", &self.url)
            .finish_non_exhaustive()
    }
}

/// What a run's task adds to its agent's environment: how deep in runs it is and, for an agent that takes no MCP server, the task
/// tools' address and bearer. Its `Debug` names the variables, never their values.
#[derive(Clone, Default)]
pub(crate) struct TaskEnv(pub(crate) Vec<(String, String)>);

impl core::fmt::Debug for TaskEnv {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_list()
            .entries(self.0.iter().map(|(name, _)| name))
            .finish()
    }
}

/// What the delegation needs of the host it runs in.
pub(crate) trait Host: Send + Sync {
    /// The agents a task may name, in the order they are offered.
    fn sources(&self) -> Vec<Source>;
    /// Whether a connection of `who` may use `source`.
    fn may_use(&self, who: &Principal, source: &str) -> bool;
    /// What kind of agent `source` is: equal for entries that run the same provider or program, so that a mode id means the same
    /// in both. `None` when it is not known.
    fn kind(&self, source: &str) -> Option<String>;
    /// What the session `session` of the agent `source` has spent, as the host's usage log keeps it: `input`, `output`, `cache_read`, `cache_write` and
    /// `cost_micro_usd`, each present only when the agent reported it. `None` when it reported nothing, or no log is kept.
    fn usage_of(&self, _source: &str, _session: &str) -> Option<Value> {
        None
    }

    /// What `source` lists before a session starts (its models, each with its efforts) as `who` may ask it, optionally as
    /// `account`, in the shape of `options/choices`. `None` when it cannot be asked.
    fn choices(&self, _source: &str, _who: &Principal, _account: Option<&str>) -> Option<Value> {
        None
    }

    /// The harnesses that export and import a session, for a task that moves to another member; `None` when there are none.
    fn moves(&self) -> Option<Arc<crate::control::Moves>> {
        None
    }

    /// The roles of this host as `who` may use them: each with its members in order, the one that serves now and why each of the others
    /// cannot. A member whose agent `who` may not use is left out of what serves, with that as its reason.
    fn roles(&self, _who: &Principal) -> Vec<role::Offer> {
        Vec::new()
    }

    /// The roles [`Host::roles`] answers, with their names and members and nothing read of which member serves: what says which
    /// roles a connection may name, which must not wait on any member's usage.
    fn role_seats(&self, who: &Principal) -> Vec<role::Offer> {
        self.roles(who)
    }

    /// The member of `role` that takes a task now, leaving out the members in `tried` and those `who` may not use, and taking the
    /// member's turn as a new session would.
    ///
    /// # Errors
    ///
    /// Why no member can take it.
    fn pick_role(
        &self,
        _role: &str,
        _who: &Principal,
        _tried: &[String],
        _left_out: &[String],
    ) -> Result<role::Pick, role::NoPick> {
        Err(role::NoPick::Refused("this host has no roles".to_owned()))
    }

    /// Counts a task given to `source` by its name on the login it runs on (`account`, when the task named one) until the
    /// ticket is dropped, over a role's cap if need be: it is never refused. `None` where the host keeps no seats.
    fn seat_named(
        &self,
        _source: &str,
        _account: Option<&str>,
    ) -> Option<crate::run::seats::Ticket> {
        None
    }

    /// `member` of a role ran out of usage in a task that ran on `account` (of a pool, the one that served; `None` when the agent
    /// named none), with `hit`: no task or session of a role is given it meanwhile.
    fn note_limit(&self, _member: &str, _account: Option<&str>, _hit: &coqui_acp_api::LimitHit) {}

    /// As [`Self::note_limit`], for a task given to `source` by its name, on `model` when it asked for one.
    fn note_source_limit(
        &self,
        _source: &str,
        _account: Option<&str>,
        _model: Option<&str>,
        _hit: &coqui_acp_api::LimitHit,
    ) {
    }

    /// A task ended well on `account` when its agent named it: given to `source` by its name on `model`, or by a role to `member`.
    /// A limit that login ran into on that model is over.
    fn lift_limit(
        &self,
        _member: Option<&str>,
        _source: &str,
        _account: Option<&str>,
        _model: Option<&str>,
    ) {
    }

    /// What another agent wrote came back to the session `session` as the output of the task `task`: the host marks the session as
    /// exposed to it, so what it writes to memory afterwards carries the mark. A host that keeps no such mark does nothing.
    fn returned(&self, _session: &str, _task: &str) {}

    /// A connection to `source` for a task.
    fn open(&self, source: &str, context: ChildContext) -> Result<Link, LocalError>;
    /// This host's own identity, set to prove itself to `peer` and to accept no other key from it.
    fn prover(&self, peer: &PeerId) -> Result<Proof, String>;
    /// The longest message a link this host opens to another machine carries (`[host] max_message_bytes`).
    fn max_message(&self) -> usize {
        crate::config::DEFAULT_MAX_MESSAGE_BYTES
    }
}

/// What a connection that may delegate is.
#[derive(Clone, Debug)]
pub(crate) struct ConnInfo {
    pub(crate) principal: Principal,
    pub(crate) entry: String,
    pub(crate) roots: Vec<PathBuf>,
    pub(crate) depth: usize,
    /// Whether the connection is a task's own, which is offered the tools without asking.
    pub(crate) child: bool,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A caller in process, owning what a `Caller` borrows.
pub(crate) struct Who {
    peer: String,
    claims: std::collections::BTreeMap<String, String>,
    parameters: ServiceParameters,
    watch: Watch,
}

impl Who {
    pub(crate) fn new(peer: String) -> Self {
        Self {
            peer,
            claims: std::collections::BTreeMap::new(),
            parameters: ServiceParameters::default(),
            watch: Watch::new(),
        }
    }

    pub(crate) fn caller(&self) -> Caller<'_> {
        Caller::local(&self.peer, &self.claims, &self.parameters, &self.watch)
    }
}

impl Drop for Who {
    fn drop(&mut self) {
        self.watch.close();
    }
}

/// The command line of the stdio bridge: this program, with what goes before its subcommand, then `mcp-bridge`. It holds no
/// secret: the address and the bearer travel in the environment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct BridgeCommand {
    pub(crate) program: String,
    pub(crate) args: Vec<String>,
}

impl BridgeCommand {
    /// `program`, run as `PROGRAM [before] mcp-bridge`.
    pub(crate) fn new(program: &std::path::Path, before: &[std::ffi::OsString]) -> Self {
        let mut args: Vec<String> = before
            .iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        args.push("mcp-bridge".to_owned());
        Self {
            program: program.to_string_lossy().into_owned(),
            args,
        }
    }
}

/// How an agent is given the tools.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Way {
    Http,
    Stdio,
}

/// What the host keeps for every connection and session.
#[derive(Default)]
struct State {
    /// Bearer digests to the session they open.
    tokens: HashMap<[u8; 32], Arc<Session>>,
    /// A2A callers (`local:CONNECTION:SESSION`) to their sessions.
    sessions: HashMap<String, Arc<Session>>,
    /// Tasks running, across the host.
    running: usize,
    /// The connection each remote caller's session answers to, kept for as long as the session.
    remote_conns: Vec<Arc<Conn>>,
    /// Tasks of keys from other machines running, across the host: at most `max_running` less one, so the person always has a place.
    remote_running: usize,
    /// The links each key granted A2A has open now.
    links: HashMap<String, usize>,
}

/// The delegation of one host.
pub(crate) struct Engine {
    pub(crate) config: DelegateConfig,
    host: OnceLock<Arc<dyn Host>>,
    url: OnceLock<String>,
    /// What runs the stdio bridge for an agent that takes no HTTP MCP server.
    bridge: OnceLock<BridgeCommand>,
    a2a: Server,
    next: AtomicU64,
    stopped: AtomicBool,
    state: Mutex<State>,
    /// The task tools of a run's agent, started on the first run task; `None` when they could not listen.
    task_tools: OnceLock<Option<task_tools::Running>>,
}

impl Engine {
    pub(crate) fn new(config: DelegateConfig) -> Arc<Self> {
        Arc::new_cyclic(|weak| Self {
            config,
            host: OnceLock::new(),
            url: OnceLock::new(),
            bridge: OnceLock::new(),
            a2a: Server::new(agent::DelegationAgent::new(weak.clone())),
            next: AtomicU64::new(1),
            stopped: AtomicBool::new(false),
            state: Mutex::new(State::default()),
            task_tools: OnceLock::new(),
        })
    }

    fn host(&self) -> Option<&Arc<dyn Host>> {
        self.host.get()
    }

    pub(crate) fn stopped(&self) -> bool {
        self.stopped.load(Ordering::SeqCst)
    }

    /// Tells the host that the output of the task `task` was answered to `session`, once the session has a name.
    fn returned(&self, session: &Session, task: &str) {
        if let (Some(host), Some(id)) = (self.host(), session.session_id()) {
            host.returned(&id, task);
        }
    }

    /// The session a bearer opens. The table is keyed by the bearer's digest, so no comparison of the secret itself is timed.
    pub(crate) fn session_of_token(&self, bearer: &str) -> Option<Arc<Session>> {
        let digest: [u8; 32] = Sha256::digest(bearer.as_bytes()).into();
        lock(&self.state).tokens.get(&digest).cloned()
    }

    fn session_of_peer(&self, peer: &str) -> Option<Arc<Session>> {
        lock(&self.state).sessions.get(peer).cloned()
    }

    /// The source called `name`, as the host lists it.
    fn source(&self, name: &str) -> Option<Source> {
        self.host()?
            .sources()
            .into_iter()
            .find(|source| source.name == name)
    }

    /// The session of a key that came over a link and is granted `a2a`: all its tasks, made when it first asks. A key not in
    /// `[host.delegate] a2a` has none, whatever else it may do on this host.
    fn remote_session(self: &Arc<Self>, peer: &str) -> Result<Arc<Session>, A2aError> {
        let denied = || A2aError::new(ErrorKind::PermissionDenied, "this key is not granted A2A");
        let key: PeerId = peer.parse().map_err(|_| denied())?;
        if !self.config.a2a.contains(&key) {
            return Err(denied());
        }
        if let Some(session) = self.session_of_peer(peer) {
            return Ok(session);
        }
        let conn = self.connect(ConnInfo {
            principal: Principal::Remote(key),
            entry: String::new(),
            roots: Vec::new(),
            depth: 0,
            child: false,
        });
        let session = self.make_session(&conn, PathBuf::new(), [0; 32], Some(peer.to_owned()));
        let mut state = lock(&self.state);
        if self.stopped() {
            return Err(A2aError::new(ErrorKind::Internal, "the host is stopping"));
        }
        // Two streams of one key may ask at once: the first session stands.
        if let Some(held) = state.sessions.get(peer) {
            return Ok(Arc::clone(held));
        }
        state.sessions.insert(peer.to_owned(), Arc::clone(&session));
        state.remote_conns.push(conn);
        Ok(session)
    }

    /// Takes the host's place for a task: one more of the session's and of the host's, or the limit it would pass.
    fn reserve(self: &Arc<Self>, session: &Arc<Session>) -> Result<Reservation, A2aError> {
        let mut state = lock(&self.state);
        if state.running >= self.config.max_running {
            return Err(limit(
                "max_running",
                format!(
                    "this host already runs {} tasks (max_running)",
                    self.config.max_running
                ),
            ));
        }
        // A task nested under a key's own counts as the key's: its principal is carried down to every level.
        let remote = session.is_a_keys();
        if remote && state.remote_running + 1 >= self.config.max_running {
            return Err(limit(
                "max_running",
                format!(
                    "tasks from other machines already take {} of this host's {} places (max_running keeps one for the person)",
                    state.remote_running, self.config.max_running
                ),
            ));
        }
        let narrowed = lock(&session.setup).running_limit();
        if let Some(narrowed) = narrowed
            && session.live.load(Ordering::SeqCst) >= narrowed
        {
            return Err(limit(
                "max_running",
                format!("this session is set to run {narrowed} tasks at once, and does"),
            ));
        }
        if session.live.load(Ordering::SeqCst) >= self.config.max_children {
            return Err(limit(
                "max_children",
                format!(
                    "this session already has {} tasks running (max_children)",
                    self.config.max_children
                ),
            ));
        }
        state.running += 1;
        state.remote_running += usize::from(remote);
        session.live.fetch_add(1, Ordering::SeqCst);
        Ok(Reservation {
            engine: Arc::clone(self),
            session: Arc::clone(session),
            remote,
            _hold: crate::activity::ledger().hold(crate::activity::kind::SESSION),
        })
    }

    /// A link of `peer` opened.
    fn link_up(&self, peer: &str) {
        *lock(&self.state).links.entry(peer.to_owned()).or_insert(0) += 1;
    }

    /// A link of `peer` ended. With no other left, the key's tasks are cancelled and its session dropped: nobody is left to read
    /// what they make or answer what they ask, whichever call started them and whether the link went or the key was unpaired.
    fn link_down(&self, peer: &str) {
        let session = {
            let mut state = lock(&self.state);
            let left = state.links.get_mut(peer).map_or(0, |count| {
                *count = count.saturating_sub(1);
                *count
            });
            if left > 0 {
                return;
            }
            state.links.remove(peer);
            let session = state.sessions.remove(peer);
            if let Some(session) = &session
                && let Some(conn) = session.conn()
            {
                state.remote_conns.retain(|held| !Arc::ptr_eq(held, &conn));
            }
            session
        };
        let Some(session) = session else { return };
        let tasks: Vec<String> = lock(&session.children).keys().cloned().collect();
        if tasks.is_empty() {
            return;
        }
        tracing::info!(
            key = peer,
            tasks = tasks.len(),
            "a key's link ended: its tasks are cancelled"
        );
        let peer = peer.to_owned();
        let spawned = std::thread::Builder::new()
            .name("canoa-delegate-orphans".to_owned())
            .spawn(move || {
                let who = Who::new(peer);
                std::thread::scope(|scope| {
                    for id in &tasks {
                        let (session, who) = (&session, &who);
                        scope.spawn(move || {
                            let _ = session.store.cancel(
                                &who.caller(),
                                &coqui_a2a::model::CancelTaskRequest {
                                    id: id.clone(),
                                    ..coqui_a2a::model::CancelTaskRequest::default()
                                },
                            );
                        });
                    }
                });
            });
        if let Err(error) = spawned {
            tracing::warn!("delegation: a key's tasks could not be cancelled: {error}");
        }
    }

    /// Ends the delegation: no bearer is valid after, and every task ends.
    pub(crate) fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        let sessions: Vec<Arc<Session>> = {
            let mut state = lock(&self.state);
            state.tokens.clear();
            state.remote_conns.clear();
            state.sessions.drain().map(|(_, session)| session).collect()
        };
        for session in sessions {
            session.stop_children();
        }
    }

    /// Ends the tasks of `session`, or only `only`, the way the person's Stop does.
    pub(crate) fn cancel_tasks(self: &Arc<Self>, session: &Arc<Session>, only: Option<&str>) {
        let Some(peer) = session.peer() else { return };
        let tasks: Vec<String> = lock(&session.children)
            .keys()
            .filter(|id| only.is_none_or(|only| only == id.as_str()))
            .cloned()
            .collect();
        if tasks.is_empty() {
            return;
        }
        let engine = Arc::clone(self);
        let spawned = std::thread::Builder::new()
            .name("canoa-delegate-stop".to_owned())
            .spawn(move || {
                let who = Who::new(peer);
                let (engine, who) = (&engine, &who);
                std::thread::scope(|scope| {
                    for id in &tasks {
                        scope.spawn(move || {
                            let request = coqui_a2a::model::CancelTaskRequest {
                                id: id.clone(),
                                ..coqui_a2a::model::CancelTaskRequest::default()
                            };
                            let _ = engine.a2a.call(
                                &who.caller(),
                                coqui_a2a::wire::Method::CancelTask,
                                serde_json::to_value(request).unwrap_or_default(),
                            );
                        });
                    }
                });
            });
        if let Err(error) = spawned {
            tracing::warn!("delegation: a stop could not start its thread: {error}");
        }
    }
}

fn limit(setting: &str, what: String) -> A2aError {
    A2aError::new(ErrorKind::InvalidRequest, what).with_metadata("limit", setting)
}

/// A place in the host's counts, given back when the task's process is gone.
pub(crate) struct Reservation {
    engine: Arc<Engine>,
    session: Arc<Session>,
    /// Whether it was counted among the tasks of keys from other machines.
    remote: bool,
    /// The task holds the host up while it runs.
    _hold: crate::activity::Hold,
}

impl Drop for Reservation {
    fn drop(&mut self) {
        let mut state = lock(&self.engine.state);
        state.running = state.running.saturating_sub(1);
        if self.remote {
            state.remote_running = state.remote_running.saturating_sub(1);
        }
        drop(state);
        self.session.live.fetch_sub(1, Ordering::SeqCst);
    }
}

/// One agent session that was given the tools.
pub(crate) struct Session {
    /// The key of a caller that came over a link, whose tasks these are; `None` for a session of this host's own.
    remote: Option<String>,
    conn: Weak<Conn>,
    conn_id: u64,
    pub(crate) cwd: PathBuf,
    digest: [u8; 32],
    id: Mutex<Option<String>>,
    modes: Mutex<Modes>,
    pub(crate) store: TaskStore,
    pub(crate) children: Mutex<HashMap<String, Arc<child::Child>>>,
    /// The tasks that ended, newest last, so their updates can still be asked for.
    pub(crate) ended: Mutex<VecDeque<Arc<child::Child>>>,
    live: AtomicUsize,
    /// Calls of the tool server this session's bearer has under way.
    pub(crate) calls: AtomicUsize,
    /// The person's own submissions, by the id their client gave each, to the task it made: a request sent again after a
    /// reconnect finds its task and makes none.
    pub(crate) submitted: Mutex<HashMap<String, String>>,
    /// Held while the person's own start is made, so one sent twice at once is made once.
    pub(crate) starting: Mutex<()>,
    /// What the person narrowed this session's delegation to.
    pub(crate) setup: Mutex<person::Setup>,
    /// The turns and touched files of the session, as far as the host saw them go by.
    pub(crate) record: Mutex<context::Record>,
    /// What the person was shown to hand over, by the id the preview gave it, oldest first: the task they start with that id is
    /// given exactly that.
    pub(crate) prepared: Mutex<Vec<(String, context::Bundle)>>,
    /// Set for a run's own session, which has no parent to follow and no person on a connection to ask.
    pub(crate) run: OnceLock<run::RunRule>,
    /// Set while the agent, which takes no system prompt, has yet to be told of the tools in a prompt.
    untold: AtomicBool,
}

impl Session {
    /// The rule of a run's own session; `None` for any other.
    pub(crate) fn run(&self) -> Option<&run::RunRule> {
        self.run.get()
    }

    /// The A2A caller of this session, once the agent has named it.
    pub(crate) fn peer(&self) -> Option<String> {
        if let Some(peer) = &self.remote {
            return Some(peer.clone());
        }
        lock(&self.id)
            .as_ref()
            .map(|id| format!("local:{}:{id}", self.conn_id))
    }

    /// Whether the session is a key's from another machine, or runs a task of one, at any depth.
    fn is_a_keys(&self) -> bool {
        self.is_remote()
            || self
                .conn()
                .is_some_and(|conn| matches!(conn.principal(), Principal::Remote(_)))
    }

    /// Whether its tasks are a key's that came over a link: nobody is at a client of this host to ask, so the key is.
    pub(crate) fn is_remote(&self) -> bool {
        self.remote.is_some()
    }

    pub(crate) fn session_id(&self) -> Option<String> {
        lock(&self.id).clone()
    }

    /// The mode the session is in as far as the host has seen it.
    pub(crate) fn mode(&self) -> Option<String> {
        lock(&self.modes).current.clone()
    }

    pub(crate) fn conn(&self) -> Option<Arc<Conn>> {
        self.conn.upgrade()
    }

    /// The updates a task's agent sent, oldest first, as the agent sent them; `None` when the session has no such task.
    fn history_of(&self, task: &str) -> Option<Vec<Value>> {
        let child = lock(&self.children).get(task).cloned().or_else(|| {
            lock(&self.ended)
                .iter()
                .find(|child| child.task == task)
                .cloned()
        })?;
        Some(
            child
                .history()
                .iter()
                // typed-boundary: free-form stored ACP session/update notifications passed through unread
                .filter_map(|update| serde_json::from_str(update).ok())
                .collect(),
        )
    }

    /// The member and attempt a role gave the task, as they stand now; `None` for a task that named its source or is not this session's.
    fn served_of(&self, task: &str) -> Option<Value> {
        self.child_of(task)?.served()
    }

    /// The overlays the agent of the task started without, each with why; none for a task that is not this session's.
    fn left_out_of(&self, task: &str) -> Vec<String> {
        self.child_of(task)
            .map(|child| child.left_out())
            .unwrap_or_default()
    }

    /// What was still running when the task's agent was left; none for a task that is not this session's.
    fn left_running_of(&self, task: &str) -> Vec<String> {
        self.child_of(task)
            .map(|child| child.left_running())
            .unwrap_or_default()
    }

    /// The task `task` of this session, running or among the last that ended.
    pub(crate) fn child_of(&self, task: &str) -> Option<Arc<child::Child>> {
        lock(&self.children).get(task).cloned().or_else(|| {
            lock(&self.ended)
                .iter()
                .find(|child| child.task == task)
                .cloned()
        })
    }

    /// Ends every task of the session now, with no grace.
    fn stop_children(&self) {
        let children: Vec<Arc<child::Child>> = lock(&self.children).values().cloned().collect();
        for child in children {
            child.stop_now();
        }
    }
}

/// A person's answer to a request the host asked for a task.
pub(crate) struct Waiting {
    answer: Mutex<Option<Value>>,
    ready: Condvar,
    arrival: Arc<child::Arrival>,
}

impl Waiting {
    pub(crate) fn new() -> Arc<Self> {
        Arc::new(Self {
            answer: Mutex::new(None),
            ready: Condvar::new(),
            arrival: child::Arrival::new(),
        })
    }

    /// Whether the agent has the answer given here.
    pub(crate) fn arrival(&self) -> Arc<child::Arrival> {
        Arc::clone(&self.arrival)
    }

    /// Hands over the answer and wakes whoever waits for it.
    pub(crate) fn give(&self, answer: Value) {
        *lock(&self.answer) = Some(answer);
        self.ready.notify_all();
    }

    /// The answer given and not yet taken, without waiting.
    pub(crate) fn take(&self) -> Option<Value> {
        lock(&self.answer).take()
    }

    /// The answer, or `None` when `stop` says to give up or `limit` passes first, on the run's clock (which a test build moves).
    pub(crate) fn wait(&self, stop: &dyn Fn() -> bool, limit: Duration) -> Option<Value> {
        let until = crate::run::clock::after(limit);
        let mut held = lock(&self.answer);
        loop {
            if let Some(answer) = held.take() {
                return Some(answer);
            }
            if stop() || crate::run::clock::passed(until) {
                return None;
            }
            held = self
                .ready
                .wait_timeout(held, Duration::from_millis(100))
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }
}

/// A request the host remembers until the agent answers it.
enum Pending {
    Initialize,
    Open {
        session: Option<Arc<Session>>,
        known: Option<String>,
    },
    Mode {
        session: String,
        mode: String,
    },
    Option {
        session: String,
        id: String,
        value: String,
    },
}

#[derive(Default)]
struct ConnState {
    /// The client asked for the delegation tools in `initialize`.
    asked: bool,
    /// The agent takes MCP servers over HTTP.
    http: bool,
    /// The agent takes MCP servers over stdio, which version 1 requires of every agent.
    stdio: bool,
    /// The ACP version the agent answered `initialize` in: it decides how a stdio server is written.
    version: u64,
    pending: HashMap<String, Pending>,
    sessions: Vec<Arc<Session>>,
    /// The name the agent gave itself in `initialize`, which says its harness.
    reported: Option<String>,
    /// The agent takes a system prompt with a new session.
    system_prompt: bool,
}

/// One client connection that may delegate: what it is, the sessions that hold a bearer, and the messages the host adds to its
/// stream (a task's permission request) and the answers it waits for.
pub(crate) struct Conn {
    id: u64,
    engine: Arc<Engine>,
    info: ConnInfo,
    state: Mutex<ConnState>,
    outbox: Mutex<VecDeque<Vec<u8>>>,
    answers: Mutex<HashMap<String, Arc<Waiting>>>,
    closed: AtomicBool,
    asked: AtomicU64,
    /// What the connection's profile suggests about delegation for the harness its agent reports.
    hints: Mutex<Option<Hints>>,
    /// The task tools a run's task gives its agent's sessions.
    task: Mutex<Option<TaskServer>>,
}

/// A profile's delegation suggestions, by the name an agent reports.
pub(crate) type Hints = Box<dyn Fn(Option<&str>) -> EffectiveDelegate + Send + Sync>;

impl Conn {
    /// Gives each session the connection's agent opens the task tools of a run's task.
    pub(crate) fn serve_task(&self, server: TaskServer) {
        *lock(&self.task) = Some(server);
    }

    /// Adds the task tools, when the connection is a run task's and its agent takes an MCP server, to a session request: over HTTP
    /// when the agent takes it, else through the stdio bridge. Whether the request was changed.
    fn give_task_tools(&self, value: &mut Value) -> bool {
        let Some(server) = lock(&self.task).clone() else {
            return false;
        };
        let state = lock(&self.state);
        let bridge = if state.http {
            None
        } else if state.stdio
            && let Some(bridge) = self.engine.bridge.get()
        {
            Some(bridge)
        } else {
            return false;
        };
        let name = task_tools::SERVER_NAME;
        let entry =
            crate::loopback::server_entry(name, &server.url, &server.token, bridge, state.version);
        drop(state);
        let Some(params) = value.get_mut("params").and_then(Value::as_object_mut) else {
            return false;
        };
        let servers = params
            .entry("mcpServers")
            .or_insert_with(|| Value::Array(Vec::new()));
        let Some(servers) = servers.as_array_mut() else {
            return false;
        };
        let named = Value::from(name);
        servers.retain(|each| each.get("name") != Some(&named));
        servers.push(entry);
        true
    }

    /// Gives the connection what its profile suggests about delegation: each session it opens starts with it.
    pub(crate) fn suggest_with(&self, hints: Hints) {
        *lock(&self.hints) = Some(hints);
    }

    fn suggest(&self, session: &Session, reported: Option<&str>) {
        if let Some(hints) = lock(&self.hints).as_ref() {
            lock(&session.setup).hint = hints(reported);
        }
    }
}

impl Engine {
    pub(crate) fn connect(self: &Arc<Self>, info: ConnInfo) -> Arc<Conn> {
        let asked = info.child;
        Arc::new(Conn {
            id: self.next.fetch_add(1, Ordering::SeqCst),
            engine: Arc::clone(self),
            info,
            state: Mutex::new(ConnState {
                asked,
                ..ConnState::default()
            }),
            outbox: Mutex::new(VecDeque::new()),
            answers: Mutex::new(HashMap::new()),
            closed: AtomicBool::new(false),
            asked: AtomicU64::new(0),
            hints: Mutex::new(None),
            task: Mutex::new(None),
        })
    }
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

impl Conn {
    /// The entry this connection is to.
    pub(crate) fn entry(&self) -> &str {
        &self.info.entry
    }

    pub(crate) fn principal(&self) -> &Principal {
        &self.info.principal
    }

    pub(crate) fn roots(&self) -> &[PathBuf] {
        &self.info.roots
    }

    pub(crate) fn depth(&self) -> usize {
        self.info.depth
    }

    pub(crate) fn is_closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst) || self.engine.stopped()
    }

    /// Reads the client's `initialize` before the scope removes its `_meta`.
    pub(crate) fn peek(&self, message: &[u8]) {
        if !contains(message, b"initialize") || !contains(message, META.as_bytes()) {
            return;
        }
        let Ok(peek) = serde_json::from_slice::<InitializePeek>(message) else {
            return;
        };
        if peek.method.as_deref() == Some("initialize") {
            let asked = peek
                .params
                .and_then(|params| params.meta)
                .and_then(|meta| meta.get(META).and_then(Value::as_bool))
                == Some(true);
            lock(&self.state).asked = asked;
        }
    }

    /// How a session opened now is given the tools, or `None` when it is given none: over HTTP when the agent takes it, else
    /// through the stdio bridge.
    fn offering(&self, state: &ConnState) -> Option<Way> {
        let ready = state.asked
            && self.info.depth < self.engine.config.max_depth
            && self.engine.config.enabled
            && self.engine.url.get().is_some()
            && self.engine.host().is_some()
            && !self.is_closed();
        if !ready {
            None
        } else if state.http {
            Some(Way::Http)
        } else if state.stdio && self.engine.bridge.get().is_some() {
            Some(Way::Stdio)
        } else {
            None
        }
    }

    /// Tells the client something about a task, when it asked for the delegation and a person is there to read it. An `update`
    /// is dropped when too many wait: the client can ask for them again.
    pub(crate) fn notify(&self, params: Value, update: bool) {
        if self.info.child || !lock(&self.state).asked || self.is_closed() {
            return;
        }
        let mut outbox = lock(&self.outbox);
        if update && outbox.len() >= MAX_QUEUED_UPDATES {
            return;
        }
        let message = RpcNotification {
            jsonrpc: "2.0",
            method: DELEGATE_EVENT,
            params,
        };
        if let Ok(bytes) = serde_json::to_vec(&message) {
            outbox.push_back(bytes);
        }
    }

    /// Answers the client's `history` and `stop`; a notification gets no answer.
    fn client_request(self: &Arc<Self>, method: &str, id: Option<Value>, params: &Value) {
        let asked =
            serde_json::from_value::<ClientRequestParams>(params.clone()).unwrap_or_default();
        let session = asked.session_id.as_deref().and_then(|id| self.session(id));
        let task = asked.task_id.as_ref().and_then(Value::as_str);
        // A task id that is not text names no task, and must not read as "all of them".
        let named = asked.task_id.as_ref().is_some_and(|id| !id.is_null());
        let answer = match (method, session) {
            (_, None) => Err("no such session"),
            (DELEGATE_STOP, Some(_)) if named && task.is_none() => Err("taskId must be text"),
            (DELEGATE_STOP, Some(session))
                if task.is_some_and(|task| session.history_of(task).is_none()) =>
            {
                Err("no such task")
            }
            (DELEGATE_STOP, Some(session)) => {
                self.engine.cancel_tasks(&session, task);
                Ok(ClientReply::Empty(Empty {}))
            }
            (_, Some(session)) => match task.and_then(|task| {
                session
                    .history_of(task)
                    .map(|updates| (task.to_owned(), updates))
            }) {
                Some((task_id, updates)) => {
                    Ok(ClientReply::History(HistoryReply { task_id, updates }))
                }
                None => Err("no such task"),
            },
        };
        let Some(id) = id else { return };
        let bytes = match answer {
            Ok(result) => serde_json::to_vec(&RpcOk {
                jsonrpc: "2.0",
                id,
                result,
            }),
            Err(why) => serde_json::to_vec(&RpcErr {
                jsonrpc: "2.0",
                id,
                error: RpcError {
                    code: -32602,
                    message: why,
                },
            }),
        };
        if let Ok(bytes) = bytes {
            lock(&self.outbox).push_back(bytes);
        }
    }

    /// Answers the person's own `start`, `targets` and `setup` on a thread of their own: a start may ask the agent's provider
    /// what it offers, which takes a while, and the relay must go on meanwhile.
    fn person_request(self: &Arc<Self>, method: String, id: Option<Value>, params: Value) {
        let conn = Arc::clone(self);
        let work = move || {
            let session = serde_json::from_value::<SessionOnly>(params.clone())
                .ok()
                .and_then(|asked| asked.session_id)
                .and_then(|id| conn.session(&id));
            let answer = match session {
                None => Err("no such session".to_owned()),
                Some(session) => match method.as_str() {
                    DELEGATE_START => person::start(&conn.engine, &session, &params),
                    DELEGATE_TARGETS => person::targets(&conn.engine, &session, &params),
                    DELEGATE_CONTEXT => person::context(&conn.engine, &session, &params),
                    _ => person::setup(&session, &params),
                },
            };
            let Some(id) = id else { return };
            let bytes = match answer {
                Ok(result) => serde_json::to_vec(&RpcOk {
                    jsonrpc: "2.0",
                    id,
                    result,
                }),
                Err(why) => serde_json::to_vec(&RpcErr {
                    jsonrpc: "2.0",
                    id,
                    error: RpcError {
                        code: -32602,
                        message: &why,
                    },
                }),
            };
            if let Ok(bytes) = bytes {
                lock(&conn.outbox).push_back(bytes);
            }
        };
        if let Err(error) = std::thread::Builder::new()
            .name("canoa-delegate-person".to_owned())
            .spawn(work)
        {
            tracing::warn!(
                "delegation: a request of the person's could not start its thread: {error}"
            );
        }
    }

    /// What the host adds to the stream to the client.
    pub(crate) fn drain(&self) -> Vec<Vec<u8>> {
        lock(&self.outbox).drain(..).collect()
    }

    /// A message from the client, as the scope passed it. `None` when it was an answer to the host's own question.
    // typed-boundary: free-form ACP JSON-RPC messages from the client inspected and passed through
    pub(crate) fn client_said(self: &Arc<Self>, message: Vec<u8>) -> Option<Vec<u8>> {
        let waiting = !lock(&self.answers).is_empty();
        if !(waiting
            || contains(&message, b"session/")
            || contains(&message, b"initialize")
            || contains(&message, b"_canoa/delegate"))
        {
            return Some(message);
        }
        let Ok(mut value) = serde_json::from_slice::<Value>(&message) else {
            return Some(message);
        };
        let id = value.get("id").map(Value::to_string);
        let Some(method) = value
            .get("method")
            .and_then(Value::as_str)
            .map(str::to_owned)
        else {
            if let Some(id) = value.get("id").and_then(Value::as_str)
                && self.answer(id, &value)
            {
                return None;
            }
            return Some(message);
        };
        match (method.as_str(), id) {
            ("initialize", Some(id)) => self.remember(id, Pending::Initialize),
            ("session/new" | "session/load" | "session/resume", Some(id)) => {
                let given = self.give_task_tools(&mut value);
                if self.open(&mut value, &method, id) || given {
                    return serde_json::to_vec(&value).ok().or(Some(message));
                }
            }
            ("session/set_mode", Some(id)) => {
                let params = &value["params"];
                if let (Some(session), Some(mode)) =
                    (params["sessionId"].as_str(), params["modeId"].as_str())
                {
                    let pending = Pending::Mode {
                        session: session.to_owned(),
                        mode: mode.to_owned(),
                    };
                    self.remember(id, pending);
                }
            }
            ("session/set_config_option", Some(id)) => {
                let params = &value["params"];
                if let (Some(session), Some(option), Some(chosen)) = (
                    params["sessionId"].as_str(),
                    params["configId"].as_str(),
                    params["value"].as_str(),
                ) {
                    let pending = Pending::Option {
                        session: session.to_owned(),
                        id: option.to_owned(),
                        value: chosen.to_owned(),
                    };
                    self.remember(id, pending);
                }
            }
            ("session/prompt", _) => {
                if let Some(session) = value
                    .pointer("/params/sessionId")
                    .and_then(Value::as_str)
                    .and_then(|id| self.session(id))
                {
                    let said = context::prompt_text(&value["params"]);
                    lock(&session.record).person(&said);
                    if tools::tell(&session, &said, &mut value) {
                        return serde_json::to_vec(&value).ok().or(Some(message));
                    }
                }
            }
            ("session/cancel", _) => {
                if let Some(id) = value.pointer("/params/sessionId").and_then(Value::as_str)
                    && let Some(session) = self.session(id)
                {
                    self.engine.cancel_tasks(&session, None);
                }
            }
            (DELEGATE_STOP | DELEGATE_HISTORY, request) => {
                let id = request.map(|_| value["id"].clone());
                self.client_request(&method, id, &value["params"]);
                return None;
            }
            (DELEGATE_START | DELEGATE_TARGETS | DELEGATE_SETUP | DELEGATE_CONTEXT, request) => {
                let id = request.map(|_| value["id"].clone());
                self.person_request(method, id, value["params"].take());
                return None;
            }
            _ => {}
        }
        Some(message)
    }

    fn remember(&self, id: String, pending: Pending) {
        let mut state = lock(&self.state);
        if state.pending.len() < MAX_PENDING {
            state.pending.insert(id, pending);
        }
    }

    fn session(&self, id: &str) -> Option<Arc<Session>> {
        lock(&self.state)
            .sessions
            .iter()
            .find(|session| session.session_id().as_deref() == Some(id))
            .cloned()
    }

    /// Adds the host's MCP server, with a bearer of its own, to a session request. Whether the request was changed.
    fn open(self: &Arc<Self>, value: &mut Value, method: &str, id: String) -> bool {
        let known = (method != "session/new")
            .then(|| value.pointer("/params/sessionId").and_then(Value::as_str))
            .flatten()
            .map(str::to_owned);
        let cwd = value
            .pointer("/params/cwd")
            .and_then(Value::as_str)
            .map(PathBuf::from);
        let mut state = lock(&self.state);
        let way = self
            .offering(&state)
            .filter(|_| state.sessions.len() < MAX_SESSIONS);
        let (Some(cwd), Some(way)) = (cwd, way) else {
            if state.pending.len() < MAX_PENDING {
                state.pending.insert(
                    id,
                    Pending::Open {
                        session: None,
                        known,
                    },
                );
            }
            return false;
        };
        let Some(url) = self.engine.url.get() else {
            return false;
        };
        let Some((token, digest)) = crate::loopback::mint_bearer() else {
            return false;
        };
        let session = self.engine.new_session(self, cwd, digest);
        self.suggest(&session, state.reported.as_deref());
        tracing::debug!(
            entry = self.info.entry,
            "a session was given the delegation tools"
        );
        let bridge = match way {
            Way::Stdio => self.engine.bridge.get(),
            Way::Http => None,
        };
        let entry = crate::loopback::server_entry(SERVER_NAME, url, &token, bridge, state.version);
        let Some(params) = value.get_mut("params").and_then(Value::as_object_mut) else {
            return false;
        };
        let servers = params
            .entry("mcpServers")
            .or_insert_with(|| Value::Array(Vec::new()));
        let Some(servers) = servers.as_array_mut() else {
            return false;
        };
        // typed-boundary: free-form ACP mcpServers array passed through with the delegation server added
        servers.retain(|server| server.get("name").and_then(Value::as_str) != Some(SERVER_NAME));
        servers.push(entry);
        // An agent the host leaves every server out of has no tools to be told of.
        let harness = crate::profile::hosted::harness_identity(None, &self.info.entry);
        if self.engine.config.guidance && !crate::vendors::takes_no_mcp(harness) {
            if state.system_prompt {
                crate::profile::hosted::add_system_text(params, &tools::guidance(), usize::MAX);
            } else {
                session.untold.store(true, Ordering::SeqCst);
            }
        }
        state.sessions.push(Arc::clone(&session));
        if state.pending.len() < MAX_PENDING {
            state.pending.insert(
                id,
                Pending::Open {
                    session: Some(Arc::clone(&session)),
                    known: known.clone(),
                },
            );
        }
        drop(state);
        if let Some(known) = known {
            self.engine.bind(&session, &known);
        }
        true
    }

    /// Keeps what an update of the agent says for the context a task may be handed.
    fn record_update(&self, params: &Value) {
        let Some(session) = params
            .get("sessionId")
            .and_then(Value::as_str)
            .and_then(|id| self.session(id))
        else {
            return;
        };
        context::note_update(&mut lock(&session.record), &session.cwd, params);
    }

    /// A message from the agent, before it goes to the client.
    // typed-boundary: free-form ACP JSON-RPC messages from the agent inspected in pass-through
    pub(crate) fn agent_said(&self, message: &[u8]) {
        let marked =
            contains(message, b"current_mode_update") || contains(message, b"config_option_update");
        let recorded = contains(message, b"agent_message_chunk") || contains(message, b"tool_call");
        if !marked && !recorded && lock(&self.state).pending.is_empty() {
            return;
        }
        let Ok(value) = serde_json::from_slice::<Value>(message) else {
            return;
        };
        if value.get("method").is_some() {
            if marked {
                self.mode_notice(&value);
            }
            if recorded && value.get("method").and_then(Value::as_str) == Some("session/update") {
                self.record_update(&value["params"]);
            }
            return;
        }
        let Some(id) = value.get("id").map(Value::to_string) else {
            return;
        };
        let pending = lock(&self.state).pending.remove(&id);
        let ok = value.get("result").filter(|_| value.get("error").is_none());
        match (pending, ok) {
            (Some(Pending::Initialize), Some(result)) => {
                let takes = task_tools::Takes::of(result);
                let mut state = lock(&self.state);
                state.version = takes.version;
                state.reported = result
                    .pointer("/agentInfo/name")
                    .or_else(|| result.pointer("/info/name"))
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                state.http = takes.http;
                state.stdio = takes.stdio;
                state.system_prompt =
                    crate::profile::hosted::takes_system_prompt(result, &self.info.entry);
            }
            (
                Some(Pending::Open {
                    session: Some(session),
                    known,
                }),
                Some(result),
            ) => {
                let named = known.or_else(|| {
                    result
                        .get("sessionId")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                });
                *lock(&session.modes) = privilege::modes_of(result);
                match named {
                    Some(named) => self.engine.bind(&session, &named),
                    None => self.revoke(&session),
                }
            }
            (
                Some(Pending::Open {
                    session: Some(session),
                    ..
                }),
                None,
            ) => self.revoke(&session),
            (Some(Pending::Mode { session, mode }), Some(_)) => {
                if let Some(session) = self.session(&session) {
                    lock(&session.modes).current = Some(mode);
                }
            }
            (
                Some(Pending::Option {
                    session,
                    id,
                    value: chosen,
                }),
                Some(result),
            ) => {
                if let Some(session) = self.session(&session) {
                    let mut modes = lock(&session.modes);
                    if result.get("configOptions").is_some() {
                        let fresh = privilege::modes_of(result);
                        if fresh.option.is_some() {
                            modes.current = fresh.current;
                        }
                    } else if modes.option.as_deref() == Some(id.as_str()) {
                        modes.current = Some(chosen);
                    }
                }
            }
            _ => {}
        }
    }

    // typed-boundary: free-form ACP session/update mode notifications inspected in pass-through
    fn mode_notice(&self, value: &Value) {
        let Some(id) = value.pointer("/params/sessionId").and_then(Value::as_str) else {
            return;
        };
        let Some(session) = self.session(id) else {
            return;
        };
        let update = &value["params"]["update"];
        let mut modes = lock(&session.modes);
        match update.get("sessionUpdate").and_then(Value::as_str) {
            Some("current_mode_update") => {
                if let Some(mode) = update.get("currentModeId").and_then(Value::as_str) {
                    modes.current = Some(mode.to_owned());
                }
            }
            Some("config_option_update") => {
                let wrapped = serde_json::to_value(ConfigOptionsWrap {
                    config_options: &update["configOptions"],
                })
                .unwrap_or_default();
                let fresh = privilege::modes_of(&wrapped);
                if fresh.option.is_some() && fresh.current.is_some() {
                    modes.current = fresh.current;
                }
            }
            _ => {}
        }
    }

    fn revoke(&self, session: &Arc<Session>) {
        self.engine.revoke(session);
        lock(&self.state)
            .sessions
            .retain(|held| !Arc::ptr_eq(held, session));
    }

    /// Asks the person, on this connection, a question a task's agent asked: `params` as the task's agent sent them, moved to the
    /// parent's session and the task's tool call id, with `_meta` naming the task beside what it held. The person's answer, or
    /// `None` when `stop` says to give up or the connection ends first.
    pub(crate) fn ask(
        &self,
        session: &str,
        task: &Value,
        mut params: Value,
        stop: &dyn Fn() -> bool,
    ) -> Option<Value> {
        let number = self.asked.fetch_add(1, Ordering::SeqCst) + 1;
        let mut nonce = [0_u8; 8];
        let _ = getrandom::fill(&mut nonce);
        let hex: String = data_encoding::HEXLOWER.encode(&nonce);
        let request_id = format!("canoa-delegate-{number}-{hex}");
        let object = params.as_object_mut()?;
        object.insert("sessionId".to_owned(), Value::String(session.to_owned()));
        // Version 1 puts the call at `toolCall`, version 2 under `subject`. The task's id keeps its calls apart from the
        // session's own.
        let call = if object.contains_key("toolCall") {
            object.get_mut("toolCall")
        } else {
            object
                .get_mut("subject")
                .and_then(|subject| subject.get_mut("toolCall"))
        };
        if let Some(call) = call.and_then(Value::as_object_mut) {
            let original = call
                .get("toolCallId")
                .and_then(Value::as_str)
                .unwrap_or("call")
                .to_owned();
            let task_id = serde_json::from_value::<TaskIdOnly>(task.clone())
                .ok()
                .and_then(|task| task.task_id)
                .unwrap_or_default();
            call.insert(
                "toolCallId".to_owned(),
                Value::String(format!("{task_id}:{original}")),
            );
        }
        let mut meta = match object.remove("_meta") {
            Some(Value::Object(meta)) => meta,
            _ => serde_json::Map::new(),
        };
        meta.insert(META.to_owned(), task.clone());
        object.insert("_meta".to_owned(), Value::Object(meta));
        let request = PermissionRequest {
            jsonrpc: "2.0",
            id: &request_id,
            method: "session/request_permission",
            params,
        };
        let waiting = Waiting::new();
        lock(&self.answers).insert(request_id.clone(), Arc::clone(&waiting));
        if self.is_closed() {
            lock(&self.answers).remove(&request_id);
            return None;
        }
        lock(&self.outbox).push_back(serde_json::to_vec(&request).ok()?);
        let mut held = lock(&waiting.answer);
        let answer = loop {
            if let Some(answer) = held.take() {
                break Some(answer);
            }
            if stop() || self.is_closed() {
                break None;
            }
            held = waiting
                .ready
                .wait_timeout(held, Duration::from_millis(100))
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        };
        drop(held);
        lock(&self.answers).remove(&request_id);
        answer
    }

    /// The client's answer to one of the host's questions, if `id` is one. Whether it was.
    fn answer(&self, id: &str, value: &Value) -> bool {
        let Some(waiting) = lock(&self.answers).get(id).cloned() else {
            return false;
        };
        let result = value.get("result").filter(|_| value.get("error").is_none());
        waiting.give(result.cloned().unwrap_or(Value::Null));
        true
    }

    /// Ends the connection's part: no bearer of it is valid after, and every task of its sessions ends.
    pub(crate) fn close(&self) {
        if self.closed.swap(true, Ordering::SeqCst) {
            return;
        }
        let sessions: Vec<Arc<Session>> = core::mem::take(&mut lock(&self.state).sessions);
        for session in sessions {
            self.engine.revoke(&session);
            session.stop_children();
        }
        for waiting in lock(&self.answers).values() {
            waiting.ready.notify_all();
        }
    }
}

impl Engine {
    fn new_session(&self, conn: &Arc<Conn>, cwd: PathBuf, digest: [u8; 32]) -> Arc<Session> {
        let session = self.make_session(conn, cwd, digest, None);
        lock(&self.state)
            .tokens
            .insert(digest, Arc::clone(&session));
        session
    }

    fn make_session(
        &self,
        conn: &Arc<Conn>,
        cwd: PathBuf,
        digest: [u8; 32],
        remote: Option<String>,
    ) -> Arc<Session> {
        let per_session = self.config.max_children.saturating_mul(4).max(1);
        Arc::new_cyclic(|weak: &Weak<Session>| {
            let hook = weak.clone();
            Session {
                remote,
                conn: Arc::downgrade(conn),
                conn_id: conn.id,
                cwd,
                digest,
                id: Mutex::new(None),
                modes: Mutex::new(Modes::default()),
                store: TaskStore::builder()
                    .max_tasks(per_session)
                    .max_tasks_per_owner(per_session)
                    // A byte of text is at most six of JSON (`\u00XX`).
                    .max_history_bytes(
                        self.config
                            .task_bytes
                            .saturating_mul(6)
                            .saturating_add(4096),
                    )
                    .max_artifact_bytes(
                        self.config
                            .history_bytes
                            .saturating_mul(6)
                            .saturating_add(4096),
                    )
                    .cancel_hook(move |task| match hook.upgrade() {
                        Some(session) => child::cancel(&session, &task.id),
                        None => Ok(()),
                    })
                    .build(),
                children: Mutex::new(HashMap::new()),
                ended: Mutex::new(VecDeque::new()),
                live: AtomicUsize::new(0),
                calls: AtomicUsize::new(0),
                submitted: Mutex::new(HashMap::new()),
                starting: Mutex::new(()),
                setup: Mutex::new(person::Setup::default()),
                record: Mutex::new(context::Record::default()),
                prepared: Mutex::new(Vec::new()),
                run: OnceLock::new(),
                untold: AtomicBool::new(false),
            }
        })
    }

    /// Names a session, which is what makes its bearer able to delegate.
    fn bind(&self, session: &Arc<Session>, id: &str) {
        *lock(&session.id) = Some(id.to_owned());
        if let Some(peer) = session.peer() {
            let mut state = lock(&self.state);
            if state.tokens.contains_key(&session.digest)
                && let Some(old) = state.sessions.insert(peer, Arc::clone(session))
                && !Arc::ptr_eq(&old, session)
            {
                // A session opened again under the same id takes the place of the one before it.
                state.tokens.remove(&old.digest);
                drop(state);
                old.stop_children();
            }
        }
    }

    fn revoke(&self, session: &Arc<Session>) {
        let mut state = lock(&self.state);
        state.tokens.remove(&session.digest);
        if let Some(peer) = session.peer()
            && state
                .sessions
                .get(&peer)
                .is_some_and(|held| Arc::ptr_eq(held, session))
        {
            state.sessions.remove(&peer);
        }
    }
}

/// The delegation of a running host: the engine, and the loopback server that gives agents its tools.
pub(crate) struct Delegation {
    engine: Arc<Engine>,
    server: Mutex<Option<server::Listener>>,
}

impl Delegation {
    /// Starts the tool server for `config`; `None` when delegation is off or its server could not listen.
    pub(crate) fn start(config: &DelegateConfig, bridge: BridgeCommand) -> Option<Self> {
        if !config.enabled {
            tracing::info!("non-default: host.delegate.enabled is false, default true");
            return None;
        }
        let defaults = DelegateConfig::default();
        for (setting, value, default) in [
            ("max_children", config.max_children, defaults.max_children),
            ("max_running", config.max_running, defaults.max_running),
            ("max_depth", config.max_depth, defaults.max_depth),
            ("task_bytes", config.task_bytes, defaults.task_bytes),
            ("result_bytes", config.result_bytes, defaults.result_bytes),
            (
                "history_bytes",
                config.history_bytes,
                defaults.history_bytes,
            ),
            (
                "context_bytes",
                config.context_bytes,
                defaults.context_bytes,
            ),
        ] {
            if value != default {
                tracing::info!(
                    "non-default: host.delegate.{setting} is {value}, default {default}"
                );
            }
        }
        for (setting, value, default) in [
            ("wait_seconds", config.wait_seconds, defaults.wait_seconds),
            ("dial_seconds", config.dial_seconds, defaults.dial_seconds),
            (
                "background_ask_seconds",
                config.background_ask_seconds,
                defaults.background_ask_seconds,
            ),
        ] {
            if value != default {
                tracing::info!(
                    "non-default: host.delegate.{setting} is {value}, default {default}"
                );
            }
        }
        if !config.guidance {
            tracing::info!("non-default: host.delegate.guidance is false, default true");
        }
        if let Some(sources) = &config.sources {
            tracing::info!(
                "non-default: host.delegate.sources is {}, default every source a connection may use",
                sources.join(", ")
            );
        }
        if !config.a2a.is_empty() {
            tracing::info!(
                "non-default: host.delegate.a2a grants A2A to {} key(s), default none",
                config.a2a.len()
            );
        }
        let engine = Engine::new(config.clone());
        let _ = engine.bridge.set(bridge);
        match server::Listener::start(&engine) {
            Ok(listener) => {
                let url = format!("http://127.0.0.1:{}/mcp", listener.addr().port());
                let _ = engine.url.set(url);
                Some(Self {
                    engine,
                    server: Mutex::new(Some(listener)),
                })
            }
            Err(error) => {
                tracing::warn!("delegation is off: its tool server could not listen: {error}");
                None
            }
        }
    }

    /// A run's own session, working in `folder`: see [`run::RunSeat`].
    pub(crate) fn run_seat(
        &self,
        id: &str,
        folder: PathBuf,
        depth: usize,
        rule: run::RunRule,
    ) -> Arc<run::RunSeat> {
        self.engine.run_seat(id, folder, depth, rule)
    }

    /// Gives the delegation the host its tasks run on.
    pub(crate) fn attach(&self, host: Arc<dyn Host>) {
        let _ = self.engine.host.set(host);
    }

    /// Serves a link of streams a key proved, from its first message (`first`) to its end: `a2a/1` to a key `[host.delegate]
    /// a2a` lists, and nothing to any other, however it is paired. Every stream is opened against that list, and again while
    /// it runs. The list is the configuration read when the host started, so a key is added or taken off with a restart.
    pub(crate) fn serve_link<C: coqui_transport::Channel>(
        &self,
        channel: &C,
        first: Vec<u8>,
        peer: &str,
        max_message: usize,
    ) {
        self.engine.link_up(peer);
        let services = self.engine.a2a.clone().serving(Services::default());
        let grants = Grants(
            self.engine
                .config
                .a2a
                .iter()
                .map(ToString::to_string)
                .collect(),
        );
        let mut options = Options::default();
        options.limits.max_message = max_message;
        options.limits.heartbeat = Some(Heartbeat::new(Duration::from_secs(15), 3));
        let host = LinkHost {
            store: &grants,
            services: &services,
            events: &NoEvents,
        };
        link::serve(channel, Side::Answered, options, Some(first), peer, &host);
        self.engine.link_down(peer);
    }

    /// A connection that may delegate.
    pub(crate) fn connection(&self, info: ConnInfo) -> Arc<Conn> {
        self.engine.connect(info)
    }

    /// Stops the tool server, revokes every bearer and ends every task.
    pub(crate) fn stop(&self) {
        self.engine.stop();
        lock(&self.server).take();
    }
}

impl Drop for Delegation {
    fn drop(&mut self) {
        self.stop();
    }
}

/// The keys granted `a2a/1`, as the link asks for them: read from the configuration, which nothing at run time writes.
struct Grants(Vec<String>);

impl PeerStore for Grants {
    fn get(&self, peer: &str) -> Result<Option<PeerRecord>, cabuya::Error> {
        Ok(self
            .0
            .iter()
            .any(|granted| granted == peer)
            .then(|| PeerRecord::new(peer).granting(coqui_a2a::PROTOCOL)))
    }

    fn put(&self, _record: &PeerRecord) -> Result<(), cabuya::Error> {
        Err(cabuya::Error::Identity(format!(
            "the grants are {CONFIG_FILE}'s"
        )))
    }

    fn remove(&self, _peer: &str) -> Result<(), cabuya::Error> {
        Err(cabuya::Error::Identity(format!(
            "the grants are {CONFIG_FILE}'s"
        )))
    }
}

#[derive(Deserialize)]
struct InitializePeek {
    method: Option<String>,
    params: Option<InitializePeekParams>,
}

#[derive(Deserialize)]
struct InitializePeekParams {
    #[serde(rename = "_meta")]
    meta: Option<std::collections::BTreeMap<String, Value>>,
}

#[derive(Default, Deserialize)]
struct ClientRequestParams {
    #[serde(default, rename = "sessionId")]
    session_id: Option<String>,
    #[serde(default, rename = "taskId")]
    task_id: Option<Value>,
}

#[derive(Default, Deserialize)]
struct SessionOnly {
    #[serde(default, rename = "sessionId")]
    session_id: Option<String>,
}

#[derive(Default, Deserialize)]
struct TaskIdOnly {
    #[serde(default, rename = "taskId")]
    task_id: Option<String>,
}

#[derive(Serialize)]
struct Empty {}

#[derive(Serialize)]
struct HistoryReply {
    #[serde(rename = "taskId")]
    task_id: String,
    updates: Vec<Value>,
}

#[derive(Serialize)]
#[serde(untagged)]
enum ClientReply {
    Empty(Empty),
    History(HistoryReply),
}

#[derive(Serialize)]
struct RpcNotification {
    jsonrpc: &'static str,
    method: &'static str,
    params: Value,
}

#[derive(Serialize)]
struct RpcOk<T> {
    jsonrpc: &'static str,
    id: Value,
    result: T,
}

#[derive(Serialize)]
struct RpcErr<'a> {
    jsonrpc: &'static str,
    id: Value,
    error: RpcError<'a>,
}

#[derive(Serialize)]
struct RpcError<'a> {
    code: i32,
    message: &'a str,
}

#[derive(Serialize)]
struct ConfigOptionsWrap<'a> {
    #[serde(rename = "configOptions")]
    config_options: &'a Value,
}

#[derive(Serialize)]
struct PermissionRequest<'a> {
    jsonrpc: &'static str,
    id: &'a str,
    method: &'static str,
    params: Value,
}

#[cfg(test)]
mod tests;
