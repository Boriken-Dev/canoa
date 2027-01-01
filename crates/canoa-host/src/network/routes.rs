//! The routes of the host: how its own traffic, an account's and a session's programs' leave, each a provider of the `network_route`
//! kind with settings the person wrote in `[network.routes]`.
//!
//! The host opens one lease for every user whose route, settings and variables are equal, as the provider's [`Sharing`] allows: a
//! `Shared` lease serves them all and ends with the last (or `[network] idle_seconds` after it), and a `PerSession` one is a session's
//! own and ends with it. The host's own route and the routes of accounts are held while the host's routes are installed (a route's
//! settings changing replaces them; what was started with the old lease keeps it). The route tables and the accounts' routes are
//! read again when canoa.cfg changes; the host's own route is the one it started with. A route asked for and not known is an
//! error, never another route. Nothing here names a route but the two every host has, `system` and `direct`.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "locks, threads and the clock are std's"
)]

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, RwLock, Weak};
use std::time::Duration;

use batey_net::network::Network;
use batey_net::route::{HostVariable, LeaseStatus, OpenRequest, RouteInfo, RouteLease, Sharing};
use batey_net::settings::NetworkSettings;
use canoa::config_store::ConfigStore;
use canoa::network::{GitTls, PendingInstall};
use coqui_acp_api::guatiao::Secret;
use coqui_acp_api::guatiao::library::Object;
use indexmap::IndexMap;
use serde_json::Value;
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

pub(crate) mod catalog;
mod command;
mod follow;
mod startup;
pub(crate) mod unlocks;
mod way;

use batey_net::routes::{DirectRoute, ManualRoute, PacRoute, SystemRoute};
pub(crate) use catalog::RouteCatalog;
use command::CommandRoute;
pub(crate) use startup::{Opening, host_refused};
#[cfg(test)]
pub(crate) use way::account_resolver;
#[cfg(test)]
use way::network_of_account;
pub(crate) use way::{Way, account_way, on_account, sign_in_way, under};

use crate::config::{Config, ConfigError, DIRECT_ROUTE, RouteConfig, SYSTEM_ROUTE};
use crate::generation::{Following, Generations};

coqui_acp_api::guatiao::local_providers!(
    id = "canoa-network-routes",
    version = env!("CARGO_PKG_VERSION"),
    providers = [
        SystemRoute,
        DirectRoute,
        ManualRoute,
        PacRoute,
        CommandRoute
    ]
);

/// How long a route may take to open when `[network] open_seconds` does not say.
const OPEN_SECONDS: u64 = 10;

/// Why a route could not be used, in words that name the route and the setting and hold no password.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RouteFailure {
    /// The route.
    pub(crate) route: String,
    /// What kind of failure.
    pub(crate) kind: FailureKind,
    /// What the person can act on.
    pub(crate) why: String,
}

/// What a [`RouteFailure`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FailureKind {
    /// The host has no such route, or its settings are wrong (a variable that is not set, a file that cannot be read).
    Settings,
    /// What the route runs did not start, or too many leases are open.
    Unreachable,
    /// It did not open in time.
    Timeout,
}

impl core::fmt::Display for RouteFailure {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "route {}: {}", self.route, self.why)
    }
}

impl core::error::Error for RouteFailure {}

/// What the host knows of its routes since the last [`install`].
struct State {
    routes: IndexMap<String, RouteConfig>,
    default: String,
    /// The route providers: those of the libraries of the generation in force, or a fixed set.
    providers: Providers,
    base_dir: Option<String>,
    open_seconds: u64,
    max_leases: Option<usize>,
    /// `[network] send_sole_certificate`, applied to every route's settings.
    send_sole_certificate: bool,
    /// `[network] failover` and `bad_proxy_ttl`, applied to every route's settings.
    failover: Option<bool>,
    bad_proxy_ttl: Option<Duration>,
    /// The route of each account that names one, by the account's id.
    accounts: BTreeMap<String, String>,
    /// The name of each account, by its id: a scope names an account by id, canoa.cfg by name.
    names_of_ids: BTreeMap<String, String>,
    /// How long a shared lease no user holds is kept for the next user.
    idle: Duration,
    /// The leases of the host's own use and of its accounts: held as long as these routes are the host's, and by the ones read
    /// again from canoa.cfg after them.
    pinned: Arc<Mutex<Vec<Pin>>>,
    /// The lease the process's network was made from. Unset until the host's route opens, and for good in a process whose
    /// network these routes did not make.
    host: Arc<OnceLock<Arc<Held>>>,
    /// How the opening of the host's route stands.
    startup: Arc<startup::Startup>,
    /// Whether this is a command that runs no host: no default route is installed, so an account with none takes `default`.
    standalone: bool,
}

/// A lease held for the host's own use or for its accounts.
#[derive(Clone)]
struct Pin {
    held: Arc<Held>,
    /// Whether the host's own use took it.
    by_host: bool,
    /// The accounts that took it, by id.
    accounts: BTreeSet<String>,
}

/// Where a [`State`] finds the providers of its routes.
enum Providers {
    /// These, for as long as the routes are installed.
    Fixed(Arc<RouteCatalog>),
    /// Those of the libraries of the generation in force: a provider an installed extension brings is found by the next lookup.
    Following(Following<RouteCatalog>),
}

impl State {
    /// The route providers now.
    fn catalog(&self) -> Arc<RouteCatalog> {
        match &self.providers {
            Providers::Fixed(catalog) => Arc::clone(catalog),
            Providers::Following(following) => following.get(),
        }
    }

    /// The `[network]` settings every route's lease is made with.
    fn options_text(&self) -> String {
        format!(
            "{:?}",
            (
                self.send_sole_certificate,
                self.failover,
                self.bad_proxy_ttl,
                &self.base_dir
            )
        )
    }

    /// What the lease of the route `name` is made of now, whether a table defines it or a provider finds it; the route's own
    /// absence for one nothing defines. It may ask the providers, so no lock is held around it.
    fn definition_text(&self, name: &str) -> String {
        definition(self, name, "host").map_or_else(
            |_| "undefined".to_owned(),
            |(provider, settings)| self.made_of(&provider, &settings),
        )
    }

    /// What a lease of `provider` with `settings` is made of.
    fn made_of(&self, provider: &str, settings: &Value) -> String {
        format!("{provider} {settings} {}", self.options_text())
    }
}

/// An open lease and what is made from it.
struct Held {
    git_tls: GitTls,
    network: Arc<Network>,
    settings: NetworkSettings,
    status: LeaseStatus,
    provider: String,
    sharing: Sharing,
    /// The route it was opened for, and that route's [`State::definition_text`] then.
    route: String,
    definition: String,
    _lease: Object<dyn RouteLease>,
}

/// What the host knows of its routes, replaced by each [`install`]: process-wide because the network it installs
/// (`canoa::network::install`, the session registry) is.
static STATE: RwLock<Option<Arc<State>>> = RwLock::new(None);
/// The open leases by pool key, shared by every caller of the process and cleared by each [`install`]; a lease is a
/// running program or connection, so two lookups of one route must find one. A lease ends with its last holder, so the pool only
/// looks at them.
static HELD: Mutex<Option<HashMap<String, Weak<Held>>>> = Mutex::new(None);
/// The shared leases nobody holds, kept for the idle time after the last holder let go: process-wide like `HELD`, whose leases
/// they are.
static KEPT: Mutex<Vec<Arc<Held>>> = Mutex::new(Vec::new());

/// The commands running in this process, which an application may run several of.
static COMMANDS: Mutex<Commands> = Mutex::new(Commands {
    running: 0,
    programs: None,
});

struct Commands {
    running: usize,
    /// The programs of the routes [`stand_alone`] installed last.
    programs: Option<Arc<command::Programs>>,
}

impl Commands {
    fn end_programs(&self) {
        if let Some(programs) = &self.programs {
            programs.end();
        }
    }
}

fn commands() -> MutexGuard<'static, Commands> {
    COMMANDS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Held while a command runs. Nothing else ends what the routes of a command that runs no host have started, and the leases
/// the process holds are never dropped, so the last command to return, also by a panic, ends it.
pub(crate) struct CommandRun(());

impl CommandRun {
    pub(crate) fn begin() -> Self {
        commands().running += 1;
        Self(())
    }
}

impl Drop for CommandRun {
    fn drop(&mut self) {
        let mut commands = commands();
        commands.running -= 1;
        if commands.running == 0 {
            commands.end_programs();
        }
    }
}

/// Ends the programs started by the routes of the commands that run no host, and starts no more of them, for a process that
/// ends while a command still runs. A host's routes are not among them.
pub(crate) fn end_command_programs() {
    commands().end_programs();
}

fn state() -> Option<Arc<State>> {
    STATE.read().unwrap_or_else(PoisonError::into_inner).clone()
}

/// Makes `state` the routes in force. The leases only the previous ones held end once the lock is let go.
fn put(state: Arc<State>) {
    let previous = STATE
        .write()
        .unwrap_or_else(PoisonError::into_inner)
        .replace(state);
    drop(previous);
}

/// [`put`], with the process's network marked as opening in the same step, so the opening the network waits for is always
/// that of the routes in force, also when two hosts of one process start at once. An opening whose routes were replaced is
/// given up, and by then the network waits for another.
fn put_opening(state: Arc<State>) -> PendingInstall {
    let mut installed = STATE.write().unwrap_or_else(PoisonError::into_inner);
    let pending = canoa::network::install_pending();
    let previous = installed.replace(state);
    drop(installed);
    drop(previous);
    pending
}

fn failure(route: &str, kind: FailureKind, why: impl Into<String>) -> RouteFailure {
    RouteFailure {
        route: route.to_owned(),
        kind,
        why: why.into(),
    }
}

/// The host variables a route's settings name, as its provider's `secrets` say, that are set, and the secrets of the host's store
/// its `secret_refs` name, that the store holds (under the secret's id).
fn variables_of(info: &RouteInfo, settings: &Value) -> Vec<HostVariable> {
    let named = info
        .secrets
        .iter()
        .filter_map(|key| settings.get(key)?.as_str())
        .filter_map(|name| Some(HostVariable::new(name, std::env::var(name).ok()?)));
    let stored = info
        .secret_refs
        .iter()
        .filter_map(|key| settings.get(key)?.as_str())
        .filter_map(|id| {
            Some(HostVariable::new(
                id,
                crate::stored_secrets::get(id)?.as_str(),
            ))
        });
    named.chain(stored).collect()
}

/// What the lease of a route is, as the pool keys it: equal keys are one lease.
fn lease_key(provider: &str, settings: &Value, variables: &[HostVariable]) -> String {
    let mut hash = Sha256::new();
    for variable in variables {
        hash.update(variable.name.as_bytes());
        hash.update([0]);
        hash.update(variable.value.expose().as_bytes());
        hash.update([0]);
    }
    format!(
        "{provider}\n{settings}\n{}",
        data_encoding::HEXLOWER.encode(&hash.finalize())
    )
}

/// Who names a route, for the sentence that says a reference found nothing: `scope` is `host`, `account:ID` or `session:N`.
fn named_by(state: &State, scope: &str) -> String {
    if let Some(id) = scope.strip_prefix("account:") {
        return match state.names_of_ids.get(id) {
            Some(account) => format!("the account {account}"),
            None => format!("the account {id}"),
        };
    }
    if scope.starts_with("session:") {
        return "a session's profile or account".to_owned();
    }
    "the host".to_owned()
}

/// The provider and settings of the route `name`: a table of `[network.routes]` (whichever layer of the configuration wrote it),
/// `system` and `direct` with none, or a route a provider discovers on this computer. A reference that none of them answers is an
/// error that says who named it; no other route stands in for it.
fn definition(state: &State, name: &str, scope: &str) -> Result<(String, Value), RouteFailure> {
    if let Some(route) = state.routes.get(name) {
        return Ok((route.provider.clone(), route.settings.clone()));
    }
    if name == SYSTEM_ROUTE || name == DIRECT_ROUTE {
        return Ok((name.to_owned(), Value::Object(serde_json::Map::new())));
    }
    if let Some(found) = state
        .catalog()
        .discovered()
        .into_iter()
        .find(|found| found.id == name)
    {
        return Ok((found.provider, found.settings));
    }
    Err(failure(
        name,
        FailureKind::Settings,
        format!(
            "{} names it, and no configuration layer and no discovery defines it",
            named_by(state, scope)
        ),
    ))
}

/// The request a lease of `name` is opened or judged with.
fn request_of(state: &State, scope: &str, info: &RouteInfo, settings: &Value) -> OpenRequest {
    let mut request = OpenRequest::new(scope);
    request.variables = variables_of(info, settings);
    request.base_dir.clone_from(&state.base_dir);
    request
}

/// The lease of `name`, opened now or found.
fn held(state: &State, name: &str, scope: &str) -> Result<Arc<Held>, RouteFailure> {
    held_with(state, name, scope, None, None)
}

/// [`held`] with the answer the person gave to the route's unlock, which a route that asks for one needs: without it the route is
/// refused before anything starts, so the host's own use and an account's can never open it. `through` is what the thread the
/// provider opens on reaches the network by and how long it is waited for; none is the process's and `open_seconds`.
fn held_with(
    state: &State,
    name: &str,
    scope: &str,
    unlock: Option<&Zeroizing<String>>,
    through: Option<(Arc<Network>, Duration)>,
) -> Result<Arc<Held>, RouteFailure> {
    let (provider, settings) = definition(state, name, scope)?;
    let definition = state.made_of(&provider, &settings);
    let route = state
        .catalog()
        .instance(&provider, &settings)
        .map_err(|why| failure(name, FailureKind::Settings, why))?;
    let info = route
        .describe()
        .map_err(|error| failure(name, FailureKind::Settings, error.to_string()))?;
    let asks = info.unlock.is_some();
    if asks && unlock.is_none() {
        return Err(failure(
            name,
            FailureKind::Settings,
            "it asks to be unlocked, and nobody has unlocked it on this connection",
        ));
    }
    let mut request = request_of(state, scope, &info, &settings);
    request.unlock = unlock.map(|answer| Secret::new(String::clone(answer)));
    let mut key = lease_key(&provider, &settings, &request.variables);
    key.push('\n');
    key.push_str(&state.options_text());
    // A lease that is a session's own, or that one connection unlocked, is found only by its own scope.
    if info.sharing == Sharing::PerSession || asks {
        key.push('\n');
        key.push_str(scope);
    }
    let open_leases = || {
        let mut held = HELD.lock().unwrap_or_else(PoisonError::into_inner);
        let held = held.get_or_insert_with(HashMap::new);
        held.retain(|_, each| each.strong_count() > 0);
        // What one connection unlocked is opened again with each answer: the lease of an earlier answer may be revoked.
        if !asks && let Some(found) = held.get(&key).and_then(Weak::upgrade) {
            return Ok(found);
        }
        Err(held.len())
    };
    let full = |open: usize| state.max_leases.is_some_and(|max| open >= max);
    let mut shared = open_leases();
    if shared.as_ref().is_err_and(|open| full(*open)) {
        // An account that moved to another route may still hold the lease of its old one.
        state.let_go();
        shared = open_leases();
    }
    match shared {
        Ok(found) => return Ok(pinned(state, scope, found)),
        Err(open) if full(open) => {
            return Err(failure(
                name,
                FailureKind::Unreachable,
                "[network] max_leases leases are open already",
            ));
        }
        Err(_) => {}
    }
    if !state.startup.may_open(&key) {
        return Err(failure(
            name,
            FailureKind::Timeout,
            "it is still opening from earlier attempts, none of which has ended",
        ));
    }
    let (through, wait) = match through {
        Some((network, wait)) => (Some(network), wait),
        None => (None, Duration::from_secs(state.open_seconds)),
    };
    let (sender, receiver) = mpsc::channel();
    let opening = Arc::clone(&route);
    let programs = Arc::clone(&state.startup.programs);
    let inside = Arc::new(());
    let still_inside = Arc::downgrade(&inside);
    std::thread::spawn(move || {
        let _inside = inside;
        programs.keep_what_this_thread_starts();
        let opened = match through {
            Some(network) => canoa::network::within(network, || opening.open(request)),
            None => opening.open(request),
        };
        let _ = sender.send(opened);
    });
    let lease = match receiver.recv_timeout(wait) {
        Ok(Ok(lease)) => lease,
        Ok(Err(error)) => {
            return Err(failure(name, FailureKind::Unreachable, error.to_string()));
        }
        Err(_) => {
            state.startup.left_inside(key, still_inside);
            return Err(failure(
                name,
                FailureKind::Timeout,
                format!("it did not open within {} seconds", state.open_seconds),
            ));
        }
    };
    let reach = lease
        .reach()
        .map_err(|error| failure(name, FailureKind::Unreachable, error.to_string()))?;
    let trust = lease
        .trust()
        .map_err(|error| failure(name, FailureKind::Settings, error.to_string()))?;
    let mut settings = reach
        .settings()
        .map_err(|error| failure(name, FailureKind::Settings, error.to_string()))?;
    if let Some(trust) = trust
        && !trust.roots_pem.trim().is_empty()
    {
        settings.ca_pem = Some(trust.roots_pem);
    }
    settings.send_sole_certificate = state.send_sole_certificate;
    settings.failover = state.failover;
    settings.bad_proxy_ttl = state.bad_proxy_ttl;
    let network = canoa::network::from_settings(&settings)
        .map_err(|error| failure(name, FailureKind::Settings, error.to_string()))?;
    let status = lease.status().unwrap_or_else(|_| LeaseStatus::new("open"));
    let made = Arc::new(Held {
        git_tls: GitTls::for_route(&reach),
        network: Arc::new(network),
        settings,
        status,
        provider,
        // A lease one connection unlocked is its own, whatever the provider says: nobody else may hold it or keep it idle.
        sharing: if asks {
            Sharing::PerSession
        } else {
            info.sharing
        },
        route: name.to_owned(),
        definition,
        _lease: lease,
    });
    let mut held = HELD.lock().unwrap_or_else(PoisonError::into_inner);
    if asks {
        key = format!("{key}\n{:p}", Arc::as_ptr(&made));
    }
    let found = match held
        .get_or_insert_with(HashMap::new)
        .get(&key)
        .and_then(Weak::upgrade)
    {
        // Another caller opened the same lease meanwhile: it is the one to share, and this one ends.
        Some(found) => found,
        None => {
            held.get_or_insert_with(HashMap::new)
                .insert(key, Arc::downgrade(&made));
            made
        }
    };
    drop(held);
    Ok(pinned(state, scope, found))
}

/// `found`, kept by the installed routes when it is for the host or an account: those uses have no end of their own.
fn pinned(state: &State, scope: &str, found: Arc<Held>) -> Arc<Held> {
    if scope == "host" || scope.starts_with("account:") {
        let mut pinned = state.pinned.lock().unwrap_or_else(PoisonError::into_inner);
        let at = pinned
            .iter()
            .position(|pin| Arc::ptr_eq(&pin.held, &found))
            .unwrap_or_else(|| {
                pinned.push(Pin {
                    held: Arc::clone(&found),
                    by_host: false,
                    accounts: BTreeSet::new(),
                });
                pinned.len() - 1
            });
        match scope.strip_prefix("account:") {
            Some(id) => {
                pinned[at].accounts.insert(id.to_owned());
            }
            None => pinned[at].by_host = true,
        }
    }
    found
}

/// A session's hold on the lease of a route: the lease ends with the last hold, or, for a shared one, once the host's idle time has
/// passed after it.
pub(crate) struct Hold {
    held: Option<Arc<Held>>,
    idle: Duration,
}

impl Hold {
    /// Another hold on the same lease.
    fn again(&self) -> Self {
        Self {
            held: self.held.clone(),
            idle: self.idle,
        }
    }
}

impl Drop for Hold {
    fn drop(&mut self) {
        let Some(held) = self.held.take() else {
            return;
        };
        if self.idle.is_zero() || held.sharing != Sharing::Shared {
            return;
        }
        KEPT.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(Arc::clone(&held));
        let idle = self.idle;
        // The timer only names the lease: `KEPT` alone holds it, so what is taken out of there ends at once.
        let named = Arc::downgrade(&held);
        drop(held);
        let spawned = std::thread::Builder::new()
            .name("route-lease-idle".to_owned())
            .spawn(move || {
                std::thread::sleep(idle);
                let mut kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
                if let Some(at) = kept
                    .iter()
                    .position(|each| std::ptr::eq(Arc::as_ptr(each), named.as_ptr()))
                {
                    let let_go = kept.remove(at);
                    drop(kept);
                    drop(let_go);
                }
            });
        if spawned.is_err() {
            let kept = core::mem::take(&mut *KEPT.lock().unwrap_or_else(PoisonError::into_inner));
            drop(kept);
        }
    }
}

/// Makes `config`'s routes the host's, and starts opening the default route, whose network becomes the process's.
///
/// # Errors
///
/// No layer and no discovery defines the default route, or no library offers its provider. What is found only by opening it
/// (a wrong setting, a variable not set, a program that does not start) is what `canoa::network::current` then refuses with.
#[cfg(test)]
pub(crate) fn install(config: &Config) -> Result<(), ConfigError> {
    install_state(config, State::of(config)).map(drop)
}

/// As [`install`], with the route providers of the libraries of the generation in force whenever a route is looked up, and,
/// given where `config` was read from, the route tables and the accounts' routes read again from there when it changes.
///
/// # Errors
///
/// As [`install`].
pub(crate) fn install_following(
    config: &Config,
    generations: &Arc<Generations>,
    store: Option<Arc<dyn ConfigStore>>,
) -> Result<Opening, ConfigError> {
    let opening = install_state(config, State::following(config, Arc::clone(generations)))?;
    follow::follow(store, Some(Arc::clone(generations)));
    Ok(opening)
}

/// The routes of a command that runs no host: what it asks of an account leaves by the route that account names, else by
/// `[network] route`, each opened at its first use. `store` holds the configuration `config` was read from. A process that has
/// routes already keeps them, unless the programs of those routes were ended, as an earlier command's or a stopped host's are.
pub(crate) fn stand_alone(config: &Config, store: Arc<dyn ConfigStore>) {
    let mut commands = commands();
    let before = state();
    if before
        .as_ref()
        .is_some_and(|now| !now.startup.programs.ended())
    {
        return;
    }
    // A lease of those routes has no program left behind it.
    *HELD.lock().unwrap_or_else(PoisonError::into_inner) = None;
    super::reader::install();
    let mut state = State::of(config);
    state.standalone = true;
    commands.programs = Some(Arc::clone(&state.startup.programs));
    put(Arc::new(state));
    if before.is_some_and(|before| !before.standalone) {
        // The stopped host's network may lead through a program that ended with it.
        super::forget_installed();
    }
    follow::follow(Some(store), None);
}

fn install_state(config: &Config, state: State) -> Result<Opening, ConfigError> {
    let network = &config.network;
    let state = Arc::new(state);
    let endpoints = network.endpoints.clone();
    // A name no route answers to, or a provider no library offers, is known without opening anything: it stops the start,
    // and leaves the routes in force as they are.
    let refused = |what: String| ConfigError::Invalid { entry: None, what };
    let (provider, settings) = definition(&state, &state.default, "host")
        .map_err(|error| refused(format!("[network]: {error}")))?;
    state
        .catalog()
        .instance(&provider, &settings)
        .map_err(|why| {
            let name = &state.default;
            refused(if state.routes.contains_key(name) {
                format!("[network.routes.{name}]: {why}")
            } else {
                format!("[network]: route {name}: {why}")
            })
        })?;
    follow::follow(None, None);
    *HELD.lock().unwrap_or_else(PoisonError::into_inner) = None;
    super::reader::install();
    super::session::registry().set_idle(Duration::from_secs(network.idle_seconds.unwrap_or(0)));
    // The host's route is opened on a thread of its own, so nothing that does not need it waits for it. What does need it
    // waits in `canoa::network::current`, and is refused when it does not open: it never leaves by another route.
    let pending = put_opening(Arc::clone(&state));
    let opening = Arc::clone(&state);
    let dispatch = tracing::dispatcher::get_default(Clone::clone);
    let spawned = std::thread::Builder::new()
        .name("canoa-default-route".to_owned())
        .spawn(move || {
            tracing::dispatcher::with_default(&dispatch, || {
                startup::open(&opening, &endpoints, pending);
            });
        });
    // Without a thread, `pending` is dropped with the closure, which refuses everything.
    if let Err(error) = spawned {
        tracing::warn!("no thread to open the default route on: {error}");
    }
    Ok(Opening(Arc::clone(&state.startup)))
}

impl State {
    fn of(config: &Config) -> Self {
        Self::over(config, RouteCatalog::of(config))
    }

    /// The state of `config`'s routes over the route providers of the generation in force.
    fn following(config: &Config, generations: Arc<Generations>) -> Self {
        Self::with(
            config,
            Providers::Following(Following::new(generations, |generation| {
                Arc::new(RouteCatalog::from_arcs(generation.libraries()))
            })),
        )
    }

    /// The state of `config`'s routes over `catalog`'s providers.
    fn over(config: &Config, catalog: RouteCatalog) -> Self {
        Self::with(config, Providers::Fixed(Arc::new(catalog)))
    }

    fn with(config: &Config, providers: Providers) -> Self {
        let network = &config.network;
        Self {
            routes: network.routes.clone(),
            default: network.default_route().to_owned(),
            providers,
            base_dir: config.network.base_dir.clone(),
            idle: Duration::from_secs(network.idle_seconds.unwrap_or(0)),
            pinned: Arc::default(),
            host: Arc::default(),
            startup: Arc::default(),
            standalone: false,
            open_seconds: network.open_seconds.unwrap_or(OPEN_SECONDS),
            max_leases: network.max_leases,
            send_sole_certificate: network.send_sole_certificate.unwrap_or(false),
            failover: network.failover,
            bad_proxy_ttl: network.bad_proxy_ttl.map(Duration::from_secs),
            accounts: config
                .accounts
                .values()
                .filter_map(|account| Some((account.id.clone(), account.route.clone()?)))
                .collect(),
            names_of_ids: config
                .accounts
                .iter()
                .map(|(name, account)| (account.id.clone(), name.clone()))
                .collect(),
        }
    }
}

/// The routes that answer for the route `name`, which was asked for.
fn asked(name: &str) -> Result<Arc<State>, RouteFailure> {
    follow::latest()
        .map_err(|why| failure(name, FailureKind::Settings, why))?
        .ok_or_else(|| failure(name, FailureKind::Settings, "the host has no routes"))
}

/// The routes as last read, for what only describes them: a call that opens a network refuses a canoa.cfg that cannot be read.
fn known() -> Option<Arc<State>> {
    follow::latest().unwrap_or_else(|_| state())
}

/// The network of the route `route`, or the host's when `None`.
///
/// # Errors
///
/// The host has no such route, or it does not open.
pub(crate) fn network(route: Option<&str>) -> Result<Arc<Network>, RouteFailure> {
    match route {
        None => {
            let network = canoa::network::current();
            match host_refusal(&network) {
                Some(failure) => Err(failure),
                None => Ok(network),
            }
        }
        Some(name) => {
            let state = asked(name)?;
            Ok(Arc::clone(&held(&state, name, "host")?.network))
        }
    }
}

/// Why `network`, the process's, refuses everything, when that is because the host's route did not open.
fn host_refusal(network: &Network) -> Option<RouteFailure> {
    network.refusal()?;
    host_refused()
}

/// Opens routes by name for as long as it lives: the installed ones, or `config`'s in a process that installed none.
pub(crate) fn opener(
    config: &Config,
) -> impl Fn(&str) -> Result<Arc<Network>, RouteFailure> + use<> {
    let state =
        follow::latest().map(|latest| latest.unwrap_or_else(|| Arc::new(State::of(config))));
    move |name| {
        let state = state
            .as_ref()
            .map_err(|why| failure(name, FailureKind::Settings, why.clone()))?;
        Ok(Arc::clone(&held(state, name, "host")?.network))
    }
}

/// The route `route` opened for the session `scope` names, or the host's when `None`, as a session's network is made from it. The
/// lease lasts as long as the [`Resolved`](super::session::Resolved) it is returned in.
///
/// # Errors
///
/// The host has no such route, or it does not open, in words for the session's report.
pub(crate) fn resolve(
    route: Option<&str>,
    scope: &str,
) -> Result<super::session::Resolved, String> {
    let Some(name) = route else {
        let network = canoa::network::current();
        if let Some(failure) = host_refusal(&network) {
            return Err(failure.to_string());
        }
        return Ok(super::session::Resolved::of(
            network,
            super::installed_settings(),
        ));
    };
    let state = asked(name).map_err(|error| error.to_string())?;
    resolve_in(&state, name, scope)
}

/// [`resolve`] for the route `name` of `state`.
fn resolve_in(state: &State, name: &str, scope: &str) -> Result<super::session::Resolved, String> {
    resolve_with(state, name, scope, None)
}

/// [`resolve_in`] with the answer to the route's unlock.
fn resolve_with(
    state: &State,
    name: &str,
    scope: &str,
    unlock: Option<&Zeroizing<String>>,
) -> Result<super::session::Resolved, String> {
    let held = held_with(state, name, scope, unlock, None).map_err(|error| error.to_string())?;
    let mut resolved =
        super::session::Resolved::of(Arc::clone(&held.network), held.settings.clone());
    resolved.per_session = held.sharing == Sharing::PerSession;
    resolved.hold = Some(Hold {
        held: Some(held),
        idle: state.idle,
    });
    Ok(resolved)
}

/// [`resolve`] for a session started on the connection `owner` names (none when the client named none): a route that asks to be
/// unlocked opens only through the lease that connection unlocked, and the host's own and an account's use of it stays refused.
///
/// # Errors
///
/// The host has no such route, it does not open, or it asks to be unlocked and this connection has not unlocked it.
pub(crate) fn resolve_owned(
    route: Option<&str>,
    scope: &str,
    owner: Option<&unlocks::Owner>,
) -> Result<super::session::Resolved, String> {
    let Some(name) = route else {
        return resolve(None, scope);
    };
    let state = asked(name).map_err(|error| error.to_string())?;
    resolve_owned_in(&state, name, scope, owner)
}

/// [`resolve_owned`] for the route `name` of `state`.
fn resolve_owned_in(
    state: &State,
    name: &str,
    scope: &str,
    owner: Option<&unlocks::Owner>,
) -> Result<super::session::Resolved, String> {
    match owner {
        Some(owner) if asks_unlock_in(state, name) => unlocks::resolve_for(state, owner, name),
        _ => resolve_in(state, name, scope),
    }
}

/// Whether the route `name` of `state` asks the person to unlock it.
fn asks_unlock_in(state: &State, name: &str) -> bool {
    definition(state, name, "host")
        .ok()
        .and_then(|(provider, settings)| state.catalog().instance(&provider, &settings).ok())
        .and_then(|route| route.describe().ok())
        .is_some_and(|info| info.unlock.is_some())
}

/// The route the account whose id is `id` names, when it names one.
///
/// # Errors
///
/// canoa.cfg has changed and cannot be read.
pub(crate) fn account_route(id: &str) -> Result<Option<String>, String> {
    Ok(follow::latest()?.and_then(|state| state.accounts.get(id).cloned()))
}

/// The name of the route the host leaves by. It does not change while the process runs, and it is not read again here: reading
/// canoa.cfg asks for it.
pub(crate) fn host_route_name() -> String {
    state().map_or_else(|| SYSTEM_ROUTE.to_owned(), |state| state.default.clone())
}

/// The name of the route the account whose id is `id` leaves by: the one it names, else the host's.
pub(crate) fn account_route_id(id: &str) -> String {
    known()
        .and_then(|state| state.accounts.get(id).cloned())
        .unwrap_or_else(host_route_name)
}

/// Whether the account identified by `id` names a route of its own.
pub(crate) fn account_has_route(id: &str) -> bool {
    known().is_some_and(|state| state.accounts.contains_key(id))
}

/// Whether the person lets calls made for `scope` (`host`, `account:NAME`, `session:ID`) ask for the route `name` as an egress: it is a
/// table of `[network.routes]` whose `share_with` names the scope. `system` and `direct` have no table, so they are never shared.
pub(crate) fn shared_with(name: &str, scope: &str) -> bool {
    // A canoa.cfg that cannot be read shares nothing: it may be taking the share back.
    follow::latest().ok().flatten().is_some_and(|state| {
        let Some(route) = state.routes.get(name) else {
            return false;
        };
        // A scope names an account by its id and canoa.cfg by its name: either may be written.
        let by_name = scope
            .strip_prefix("account:")
            .and_then(|id| state.names_of_ids.get(id))
            .map(|account| format!("account:{account}"));
        route.shared_with(scope) || by_name.is_some_and(|scope| route.shared_with(&scope))
    })
}

/// What the provider of the route `name` is, for a sentence that says where requests leave by.
pub(crate) fn provider_of(name: &str) -> Option<String> {
    let state = known()?;
    definition(&state, name, "host")
        .ok()
        .map(|(provider, _)| provider)
}

/// What the page says of a route: whether it opens, and what its lease is doing.
#[derive(Debug, Clone)]
pub(crate) struct Standing {
    /// How many leases of this route are open.
    pub(crate) leases: usize,
    /// What the last one says it is doing.
    pub(crate) status: Option<String>,
    /// What is wrong with its settings now.
    pub(crate) problems: Vec<String>,
}

/// How the route `name` of `config` stands, judged with nothing started.
pub(crate) fn standing(catalog: &RouteCatalog, config: &Config, name: &str) -> Standing {
    let (provider, settings) = match config.network.routes.get(name) {
        Some(route) => (route.provider.clone(), route.settings.clone()),
        None => (name.to_owned(), Value::Object(serde_json::Map::new())),
    };
    let problems = problems_of(catalog, config, &provider, &settings);
    let held = HELD.lock().unwrap_or_else(PoisonError::into_inner);
    let open: Vec<Arc<Held>> = held
        .iter()
        .flat_map(HashMap::values)
        .filter_map(Weak::upgrade)
        .filter(|each| each.provider == provider)
        .collect();
    Standing {
        leases: open.len(),
        status: open.last().map(|each| each.status.description.clone()),
        problems,
    }
}

/// What judging the provider `provider` with `settings` finds wrong; a route that cannot be made at all is one problem.
pub(crate) fn problems_of(
    catalog: &RouteCatalog,
    config: &Config,
    provider: &str,
    settings: &Value,
) -> Vec<String> {
    problems_in(catalog, config, "host", provider, settings)
}

/// [`problems_of`] for the lease of `scope` (`host`, `account:NAME`, `session:ID`): the provider judges the same settings for the
/// user that would hold the lease.
fn problems_in(
    catalog: &RouteCatalog,
    config: &Config,
    scope: &str,
    provider: &str,
    settings: &Value,
) -> Vec<String> {
    let route = match catalog.instance(provider, settings) {
        Ok(route) => route,
        Err(why) => return vec![why],
    };
    let info = match route.describe() {
        Ok(info) => info,
        Err(error) => return vec![error.to_string()],
    };
    let mut request = OpenRequest::new(scope);
    request.variables = variables_of(&info, settings);
    request.base_dir = config.network.base_dir.clone();
    // A route that asks for an unlock is judged without the answer: whether it can be unlocked is the person's to try on a
    // connection, and the settings are what is judged here.
    match route.check(request) {
        Ok(checked) => checked.problems,
        Err(error) => vec![error.to_string()],
    }
}

/// What is wrong with the route called `name` for the user of `scope`, judged by its provider with nothing started: the route
/// is a table of `[network.routes]`, `system`, `direct` or one a provider finds. Empty means it can be opened. A name that none of
/// them answers is one problem, which says so.
pub(crate) fn problems_of_named(
    catalog: &RouteCatalog,
    config: &Config,
    name: &str,
    scope: &str,
) -> Vec<String> {
    let Some((provider, settings)) = named_definition(catalog, config, name) else {
        return vec![format!("no route called {name}")];
    };
    problems_in(catalog, config, scope, &provider, &settings)
}

/// The provider and settings of the route `name` of `config`: a table of `[network.routes]`, `system` or `direct`, or a route a
/// provider of `catalog` finds on this computer.
fn named_definition(
    catalog: &RouteCatalog,
    config: &Config,
    name: &str,
) -> Option<(String, Value)> {
    if let Some(route) = config.network.routes.get(name) {
        return Some((route.provider.clone(), route.settings.clone()));
    }
    if name == SYSTEM_ROUTE || name == DIRECT_ROUTE {
        return Some((name.to_owned(), Value::Object(serde_json::Map::new())));
    }
    catalog
        .discovered()
        .into_iter()
        .find(|found| found.id == name)
        .map(|found| (found.provider, found.settings))
}

/// Whether the route `name` of `config` asks the person to unlock it before it opens.
pub(crate) fn asks_unlock(catalog: &RouteCatalog, config: &Config, name: &str) -> bool {
    named_definition(catalog, config, name)
        .and_then(|(provider, settings)| catalog.instance(&provider, &settings).ok())
        .and_then(|route| route.describe().ok())
        .is_some_and(|info| info.unlock.is_some())
}

/// The failure of using a route that asks to be unlocked where no connection could have unlocked it.
pub(crate) fn locked_without_a_connection(name: &str) -> RouteFailure {
    failure(
        name,
        FailureKind::Settings,
        "it asks to be unlocked, and this request came on no connection that could have",
    )
}

/// The network of the route `name`, for the connection `owner` names: the lease that connection unlocked when the route asks to be
/// unlocked, else the route as the host opens it.
///
/// # Errors
///
/// The route asks to be unlocked and this connection has not unlocked it, or it does not open.
pub(crate) fn network_for(
    catalog: &RouteCatalog,
    config: &Config,
    name: &str,
    owner: &unlocks::Owner,
) -> Result<Arc<Network>, RouteFailure> {
    if asks_unlock(catalog, config, name) {
        return unlocks::network_of(config, catalog, owner, name).ok_or_else(|| {
            failure(
                name,
                FailureKind::Settings,
                "it asks to be unlocked, and nobody has unlocked it as it is now on this connection",
            )
        });
    }
    network(Some(name))
}

/// The routes of `config`'s host as the page lists them, in order: `system` and `direct`, then the person's.
pub(crate) fn names(config: &Config) -> Vec<String> {
    [SYSTEM_ROUTE, DIRECT_ROUTE]
        .into_iter()
        .map(str::to_owned)
        .chain(config.network.routes.keys().cloned())
        .collect()
}

/// What a person reads in the descriptions of the routes the host offers, for the test that holds each has a Spanish word.
#[cfg(test)]
pub(crate) fn shown_texts() -> std::collections::BTreeSet<String> {
    use batey_net::route::NetworkRoute as _;
    use batey_net::routes::{DirectSettings, ManualSettings, PacSettings, SystemSettings};
    use canoa::texts::of_settings;
    let mut shown = std::collections::BTreeSet::new();
    for info in [
        SystemRoute::from(SystemSettings::default()).describe(),
        DirectRoute::from(DirectSettings::default()).describe(),
        ManualRoute::from(ManualSettings::default()).describe(),
        PacRoute::from(PacSettings::default()).describe(),
        CommandRoute::from(command::CommandSettings::default()).describe(),
    ] {
        let info = info.expect("described");
        shown.insert(info.title);
        shown.extend(info.description);
    }
    shown.extend(of_settings::<SystemSettings>());
    shown.extend(of_settings::<DirectSettings>());
    shown.extend(of_settings::<ManualSettings>());
    shown.extend(of_settings::<PacSettings>());
    shown.extend(of_settings::<command::CommandSettings>());
    shown
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod named_tests;

#[cfg(test)]
mod leases_tests;

#[cfg(test)]
pub(crate) mod discovery_tests;
