//! The host's own route, opened beside the start and tried again until it opens: a computer that wakes before its VPN, or a
//! secret store still locked, is no reason to start the host again.

#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "locks, threads and the clock are std's"
)]

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::{Duration, Instant};

use batey_net::network::Network;
use batey_net::settings::NetworkSettings;
use canoa::network::{GitTls, PendingInstall};

use super::command::Programs;
use super::{FailureKind, Held, RouteFailure, STATE, State, failure, follow, held_with, state};

/// The pause before the second attempt; each one after a failure is twice the one before, up to [`LONGEST_PAUSE`].
const FIRST_PAUSE: Duration = Duration::from_secs(2);
const LONGEST_PAUSE: Duration = Duration::from_secs(60);
/// The least time between the starts of two attempts, however often the setup moves.
const SHORTEST_PAUSE: Duration = Duration::from_secs(1);
/// How often a waiting attempt looks for a reason to try at once.
const GLANCE: Duration = Duration::from_millis(100);
/// How often canoa.cfg is read for a change nobody announced, as a hand edit is.
const REREAD: Duration = Duration::from_secs(2);
/// How many opens of one lease may be inside a provider that does not answer before another waits for [`OVERDUE_PAUSE`]: each
/// keeps a thread.
const MOST_OVERDUE: usize = 8;
const OVERDUE_PAUSE: Duration = Duration::from_mins(10);

/// When the caller of an open stopped waiting, and a mark that lives while the open is inside its provider.
type Overdue = (Instant, Weak<()>);

/// How the opening of the host's route stands, shared by the installed routes and the ones read again after them.
#[derive(Debug, Default)]
pub(super) struct Startup {
    /// Why the route is not open; none while the first attempt is in time, and once it opens.
    refused: Mutex<Option<RouteFailure>>,
    /// The host was stopped: no more attempts.
    stopped: AtomicBool,
    /// The programs its routes started.
    pub(super) programs: Arc<Programs>,
    /// The opens whose caller stopped waiting, by the key of their lease.
    overdue: Mutex<HashMap<String, Vec<Overdue>>>,
}

impl Startup {
    /// Whether another open of the lease `key` may start, for the ones still inside the provider.
    pub(super) fn may_open(&self, key: &str) -> bool {
        let mut overdue = self.overdue.lock().unwrap_or_else(PoisonError::into_inner);
        overdue.retain(|_, opens| {
            opens.retain(|(_, inside)| inside.strong_count() > 0);
            !opens.is_empty()
        });
        overdue.get(key).is_none_or(|opens| {
            opens.len() < MOST_OVERDUE
                || opens
                    .last()
                    .is_none_or(|(since, _)| since.elapsed() >= OVERDUE_PAUSE)
        })
    }

    /// Records an open of the lease `key` that nobody waits for any more.
    pub(super) fn left_inside(&self, key: String, inside: Weak<()>) {
        self.overdue
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(key)
            .or_default()
            .push((Instant::now(), inside));
    }
}

/// Why the host's own route is not open, when it is not and is tried again.
pub(crate) fn host_refused() -> Option<RouteFailure> {
    state()?
        .startup
        .refused
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

/// The opening of the route one host installed, which that host's stop ends. A process may run a second host, whose routes are
/// the installed ones by then: its opening is its own to end.
#[derive(Debug)]
pub(crate) struct Opening(pub(super) Arc<Startup>);

impl Opening {
    /// Ends the attempts to open the route: a host that was stopped starts nothing more.
    pub(crate) fn stop_retrying(&self) {
        self.0.stopped.store(true, Ordering::SeqCst);
    }

    /// Ends the programs this host's routes started. The process's routes hold their leases, which an ending process never
    /// drops.
    pub(crate) fn end_programs(&self) {
        self.0.programs.end();
    }
}

/// The lease of the host's route, and the settings and network made of it.
type Opened = (Arc<Held>, NetworkSettings, Network);

/// What one attempt came to.
struct Attempt {
    /// [`State::definition_text`] of the route it was made from.
    definition: String,
    opened: Result<Opened, RouteFailure>,
}

/// The host's route, opened, and the network made of it. What opening asks of the network (the store of a secret the route
/// names, its provider) leaves by `before`, the system's: it would otherwise wait for this very route.
fn host_route(
    state: &State,
    endpoints: &[String],
    before: &Arc<Network>,
) -> Result<Opened, RouteFailure> {
    canoa::network::within(Arc::clone(before), || {
        // An open that comes after `open_seconds` is still taken into use; one slower than a whole pause is let go.
        let wait = Duration::from_secs(state.open_seconds).saturating_add(LONGEST_PAUSE);
        let through = Some((Arc::clone(before), wait));
        let host = held_with(state, &state.default, "host", None, through)?;
        let mut settings = host.settings.clone();
        settings.endpoints = endpoints.to_vec();
        let installed = canoa::network::from_settings(&settings)
            .map_err(|error| failure(&state.default, FailureKind::Settings, error.to_string()))?;
        Ok((host, settings, installed))
    })
}

/// Opens the route of `state` on a thread of its own and sends what came of it to `results`.
fn attempt(state: Arc<State>, endpoints: &[String], results: &Sender<Attempt>) {
    let definition = state.definition_text(&state.default);
    let endpoints = endpoints.to_vec();
    let sender = results.clone();
    let dispatch = tracing::dispatcher::get_default(Clone::clone);
    let spawned = std::thread::Builder::new()
        .name("canoa-route-attempt".to_owned())
        .spawn({
            let (state, definition) = (Arc::clone(&state), definition.clone());
            move || {
                tracing::dispatcher::with_default(&dispatch, || {
                    let before = Arc::new(canoa::network::system());
                    let opened = host_route(&state, &endpoints, &before);
                    let _ = sender.send(Attempt { definition, opened });
                });
            }
        });
    if let Err(error) = spawned {
        let why = format!("no thread to open it on: {error}");
        let _ = results.send(Attempt {
            definition,
            opened: Err(failure(&state.default, FailureKind::Unreachable, why)),
        });
    }
}

/// Opens the host's route and installs its network as the process's. While it does not open, everything that needs it is
/// refused with why, and it is tried again: after a pause that grows, and at once when the setup moves (a store unlocked) or
/// the route's definition changes. Returns once it is open, once other routes are installed, or once the host is stopped.
pub(super) fn open(installed: &Arc<State>, endpoints: &[String], pending: PendingInstall) {
    let (results, attempts) = mpsc::channel();
    let mut pending = Some(pending);
    let mut latest = Arc::clone(installed);
    let mut pause = FIRST_PAUSE;
    let mut noticed = crate::setup::generation();
    loop {
        let definition = latest.definition_text(&latest.default);
        let seen = crate::setup::generation();
        let started = Instant::now();
        tracing::debug!(route = %latest.default, "startup default route opening");
        // An answer of "no such secret" kept from the last attempt would outlast the unlock that changes it.
        crate::stored_secrets::forget_missing();
        attempt(Arc::clone(&latest), endpoints, &results);
        // A store has no bound on how long it takes to answer: what waits for the route is refused after one.
        let limit = Duration::from_secs(latest.open_seconds).saturating_add(Duration::from_secs(1));
        let mut overdue = false;
        let mut failed = None;
        let mut read = Instant::now();
        loop {
            let done = attempts.recv_timeout(GLANCE).ok();
            if installed.startup.stopped.load(Ordering::SeqCst) || !is_installed(installed) {
                return;
            }
            match done {
                Some(done) if done.definition != definition => {
                    // Made from a definition canoa.cfg no longer has.
                    latest.let_go();
                }
                Some(Attempt {
                    opened: Ok(opened), ..
                }) => {
                    install(installed, opened, pending.take());
                    tracing::debug!(route = %latest.default, "startup default route open");
                    return;
                }
                Some(Attempt {
                    opened: Err(error), ..
                }) => {
                    refuse(installed, error, &mut pending);
                    failed = Some(Instant::now());
                }
                None => {}
            }
            if failed.is_none() && !overdue && started.elapsed() >= limit {
                overdue = true;
                let why = format!("it did not open within {} seconds", latest.open_seconds);
                let late = failure(&latest.default, FailureKind::Timeout, why);
                refuse(installed, late, &mut pending);
            }
            let generation = crate::setup::generation();
            if generation != noticed || read.elapsed() >= REREAD {
                noticed = generation;
                read = Instant::now();
                // A definition may ask a provider, so it is made again only for routes read anew.
                if let Ok(Some(next)) = follow::latest()
                    && !Arc::ptr_eq(&next, &latest)
                {
                    latest = next;
                    if latest.definition_text(&latest.default) != definition {
                        pause = FIRST_PAUSE;
                        break;
                    }
                }
            }
            let moved = generation != seen && started.elapsed() >= SHORTEST_PAUSE;
            if failed.is_some_and(|at: Instant| moved || at.elapsed() >= pause) {
                pause = pause.saturating_mul(2).min(LONGEST_PAUSE);
                break;
            }
        }
    }
}

/// Whether the routes of `installed` are still the process's.
fn is_installed(installed: &State) -> bool {
    state().is_some_and(|now| Arc::ptr_eq(&now.host, &installed.host))
}

/// Records why the route of `installed` is not open and refuses everything that needs it with those words.
fn refuse(installed: &State, mut error: RouteFailure, pending: &mut Option<PendingInstall>) {
    let why = error.why.trim_end_matches('.');
    error.why = format!("{why}; {} keeps trying", canoa::brand::NAME);
    let message = format!("network: {error}");
    // Held so that routes installed meanwhile wait, and their pending network replaces this one. Only the swap is made
    // under it: what it takes out of use ends once it is let go.
    let now = STATE.read().unwrap_or_else(PoisonError::into_inner);
    if !now
        .as_ref()
        .is_some_and(|now| Arc::ptr_eq(&now.host, &installed.host))
    {
        return;
    }
    let before = installed
        .startup
        .refused
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .replace(error.clone());
    if before.as_ref() == Some(&error) {
        return;
    }
    let previous = match pending.take() {
        Some(pending) => pending.fail(message),
        None => canoa::network::install(Network::refused(message), GitTls::System),
    };
    drop(now);
    drop(previous);
    tracing::warn!("the default route did not open: {error}");
}

/// Makes what was opened the host's route and the process's network.
fn install(installed: &State, opened: Opened, pending: Option<PendingInstall>) {
    let (host, settings, network) = opened;
    let git_tls = host.git_tls;
    let now = STATE.read().unwrap_or_else(PoisonError::into_inner);
    if !now
        .as_ref()
        .is_some_and(|now| Arc::ptr_eq(&now.host, &installed.host))
    {
        return;
    }
    let spare = installed.host.set(host);
    *installed
        .startup
        .refused
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = None;
    super::super::set_installed(settings);
    let previous = match pending {
        Some(pending) => pending.finish(network, git_tls),
        None => canoa::network::install(network, git_tls),
    };
    drop(now);
    drop((previous, spare));
}
