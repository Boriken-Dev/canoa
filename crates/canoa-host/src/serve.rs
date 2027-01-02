//! Each entry on a loopback WebSocket of its own: a peer proves a key the trust store accepts, then every message is sealed
//! in the session the proof ended in, and a fresh agent process serves that connection until either side ends.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::{String, ToString};
use alloc::sync::{Arc, Weak};
use alloc::vec::Vec;
use canoa::brand::CONFIG_FILE;
use core::fmt;
use core::sync::atomic::{AtomicBool, Ordering};
use core::time::Duration;
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError, mpsc};
use std::thread;
use std::time::Instant;

use cabuya::auth::{Method, Proof};
use canoa::{Capability, ClientId, Registry, ServiceId};
use coqui_acp_bridge::agent::Agent as BridgeAgent;
use coqui_peer_webcrypto::{PeerId, TrustStore};
use coqui_transport_web::websocket;
use door::Door;
use indexmap::IndexMap;
pub use limit::MAX_MESSAGE_META;

use crate::child::Running;
use crate::client_tools;
use crate::config::{Config, Entry, EntryKind, Layers};
use crate::control;
use crate::delegate::Delegation;
use crate::environments;
use crate::history;
use crate::inproc::InProcess;
use crate::kind;
use crate::pipe;
use crate::profile::hosted::{self, Offer};
use crate::provider::HostLine;
use crate::scope::Scope;
use crate::secrets;
use crate::store::mcp as store_mcp;
use crate::transport;
use crate::usage_splice::Starter;
use crate::worktree::Worktrees;

mod accounts;
mod admission;
mod bind;
pub(crate) use bind::with_page_control;
mod caller;
mod closing;
mod connection;
mod door;
mod kept;
mod limit;
pub(crate) mod linked;
mod live_harness;
mod options;
mod sessions;
mod warm;
mod watch;

#[cfg(test)]
mod tests;

pub(crate) use accounts::{
    builtin_provider_settings, entry_accounts, harness_settings, keeps_key_in_environment,
    offered_accounts, other_accounts, unfit_accounts,
};
pub(crate) use admission::{Admission, NotAdmitted};
pub use admission::{Local, LocalError};
use closing::Closing;
pub(crate) use connection::{Reach, plain_listener};
use connection::{
    ThroughDoor, accept_loop, accept_pipe_loop, accept_transport_loop, connection,
    stage_session_bound,
};
pub(crate) use live_harness::LiveHarness;
pub(crate) use options::{Entered, Gate};
pub use options::{Listening, ServeError, ServeOptions};

/// Messages one connection to an agent may send before its `initialize`: worktree requests, and those answered with an error.
const MAX_BEFORE_INITIALIZE: usize = 16;

/// Connections at once that have not proven a key, across every entry; past it a new one is dropped.
pub const MAX_UNPROVEN: usize = 64;
/// How long a peer has to prove its key.
pub const PROOF_LIMIT: Duration = Duration::from_secs(15);
/// How long a proven peer has to send its first message.
pub const FIRST_MESSAGE: Duration = Duration::from_secs(60);
/// Messages an unproven peer may have queued.
const UNPROVEN_PENDING: usize = 8;
/// How often a listener looks up to see whether [`Stopper::stop`] was called.
const STOP_POLL: Duration = Duration::from_millis(100);
pub use crate::child::{OUTPUT_LIMIT, START_LIMIT};
/// What a peer is granted on an entry, in [`Registry`] terms.
pub const ACP_CAPABILITY: &str = "acp/1";

/// What serves one connection of an agent entry: a harness as it follows canoa.cfg, or with [`Agent::now`] as it is now.
#[derive(Debug)]
enum Agent<H = Arc<LiveHarness>> {
    /// A program of its own on its standard streams.
    Program {
        program: OsString,
        args: Vec<OsString>,
        /// The command as the entry names it when that is a bare name, which an environment that is another computer looks
        /// up for itself instead of taking the file this computer found.
        named: Option<OsString>,
    },
    /// An `acp_harness` provider, in this process.
    Harness(H),
}

impl Agent {
    /// What a connection that starts now runs on; it keeps this for as long as it lasts.
    fn now(&self) -> Agent<Arc<kind::Harness>> {
        match self {
            Self::Program {
                program,
                args,
                named,
            } => Agent::Program {
                program: program.clone(),
                args: args.clone(),
                named: named.clone(),
            },
            Self::Harness(live) => Agent::Harness(live.now()),
        }
    }
}

/// What runs for one entry's connections.
#[derive(Debug)]
#[allow(
    clippy::large_enum_variant,
    reason = "one is held for each entry of canoa.cfg, a handful in a host, and never moved"
)]
enum Run {
    Agent {
        agent: Agent,
        scope: Scope,
        /// The profiles a client may choose among; `None` starts the program bare.
        offer: Option<Arc<Offer>>,
        /// Reads the offer again from canoa.cfg each time a connection starts; only the host's own sources have one.
        refresh: Option<Box<Refresh>>,
        worktrees: Worktrees,
    },
    Provider {
        program: OsString,
        args: Vec<OsString>,
        line: HostLine,
    },
    /// The control channel, for the keys `[host.control]` grants.
    Control {
        grants: IndexMap<PeerId, BTreeSet<control::Grant>>,
        /// Every paired key gets these grants whatever `grants` says.
        everyone: Option<BTreeSet<control::Grant>>,
        /// Whether a key the person marked as their own device is served as this process is. Not on the extension's door, which
        /// has the policy of `[host.native] control` for whatever key reaches it.
        own_keys: bool,
    },
    /// `@tools`: where a program offers its tools to this host's sessions, for the keys that hold `tools.provide`. Only the
    /// native door and this process open it.
    Tools { grants: BTreeSet<control::Grant> },
}

/// What builds a local entry's offer again from canoa.cfg's layers, so that installing an overlay, skill or server reaches
/// the next connection with no host restart.
#[derive(Debug)]
struct Refresh {
    layers: Layers,
    entry: String,
    launcher: OsString,
    before: Vec<OsString>,
    /// The profile items the host offers, opened once when it started.
    items: crate::profile::ItemSet,
    /// The offer the last readable file gave.
    current: Mutex<Option<Arc<Offer>>>,
}

impl Refresh {
    /// The offer for a connection starting now: the file read again, or the last good one when it no longer parses.
    fn offer(&self) -> Option<Arc<Offer>> {
        let mut current = self.current.lock().unwrap_or_else(PoisonError::into_inner);
        match Config::load_layers(&self.layers) {
            Ok(config) => {
                let local = config
                    .local_profiles
                    .for_agent(&self.entry)
                    .map(|mut each| {
                        each.items = self.items.clone();
                        each
                    });
                *current =
                    hosted::local_offer(local.as_ref(), self.launcher.clone(), self.before.clone());
            }
            Err(error) => {
                tracing::warn!(
                    entry = self.entry,
                    "{CONFIG_FILE} could not be read again, so the profile offered stays as it was: {error}"
                );
            }
        }
        current.clone()
    }
}

#[derive(Debug)]
struct Served {
    name: String,
    restricted: bool,
    /// Whether its sessions can be given an MCP server, which the delegation tools are: a tool of the host's takes none.
    delegable: bool,
    run: Run,
    running: Gate,
    /// Set for an entry whose sessions outlive their connections.
    keep: Option<sessions::Keep>,
    /// The environment the entry's agent runs in, when it names one: a client may ask for another.
    environment: Option<String>,
}

impl Served {
    /// Whether a website's session with this entry starts with MCP servers the person gave its agent, some or all: the agent, or the
    /// host for a program it knows only by its command, has no way to leave them out.
    fn keeps_own_mcp(&self) -> bool {
        let Run::Agent { agent, .. } = &self.run else {
            return true;
        };
        match agent {
            Agent::Harness(harness) => harness.current().keeps_own_mcp(
                self.environment
                    .as_deref()
                    .is_some_and(|name| name != crate::environments::HERE),
            ),
            // A program is given variables alone, so what its vendor leaves out by settings stays.
            Agent::Program { .. } => hosted::harness_identity(None, &self.name)
                .and_then(crate::vendors::by_aos)
                .is_none_or(|known| {
                    crate::vendors::without_own_mcp(
                        known.agent,
                        canoa::vendor::OwnMcpRequest::default(),
                    )
                    .is_ok_and(|way| {
                        way.is_none_or(|without| without.some_start || without.settings.is_some())
                    })
                }),
        }
    }
}

#[derive(serde::Serialize)]
struct WebAppAddress {
    url: String,
    office: bool,
    office_local: bool,
}

/// What every connection shares.
struct Shared {
    web_app: std::sync::OnceLock<WebAppAddress>,
    /// The processes extensions have the host keep, ended with it.
    daemons: Arc<crate::daemons::Supervisor>,
    /// The opening of the default route this host installed, which a stop ends.
    route_opening: crate::network::routes::Opening,
    /// What must be in place before something starts, which `canoa setup` and the app answer.
    setup: Arc<crate::setup::Setup>,
    /// Ensures the setup watcher thread starts once, after `serve` has announced ready or when `run` begins.
    setup_watched: AtomicBool,
    /// The longest `run` waits for the daemons extensions declare required before it serves.
    daemon_wait: core::time::Duration,
    method: Proof,
    /// The sessions roles serve, moved to the next member when a turn of one ends out of usage.
    roles: Arc<crate::roles::Hub>,
    /// The way into the entries for what outlives its caller, which holds it weakly so that it ends with the host.
    way_in: std::sync::OnceLock<Arc<Local>>,
    /// Every entry, held here alone: what a [`Local`] reaches. Set by the first of them.
    entries: std::sync::OnceLock<Vec<Arc<Served>>>,
    /// The connections a stop closes: those that have not proven themselves, and those nothing else tells of it.
    closing: Arc<Closing>,
    /// When the stop that began is over, at the latest.
    ends_by: Arc<std::sync::OnceLock<Instant>>,
    /// The session services the loaded libraries offer.
    services: Arc<crate::services::Services>,
    /// What this host exports of its sessions, when the person turned that on.
    telemetry: Arc<crate::telemetry::Telemetry>,
    store: Arc<TrustStore>,
    registry: Registry,
    unproven: Gate,
    /// The `canoa link` connections being served, which a stop waits for so that each link is told why it ends.
    linking: core::sync::atomic::AtomicUsize,
    /// The number of the next link, which keeps each one a client of its own in a shared session.
    linked: core::sync::atomic::AtomicU32,
    agents: Arc<Mutex<Agents>>,
    /// `[host.warm]`.
    warm: crate::config::WarmConfig,
    /// Set while the computer is short of memory, which keeps what `[host.warm]` starts ahead stopped.
    memory_short: AtomicBool,
    /// Held while agents are being ended, so that whoever else ends them returns only once they have.
    ending: Mutex<()>,
    /// Set by [`Stopper::stop`]: every listener and link ends.
    stopped: Arc<AtomicBool>,
    program_args: Vec<OsString>,
    /// The program `canoa launch` is run through, which gives an agent its environment on its first line of input.
    launcher: OsString,
    /// A host run for a portal: the only user a connection on a socket may be from.
    portal_uid: Option<u32>,
    /// The ledger and the rest of what belongs to no entry.
    control: Arc<control::Control>,
    /// What lets an agent session hand a task to another source; `None` when `[host.delegate]` is off.
    delegation: Option<Delegation>,
    /// The sessions the host serves, recorded in its home.
    history: Arc<history::Store>,
    /// What makes one agent's session another's.
    moves: Arc<control::Moves>,
    /// What the host keeps for secrets: its identity as the binding of a connection, and the vault.
    secrets: Arc<secrets::Hub>,
    /// What stands between a client and its agent on each connection: the layers the loaded libraries offer.
    layers: Arc<crate::layers::Layers>,
    /// What gives a connection's sessions the store tools (search and inspect).
    store_tools: Arc<store_mcp::Hub>,
    /// The host's own model work: knowledge search and the jobs that need a model ask it, and its harness sessions end with the host.
    assist: Arc<crate::assist::Assist>,
    /// What gives a connection's sessions the environments they use as tools, and the environments themselves.
    env_tools: Arc<environments::hub::Hub>,
    /// What gives a connection's sessions the tools programs offer (a browser extension's), and takes their offers.
    client_tools: Arc<client_tools::Hub>,
    /// What `[host.control]` grants each key, and what every key holds beside it.
    control_grants: IndexMap<PeerId, BTreeSet<control::Grant>>,
    control_everyone: Option<BTreeSet<control::Grant>>,
    /// The keys of pages this host's own web server admitted (`[host.web] office_local`).
    admitted: Arc<Mutex<BTreeSet<PeerId>>>,
    page_grants: BTreeSet<control::Grant>,
    /// The keys the person paired as their own devices, kept in the home; none without a home.
    own_keys: Option<crate::own::OwnKeys>,
    /// Where the add-in on this computer keeps what it needs between runs (its secret, the keys it admitted); none without a home.
    office_dir: Option<PathBuf>,
    /// The host's state database: what it remembers between runs that no person typed.
    state_db: Arc<crate::host_db::HostDb>,
    /// The sessions kept for more than one connection.
    hosted: Arc<sessions::Hosted>,
    /// The longest ACP message, as one line, either way (`[host] max_message_bytes`).
    max_line: usize,
    /// Whether this serving is one run's: its task is given the services that runs have (`ServiceInfo::in_runs`).
    of_run: bool,
    /// What listing a session's MCP servers is held to (`[host.mcp_list]`).
    mcp_list: crate::config::McpListConfig,
    /// Keeps the computer awake while an agent turn runs, when `[settings.power] keep_awake` is on.
    keep_awake: Arc<crate::awake::KeepAwake>,
    /// Tells the person what happens on the host.
    notices: Arc<crate::notify::Hub>,
    /// This run, recorded as ended when the host ends.
    #[expect(dead_code, reason = "held for its drop")]
    run_record: Option<crate::notify::run::Record>,
    /// The seats of the home's runs, which a person's session holds while its agent runs; `None` when the runs' database could
    /// not be opened.
    seats: Option<Arc<crate::run::seats::SeatBook>>,
    /// What the host is doing, which a portal asks it.
    activity: Arc<crate::activity::ActivityLedger>,
    /// The person's keep-awake setting also asks the host to stay, when it is on.
    _awake: Option<crate::activity::Hold>,
}

impl Shared {
    /// The grants of the key behind a connection that may be given the store tools, or `None` for a task another agent handed
    /// out, which has no person at its end.
    fn store_grants(&self, peer: &PeerId, task: bool) -> Option<BTreeSet<control::Grant>> {
        if task {
            None
        } else if *peer == self.method.peer_id() || self.is_own(peer) {
            Some(control::Grant::all().into_iter().collect())
        } else if let Some(everyone) = &self.control_everyone {
            Some(everyone.clone())
        } else {
            let mut grants = self.control_grants.get(peer).cloned();
            if self.is_admitted(peer) {
                grants
                    .get_or_insert_with(BTreeSet::new)
                    .extend(self.page_grants.iter().copied());
            }
            grants
        }
    }

    /// Whether the person marked `peer` as one of their own devices.
    fn is_own(&self, peer: &PeerId) -> bool {
        self.own_keys
            .as_ref()
            .is_some_and(|own| own.contains(&peer.to_string()))
    }

    /// Whether the host's own web server admitted `peer` as the key of the page it serves.
    fn is_admitted(&self, peer: &PeerId) -> bool {
        self.admitted
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(peer)
    }

    /// Starts an agent and records it, under the key to [`Shared::forget`] it by; `Ok(None)` once the host is stopping.
    fn start(
        &self,
        program: &OsString,
        args: &[OsString],
    ) -> std::io::Result<Option<(u64, Arc<BridgeAgent>)>> {
        self.record(|| {
            let agent = Arc::new(BridgeAgent::spawn_with(
                &crate::spawn::Agents,
                program,
                args,
                self.max_line,
            )?);
            Ok((Process::Agent(Arc::clone(&agent)), agent))
        })
    }

    /// Starts an agent in the environment `env`, with `identity` in its environment, and records it as [`Shared::start`] does.
    fn start_in(
        &self,
        env: &Arc<coqui_acp_env::Env>,
        (program, named): (&OsString, Option<&OsString>),
        args: &[OsString],
        identity: &[(String, String)],
    ) -> std::io::Result<Option<(u64, Arc<BridgeAgent>)>> {
        let there = named.map(|name| {
            let text = name.to_string_lossy();
            let preset = crate::sources::preset_of_program(&text);
            let found =
                environments::lookup::of_program(env, &text, preset.map(|each| each.search));
            (name, found)
        });
        // In another computer the program is the file found there, else its name for that computer's `PATH`.
        let program = match &there {
            Some((_, environments::lookup::Program::There(Some(file)))) => OsString::from(file),
            Some((name, environments::lookup::Program::There(None))) => (*name).clone(),
            _ => program.clone(),
        };
        let program = &program;
        self.record(|| {
            let spawner = environments::agent::InEnvironment::new(Arc::clone(env))
                .with_variables(identity.to_vec());
            let agent = Arc::new(BridgeAgent::spawn_with(
                &spawner,
                program,
                args,
                self.max_line,
            )?);
            Ok((Process::Agent(Arc::clone(&agent)), agent))
        })
    }

    /// Starts a process with `spawn` and records it, as [`Shared::start`] does.
    fn record<T>(
        &self,
        spawn: impl FnOnce() -> std::io::Result<(Process, T)>,
    ) -> std::io::Result<Option<(u64, T)>> {
        let mut agents = self.agents.lock().unwrap_or_else(PoisonError::into_inner);
        if agents.stopping {
            return Ok(None);
        }
        let (process, started) = spawn()?;
        agents.next += 1;
        let key = agents.next;
        agents.running.insert(key, process);
        Ok(Some((key, started)))
    }

    fn forget(&self, key: u64) {
        self.agents
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .running
            .remove(&key);
    }

    /// Whether the entry names `peer` in its `peers`: an entry that lists no key is open to every paired key, which is not
    /// enough for a key that came to run tasks here.
    fn lists(&self, peer: &PeerId, served: &Served) -> bool {
        served.restricted && self.allows(peer, served)
    }

    /// Whether `peer`, whose key the store accepts, may use this entry.
    fn allows(&self, peer: &PeerId, served: &Served) -> bool {
        !served.restricted
            || (matches!(served.run, Run::Control { .. }) && self.is_admitted(peer))
            || (matches!(served.run, Run::Control { own_keys: true, .. }) && self.is_own(peer))
            || self
                .registry
                .resolve(
                    &ClientId::new(peer.to_string()),
                    &ServiceId::new(served.name.clone()),
                    &Capability::new(ACP_CAPABILITY),
                )
                .is_some()
    }
}

/// Every agent process running, so stopping the host can end them: on Unix nothing else does when the host goes.
#[derive(Default)]
struct Agents {
    stopping: bool,
    next: u64,
    running: BTreeMap<u64, Process>,
}

/// A process the host started for one connection.
enum Process {
    Agent(Arc<BridgeAgent>),
    Provider(Arc<Running>),
    Translator(Arc<InProcess>),
}

impl Process {
    /// Ends it and what it started. An agent in this process is waited for until `by`, or its own limit with none.
    fn stop(&self, by: Option<Instant>) {
        match self {
            Self::Agent(agent) => {
                let _ = agent.stop();
            }
            Self::Provider(running) => running.stop(),
            Self::Translator(agent) => match by {
                Some(by) => agent.stop_by(by),
                None => agent.stop(),
            },
        }
    }

    /// Tells an agent in this process to end, so that all of them end at once rather than one after another.
    fn signal(&self) {
        if let Self::Translator(agent) = self {
            agent.signal();
        }
    }
}

/// What re-reads an entry's profile at each connection: that of an entry that names none.
fn refresh_of(
    entry: &Entry,
    names: &[String],
    config: &Config,
    options: &ServeOptions,
    items: &crate::profile::ItemSet,
) -> Option<Refresh> {
    let layers = options.layers.clone().filter(|_| names.is_empty())?;
    let launcher = options.provider_program.as_os_str().to_owned();
    let before = options.program_args.clone();
    let local = config
        .local_profiles
        .for_agent(&entry.name)
        .map(|mut each| {
            each.items = items.clone();
            each
        });
    Some(Refresh {
        layers,
        entry: entry.name.clone(),
        current: Mutex::new(hosted::local_offer(
            local.as_ref(),
            launcher.clone(),
            before.clone(),
        )),
        launcher,
        before,
        items: items.clone(),
    })
}

/// Which profile an entry's sessions start with and why, in words: what `canoa check` prints for the entry.
pub(crate) fn applied_profile(config: &Config, entry: &Entry) -> String {
    let named = entry_profiles(entry);
    if !named.is_empty() {
        return format!("{} (named by the entry)", named.join(", "));
    }
    match &entry.kind {
        EntryKind::Agent { .. } | EntryKind::Harness { .. } => {
            if config.local_profiles.for_agent(&entry.name).is_some() {
                format!("default ({CONFIG_FILE}'s top level; the entry names none)")
            } else {
                format!("none (the entry names none and {CONFIG_FILE} has no profile)")
            }
        }
        _ => "none (the entry's kind takes no profile)".to_owned(),
    }
}

/// A profile a session would not get as canoa.cfg writes it: what the start-up log and `canoa check` say.
#[derive(Debug, serde::Serialize)]
pub(crate) struct ProfileProblem {
    pub(crate) entry: String,
    pub(crate) profile: String,
    /// Whether the entry, or a role's member of it, names the profile; false for the default one.
    #[serde(skip)]
    pub(crate) named: bool,
    pub(crate) why: String,
}

/// Every [`ProfileProblem`] of `config`: an overlay of a profile that would be left out, and a role's member that names a
/// profile its entry does not offer.
pub(crate) fn profile_problems(config: &Config) -> Vec<ProfileProblem> {
    let mut problems = Vec::new();
    let mut problem = |entry: &str, profile: &str, named: bool, why: String| {
        problems.push(ProfileProblem {
            entry: entry.to_owned(),
            profile: profile.to_owned(),
            named,
            why,
        });
    };
    // Reading a profile's overlays is the slow part and entries share profiles, so each is read once. Of what
    // `[agents.NAME]` changes in the default profile, only its hook allowances change which overlays are left out.
    let mut named = BTreeMap::new();
    let mut defaults = BTreeMap::new();
    for entry in &config.entries {
        let names = entry_profiles(entry);
        for name in names {
            let Some(profile) = config.profiles.get(name) else {
                continue;
            };
            for why in named
                .entry(name)
                .or_insert_with(|| hosted::left_out(profile))
                .iter()
            {
                problem(&entry.name, name, true, why.clone());
            }
        }
        let takes_profile = matches!(
            entry.kind,
            EntryKind::Agent { .. } | EntryKind::Harness { .. }
        );
        if names.is_empty()
            && takes_profile
            && let Some(local) = config.local_profiles.for_agent(&entry.name)
        {
            let allowances = (local.allow_hooks.clone(), local.allow_any_hooks.clone());
            for why in defaults
                .entry(allowances)
                .or_insert_with(|| hosted::left_out(&local))
                .iter()
            {
                problem(&entry.name, hosted::LOCAL_PROFILE, false, why.clone());
            }
        }
    }
    for (role, held) in &config.roles {
        for (index, member) in held.members.iter().enumerate() {
            let Some(profile) = &member.profile else {
                continue;
            };
            let Some(entry) = config.entry(&member.agent) else {
                continue;
            };
            let offered = entry_profiles(entry);
            if !offered.contains(profile) {
                let offers = if offered.is_empty() {
                    "the entry names no profile".to_owned()
                } else {
                    format!("the entry names {}", offered.join(", "))
                };
                problem(
                    &entry.name,
                    profile,
                    true,
                    format!("[host.roles.{role}] members[{index}] runs on it, and {offers}"),
                );
            }
        }
    }
    problems
}

/// The `[host.profiles]` an entry names; none for an entry of a kind that has no profile to name.
fn entry_profiles(entry: &Entry) -> &[String] {
    match &entry.kind {
        EntryKind::Agent { profiles, .. } | EntryKind::Harness { profiles, .. } => profiles,
        _ => &[],
    }
}

fn private_starter(agents: &Arc<Mutex<Agents>>, max_line: usize) -> Starter {
    let agents = Arc::clone(agents);
    Starter(Arc::new(move |program, args| {
        let mut held = agents.lock().unwrap_or_else(PoisonError::into_inner);
        if held.stopping {
            return Ok(None);
        }
        let agent = Arc::new(BridgeAgent::spawn_with(
            &crate::spawn::Agents,
            program,
            args,
            max_line,
        )?);
        held.next += 1;
        let key = held.next;
        held.running.insert(key, Process::Agent(Arc::clone(&agent)));
        drop(held);
        let agents = Arc::clone(&agents);
        let forget: Box<dyn FnOnce() + Send> = Box::new(move || {
            agents
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .running
                .remove(&key);
        });
        Ok(Some((agent, forget)))
    }))
}

/// How long a stop waits for linked programs to be told that the host is stopping: one that reads nothing is left.
const LINK_CLOSE_LIMIT: Duration = Duration::from_secs(2);

/// The longest a stop takes, below the 8 seconds an application waits for a host it closes. Each part of it gets what is left.
const STOP_LIMIT: Duration = Duration::from_secs(6);
/// What of [`STOP_LIMIT`] is kept for closing the host's files once everything else has had its time.
const RELEASE_RESERVE: Duration = Duration::from_secs(1);
/// The least the closing of the files is given, should the rest have overrun.
const RELEASE_LEAST: Duration = Duration::from_millis(200);
/// How long past [`STOP_LIMIT`] [`Serving::run`] waits before it returns with the end still going on.
const STOP_GRACE: Duration = Duration::from_millis(500);
/// How long a stop that withdrew a role's question waits for the links to say so before they end.
const TOLD_WAIT: Duration = Duration::from_millis(150);

/// Closes what the ended host holds, its databases among it, on this thread: once this returns their files can be removed.
/// `threads` are the host's own that hold a part of it and not the whole. It gives up at `by`.
fn release(shared: Arc<Shared>, threads: Vec<thread::JoinHandle<()>>, by: Instant) {
    let until = by.max(Instant::now() + RELEASE_LEAST);
    let wait_while = |held: &dyn Fn() -> bool| {
        while held() && Instant::now() < until {
            thread::sleep(Duration::from_millis(10));
        }
        !held()
    };
    // A connection's thread may still be ending its agent. Whoever drops the last handle closes what it holds, so the last one
    // is to be this thread's.
    let alone = wait_while(&|| {
        !threads.iter().all(thread::JoinHandle::is_finished) || Arc::strong_count(&shared) > 1
    });
    let state = Arc::downgrade(&shared.state_db);
    let history = Arc::downgrade(&shared.history);
    let runs = shared.seats.as_ref().map(Arc::downgrade);
    drop(shared);
    let still = |held: usize, what: &'static str| (held > 0).then_some(what);
    wait_while(&|| {
        state.strong_count() > 0
            || history.strong_count() > 0
            || runs.as_ref().is_some_and(|runs| runs.strong_count() > 0)
    });
    let held: Vec<&str> = [
        (!alone).then_some("work of its own"),
        still(state.strong_count(), "its state"),
        still(history.strong_count(), "its history"),
        runs.as_ref()
            .and_then(|runs| still(runs.strong_count(), "its runs")),
    ]
    .into_iter()
    .flatten()
    .collect();
    if !held.is_empty() {
        tracing::warn!(
            "the host ended with {} still in use: what that holds may stay open",
            held.join(", ")
        );
    }
}

/// Stops what a [`Serving`] runs, from another thread. It does not keep the host: once the host is gone there is nothing
/// left to stop.
#[derive(Clone)]
pub struct Stopper(Weak<Shared>);

impl fmt::Debug for Stopper {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Stopper").finish_non_exhaustive()
    }
}

impl Stopper {
    /// Ends every listener, link and agent, and closes each connection that has not proven itself: [`Serving::run`] returns with
    /// the addresses free, within a few seconds whatever is busy. A role's move waiting for the person's yes is given up.
    pub fn stop(&self) {
        if let Some(shared) = self.0.upgrade() {
            shared.stop();
        }
    }

    /// Ends every agent process running, with what each started, the processes kept warm ahead of a session among them, and every
    /// later connection before its agent starts. It returns once they have ended, also when another thread is ending them. The listeners stay bound: end the process to
    /// free them, or use [`Stopper::stop`].
    pub fn stop_agents(&self) {
        if let Some(shared) = self.0.upgrade() {
            shared.stop_agents(None);
        }
    }
}

impl Shared {
    /// Every entry; none until the first [`Local`] is made.
    fn entries(&self) -> &[Arc<Served>] {
        self.entries.get().map_or(&[], Vec::as_slice)
    }

    /// When the stop is over at the latest, [`STOP_LIMIT`] from the first time this is asked.
    fn ends_by(&self) -> Instant {
        *self.ends_by.get_or_init(|| {
            let by = Instant::now() + STOP_LIMIT;
            self.services.end_by(by);
            by
        })
    }

    /// [`Stopper::stop`].
    fn stop(&self) {
        let by = self.ends_by();
        // What is waited for below ends early enough for the files to be closed within the limit.
        let parts = by.checked_sub(RELEASE_RESERVE).unwrap_or(by);
        // A move waiting for the person is given up, and the links that would hear of it are told while they are open.
        if self.roles.stop() {
            thread::sleep(TOLD_WAIT);
        }
        self.stopped.store(true, Ordering::SeqCst);
        self.route_opening.stop_retrying();
        self.closing.close();
        self.assist.close();
        if let Some(delegation) = &self.delegation {
            delegation.stop();
        }
        self.stop_agents(Some(parts));
        // After the agents, whose requests leave by them.
        self.route_opening.end_programs();
        let until = parts.min(Instant::now() + LINK_CLOSE_LIMIT);
        while self.linking.load(Ordering::SeqCst) > 0 && Instant::now() < until {
            thread::sleep(Duration::from_millis(10));
        }
        // The daemons go last: an agent that was using what they publish has ended.
        self.daemons.stop_by(parts);
    }

    /// [`Stopper::stop_agents`]; `by` bounds the wait for agents that run in this process and for the processes kept ready.
    fn stop_agents(&self, by: Option<Instant>) {
        let _ending = self.ending.lock().unwrap_or_else(PoisonError::into_inner);
        end_all(&self.agents, by);
        // The processes kept ahead of a session belong to no connection, so ending the connections leaves them.
        end_kept(by);
    }
}

/// Ends the processes kept ready ahead of a session. With `by` this waits no longer than that, or [`RELEASE_LEAST`] when it has
/// passed; those still ending then go on by themselves.
fn end_kept(by: Option<Instant>) {
    let Some(by) = by else {
        return coqui_acp_harness::drop_all();
    };
    let left = by.saturating_duration_since(Instant::now());
    let still = coqui_acp_harness::drop_all_within(left.max(RELEASE_LEAST));
    if still > 0 {
        tracing::warn!("{still} programs kept ready for a new chat are still ending");
    }
}

/// Marks the host as stopping, so no agent starts after, and ends every agent recorded: all signalled, then the programs
/// ended, then the agents in this process waited for, no longer than `by` when it is given.
fn end_all(agents: &Mutex<Agents>, by: Option<Instant>) {
    let running = {
        let mut agents = agents.lock().unwrap_or_else(PoisonError::into_inner);
        agents.stopping = true;
        core::mem::take(&mut agents.running)
    };
    for process in running.values() {
        process.signal();
    }
    let (in_process, programs): (Vec<_>, Vec<_>) = running
        .values()
        .partition(|process| matches!(process, Process::Translator(_)));
    for process in programs.into_iter().chain(in_process) {
        process.stop(by);
    }
}

/// Every entry bound to its address, not yet taking connections.
pub struct Serving {
    shared: Arc<Shared>,
    listeners: Vec<(Arc<Served>, Bound)>,
    /// The entries reached over [`Local`] only.
    local_only: Vec<Arc<Served>>,
    listening: Vec<Listening>,
    /// How long the host may go unused before it ends; `None` keeps it until it is stopped.
    unused_limit: Option<core::time::Duration>,
    /// The pipe a browser's native messaging host relays to, unless `[host.native]` turns it off.
    door: Option<Door>,
    link: Option<linked::LinkDoor>,
    /// The address a portal's link listens on, when the host runs for a portal with one.
    portal_link: Option<core::net::SocketAddr>,
    /// The host's own threads that hold a part of it, which its end waits for.
    threads: Vec<thread::JoinHandle<()>>,
}

/// What an entry listens on.
enum Bound {
    Socket(websocket::Listener),
    Pipe(pipe::Listener),
    Transport(alloc::boxed::Box<transport::Listening>),
}

impl fmt::Debug for Serving {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Serving")
            .field("listening", &self.listening)
            .finish_non_exhaustive()
    }
}

impl Serving {
    /// The method every entry proves by: its identity's.
    #[must_use]
    pub fn method(&self) -> Method {
        self.shared.method.method()
    }

    /// The TCP address the portal reaches this host at, when it runs for a portal over a link (`PortalSockets::with_link`).
    #[must_use]
    pub fn portal_link(&self) -> Option<core::net::SocketAddr> {
        self.portal_link
    }

    /// This host's peer id, which a client pins: its identity's.
    #[must_use]
    pub fn peer(&self) -> PeerId {
        self.shared.method.peer_id()
    }

    /// Where each entry listens, in the configuration's order.
    #[must_use]
    pub fn listening(&self) -> &[Listening] {
        &self.listening
    }

    /// What lets the host's own web server admit the key of the page it serves (`[host.web] office_local`).
    #[must_use]
    pub(crate) fn admission(&self, secret: bool) -> Admission {
        let admission = Admission::new(
            Arc::clone(&self.shared.store),
            Arc::clone(&self.shared.admitted),
        );
        match &self.shared.office_dir {
            Some(_) => admission.remembering(&self.shared.state_db, secret),
            None => admission,
        }
    }

    /// Where the add-in on this computer keeps its secret, in the host's home; `None` for a host with no home.
    #[must_use]
    pub(crate) fn office_dir(&self) -> Option<PathBuf> {
        self.shared.office_dir.clone()
    }

    /// Tells local clients where this host's web app is: `{"web_app": {"url", "office", "office_local"}}`.
    /// The address is the one a browser on this computer can open.
    pub fn note_web(&self, url: &str, office: bool, office_local: bool) {
        let web_app = self.shared.web_app.get_or_init(|| WebAppAddress {
            url: url.to_owned(),
            office,
            office_local,
        });
        let Some(door) = &self.door else { return };
        let hello = door.hello();
        let mut hello = hello
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(claim) = hello.as_object_mut()
            && let Ok(address) = serde_json::to_value(web_app)
        {
            claim.insert("web_app".to_owned(), address);
        }
    }

    /// What this host needs set up now, as a JSON line; none when nothing waits.
    ///
    /// `canoa serve` does not call this before printing `ready` (reading setup asks every secret store for its lock
    /// state); it starts the setup watcher after `ready` instead.
    #[must_use]
    pub fn setup_line(&self) -> Option<serde_json::Value> {
        let state = self.shared.setup.state();
        (state.phase != crate::setup::Phase::Ready).then(|| state.line())
    }

    /// Starts the background setup watcher if it is not running yet. When `on_first_unmet` is given, the first
    /// state with unmet needs is passed to it as the `{"setup": ...}` line.
    pub(crate) fn start_setup_watcher(
        &self,
        on_first_unmet: Option<Arc<dyn Fn(serde_json::Value) + Send + Sync>>,
    ) {
        if self.shared.setup_watched.swap(true, Ordering::SeqCst) {
            return;
        }
        bind::watch_setup(&self.shared.setup, &self.shared.notices, on_first_unmet);
    }

    /// A run's own session in this host's delegation, working in `folder`; `None` when `[host.delegate] enabled` is false.
    pub(crate) fn run_seat(
        &self,
        id: &str,
        folder: PathBuf,
        depth: usize,
        rule: crate::delegate::run::RunRule,
    ) -> Option<Arc<crate::delegate::run::RunSeat>> {
        self.shared
            .delegation
            .as_ref()
            .map(|delegation| delegation.run_seat(id, folder, depth, rule))
    }

    /// A way into every entry from inside this process, which outlives [`Serving::run`] taking `self`.
    #[must_use]
    pub fn local(&self) -> Local {
        Local {
            shared: Arc::downgrade(&self.shared),
            names: self
                .entries()
                .iter()
                .map(|served| served.name.clone())
                .collect(),
        }
    }

    /// Every entry, in the configuration's order, as the host holds them. Asked once every entry is bound.
    fn entries(&self) -> Vec<Arc<Served>> {
        self.shared
            .entries
            .get_or_init(|| {
                self.listeners
                    .iter()
                    .map(|(served, _)| Arc::clone(served))
                    .chain(self.local_only.iter().map(Arc::clone))
                    .collect()
            })
            .clone()
    }

    /// Starts the host's scheduled tasks (`[schedules.ID]`): from here the host runs each at its time, whether or not any
    /// application is connected, until it stops. A host with no home or no canoa.cfg has none.
    pub(crate) fn start_schedules(&mut self) {
        if let Some(schedules) = self.shared.control.schedules() {
            let watching = schedules.start(self.local(), Arc::clone(&self.shared.stopped));
            self.threads.extend(watching);
        }
        if let Some(assistant) = self.shared.control.assistant() {
            assistant.start(self.local());
            let control = Arc::clone(&self.shared.control);
            match std::thread::Builder::new()
                .name("canoa-assistant".to_owned())
                .spawn(move || control.assistant_resume())
            {
                Ok(resuming) => self.threads.push(resuming),
                Err(error) => {
                    tracing::warn!("the assistant's session could not be brought back: {error}");
                }
            }
        }
    }

    /// What stops this and ends its agents, for a thread other than the one in [`Serving::run`].
    #[must_use]
    pub fn stopper(&self) -> Stopper {
        Stopper(Arc::downgrade(&self.shared))
    }

    /// Ends the host, as [`Stopper::stop`] does, once nothing has held it up for `after`: no turn, terminal, program, kept session,
    /// service call or open channel, and no use of the introduction. The host's own report of idleness, which a portal
    /// reads, is what decides; the watcher ends with the host.
    pub fn stop_when_idle(&self, after: core::time::Duration) {
        let shared = Arc::clone(&self.shared);
        let spawned = std::thread::Builder::new()
            .name("canoa-idle".to_owned())
            .spawn(move || {
                while !shared.stopped.load(Ordering::SeqCst) {
                    std::thread::sleep(core::time::Duration::from_millis(200));
                    if shared.activity.idle_for() >= after {
                        tracing::info!("nothing has held this host for {after:?}: it ends");
                        shared.stop();
                        break;
                    }
                }
            });
        if let Err(error) = spawned {
            tracing::warn!("the idle watcher could not start: {error}");
        }
    }

    /// Makes [`Serving::run`] end the host once it has gone unused for `after`: no client linked or connected, no turn,
    /// terminal, program, task or service call. What the host holds for itself does not count.
    pub(crate) const fn stop_when_unused(&mut self, after: core::time::Duration) {
        self.unused_limit = Some(after);
    }

    /// Watches, on a thread of its own, for the host to have gone unused for `after`.
    fn watch_use(&self, after: core::time::Duration) {
        let shared = Arc::clone(&self.shared);
        // Whoever it was started for has the whole time to reach it.
        shared.activity.touch();
        let spawned = std::thread::Builder::new()
            .name("canoa-unused".to_owned())
            .spawn(move || {
                while !shared.stopped.load(Ordering::SeqCst) {
                    std::thread::sleep(core::time::Duration::from_millis(200));
                    if shared.activity.unused_for() >= after {
                        tracing::info!("nothing has used this host for {after:?}: it ends");
                        shared.stop();
                        break;
                    }
                }
            });
        if let Err(error) = spawned {
            tracing::warn!("the watcher of its use could not start: {error}");
        }
    }

    /// Raised when a key asked the host to end so that it starts again (`host/restart`).
    #[must_use]
    pub fn restart_flag(&self) -> Arc<AtomicBool> {
        self.shared.control.restart_flag()
    }

    /// Takes connections on every entry until [`Stopper::stop`] or the process ends. Each handshake and proof runs on a
    /// thread of its own, so a slow peer holds up nobody. It returns with every listener closed, every agent ended and the
    /// host's databases closed. Whatever is busy, it returns within seven seconds of the stop, and then says what it left.
    pub fn run(self) {
        let ends_by = Arc::clone(&self.shared.ends_by);
        // The host runs on a thread of its own, so that an end that takes too long is still answered in time.
        let held = Arc::new(Mutex::new(Some(self)));
        let handed = Arc::clone(&held);
        let take =
            |held: &Mutex<Option<Self>>| held.lock().unwrap_or_else(PoisonError::into_inner).take();
        let (done, ended) = mpsc::channel::<()>();
        let spawned = thread::Builder::new()
            .name("canoa-serve".to_owned())
            .spawn(move || {
                // Dropped when this thread ends, however it ends.
                let _done = done;
                if let Some(serving) = take(&handed) {
                    serving.serve();
                }
            });
        let Ok(serving) = spawned else {
            if let Some(serving) = take(&held) {
                serving.serve();
            }
            return;
        };
        while ended.recv_timeout(STOP_POLL) == Err(mpsc::RecvTimeoutError::Timeout) {
            if ends_by
                .get()
                .is_some_and(|by| Instant::now() >= *by + STOP_GRACE)
            {
                tracing::warn!("the host did not end in time: what it holds may stay open");
                return;
            }
        }
        if let Err(panicked) = serving.join() {
            std::panic::resume_unwind(panicked);
        }
    }

    /// [`Serving::run`], on its own thread.
    fn serve(self) {
        self.start_setup_watcher(None);
        let late = self.shared.daemons.wait_required(self.shared.daemon_wait);
        if !late.is_empty() {
            tracing::warn!(
                "serving without {}: not ready after {} seconds",
                late.join(", "),
                self.shared.daemon_wait.as_secs()
            );
        }
        self.start_warm();
        if let Some(after) = self.unused_limit {
            self.watch_use(after);
        }
        let nothing = self.listeners.is_empty();
        let door = self.door.map(|door| {
            let shared = Arc::clone(&self.shared);
            thread::Builder::new()
                .name("canoa-door".to_owned())
                .spawn(move || door.run(&shared))
        });
        let link = self.link.map(|link| {
            let shared = Arc::clone(&self.shared);
            thread::Builder::new()
                .name("canoa-link-pipe".to_owned())
                .spawn(move || link.run(&shared))
        });
        let threads: Vec<_> = self
            .listeners
            .into_iter()
            .map(|(served, listener)| {
                let shared = Arc::clone(&self.shared);
                thread::Builder::new()
                    .name(format!("canoa-{}", served.name))
                    .spawn(move || match &listener {
                        Bound::Socket(listener) => accept_loop(&shared, &served, listener),
                        Bound::Pipe(listener) => accept_pipe_loop(&shared, &served, listener),
                        Bound::Transport(listening) => {
                            accept_transport_loop(&shared, &served, listening);
                        }
                    })
            })
            .collect();
        for thread in threads.into_iter().flatten() {
            let _ = thread.join();
        }

        // With no entry there is no listener to wait on, and it still runs until stopped.
        while nothing && !self.shared.stopped.load(Ordering::SeqCst) {
            thread::sleep(STOP_POLL);
        }
        if let Some(Ok(door)) = door {
            let _ = door.join();
        }
        // Each link is told why it ends before the process does.
        if let Some(Ok(link)) = link {
            let _ = link.join();
        }
        // The stop that ended the listeners may still be ending agents on its own thread.
        let by = self.shared.ends_by();
        let parts = by.checked_sub(RELEASE_RESERVE).unwrap_or(by);
        self.shared.stop_agents(Some(parts));
        self.shared.telemetry.stop(parts);
        // An entry's scope leads to the databases, as the host itself does.
        drop(self.local_only);
        release(self.shared, self.threads, by);
    }
}

/// The user's home as the environment names it.
fn home_from_environment() -> Option<PathBuf> {
    crate::isolated();
    let name = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    std::env::var_os(name)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}
