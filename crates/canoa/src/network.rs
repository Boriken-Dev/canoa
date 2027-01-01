//! Canoa's process network and the network a call uses on its thread.

use alloc::string::String;
use alloc::sync::Arc;
use core::cell::RefCell;
use core::fmt;
use std::sync::{Condvar, Mutex, PoisonError, RwLock};

use batey_net::network::Network;
use batey_net::route::Reach;
use batey_net::settings::{NetworkError, NetworkSettings};
use coqui_syshttp::Resolver;
use coqui_syshttp::tls::TlsBuilder;

#[cfg(feature = "test-guard")]
pub mod guard;

type InstalledNetwork = (Arc<Network>, GitTls);

/// The TLS backend git uses on Windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GitTls {
    /// Use Windows certificate verification, trust and client certificates.
    #[default]
    System,
    /// Use git's own TLS backend and certificate settings.
    Git,
}

impl GitTls {
    /// Reads the choice from a route whose settings have been checked.
    #[must_use]
    pub fn for_route(reach: &Reach) -> Self {
        if reach.git_tls.as_deref() == Some("git") {
            Self::Git
        } else {
            Self::System
        }
    }
}

enum Installed {
    /// No network has been installed yet; lazily initialized to [`Network::system`] on first use.
    Unset(Option<InstalledNetwork>),
    /// A network installed and ready.
    Ready(InstalledNetwork),
    /// A default route is opening in the background; [`current`] waits until it resolves.
    Pending(Arc<PendingGate>),
}

enum PendingOutcome {
    Waiting,
    Done(InstalledNetwork),
    Superseded,
}

struct PendingGate {
    state: Mutex<PendingOutcome>,
    done: Condvar,
}

impl PendingGate {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(PendingOutcome::Waiting),
            done: Condvar::new(),
        })
    }

    fn resolve(&self, network: InstalledNetwork) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if matches!(*state, PendingOutcome::Waiting) {
            *state = PendingOutcome::Done(network);
            self.done.notify_all();
        }
    }

    fn supersede(&self) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if matches!(*state, PendingOutcome::Waiting) {
            *state = PendingOutcome::Superseded;
            self.done.notify_all();
        }
    }

    fn wait(&self) -> Option<InstalledNetwork> {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            match &*state {
                PendingOutcome::Waiting => {
                    state = self
                        .done
                        .wait(state)
                        .unwrap_or_else(PoisonError::into_inner);
                }
                PendingOutcome::Done(network) => return Some(network.clone()),
                PendingOutcome::Superseded => return None,
            }
        }
    }
}

/// Handle to a process network currently opening on another thread, returned by [`install_pending`].
///
/// While this handle is open, callers of [`current`] wait rather than falling back to the system's
/// network. Dropping the handle without calling [`finish`](Self::finish) or [`fail`](Self::fail) installs a
/// refusing network so no waiter hangs and no traffic leaves by another route.
pub struct PendingInstall {
    gate: Arc<PendingGate>,
    finished: bool,
}

impl fmt::Debug for PendingInstall {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PendingInstall")
            .field("finished", &self.finished)
            .finish_non_exhaustive()
    }
}

impl PendingInstall {
    /// Installs `network` as the process's network and wakes every caller waiting on [`current`].
    pub fn finish(mut self, network: Network, git_tls: GitTls) -> Arc<Network> {
        self.finished = true;
        let network = (Arc::new(network), git_tls);
        self.complete(network.clone());
        network.0
    }

    /// Marks the pending route failed with `reason`, installing a refusing network and waking every waiter so
    /// no request leaves by another route.
    pub fn fail(mut self, reason: impl Into<String>) -> Arc<Network> {
        self.finished = true;
        let refused = Arc::new(Network::refused(reason));
        self.complete((Arc::clone(&refused), GitTls::System));
        refused
    }

    fn complete(&self, network: InstalledNetwork) {
        let mut slot = CURRENT.write().unwrap_or_else(PoisonError::into_inner);
        if let Installed::Pending(current) = &*slot
            && Arc::ptr_eq(current, &self.gate)
        {
            *slot = Installed::Ready(network.clone());
        }
        drop(slot);
        self.gate.resolve(network);
    }
}

impl Drop for PendingInstall {
    fn drop(&mut self) {
        if !self.finished {
            let refused = Arc::new(Network::refused("the default route did not finish opening"));
            self.complete((refused, GitTls::System));
        }
    }
}

static CURRENT: RwLock<Installed> = RwLock::new(Installed::Unset(None));

thread_local! {
    /// The network [`within`] makes this thread's own while it runs.
    static WITHIN: RefCell<Option<InstalledNetwork>> = const { RefCell::new(None) };
}

/// This thread's network while [`within`] runs, else the process's: the one [`install`] set
/// (waiting if [`install_pending`] is still opening it), else the system's.
pub fn current() -> Arc<Network> {
    current_with_git_tls().0
}

/// The current network and the TLS backend its route selects for git.
#[must_use]
pub fn current_with_git_tls() -> (Arc<Network>, GitTls) {
    if let Some(network) = WITHIN.with(|slot| slot.borrow().clone()) {
        return network;
    }
    loop {
        let pending = {
            let guard = CURRENT.read().unwrap_or_else(PoisonError::into_inner);
            match &*guard {
                Installed::Ready(network) => return network.clone(),
                Installed::Unset(Some(network)) => return network.clone(),
                Installed::Pending(gate) => Some(Arc::clone(gate)),
                Installed::Unset(None) => None,
            }
        };
        if let Some(gate) = pending {
            if let Some(network) = gate.wait() {
                return network;
            }
            continue;
        }
        let mut slot = CURRENT.write().unwrap_or_else(PoisonError::into_inner);
        match &mut *slot {
            Installed::Ready(network) => return network.clone(),
            Installed::Unset(Some(network)) => return network.clone(),
            Installed::Unset(cached @ None) => {
                let network = (Arc::new(system()), GitTls::System);
                *cached = Some(network.clone());
                return network;
            }
            Installed::Pending(_) => {}
        }
    }
}

/// [`current`] without waiting: `None` while [`install_pending`] is still opening the process's.
pub fn try_current() -> Option<Arc<Network>> {
    let pending = WITHIN.with(|slot| slot.borrow().is_none())
        && matches!(
            &*CURRENT.read().unwrap_or_else(PoisonError::into_inner),
            Installed::Pending(_)
        );
    (!pending).then(current)
}

/// Runs `run` with `network` as what [`current`] answers on this thread, so a library that reaches the network through
/// it (an account kind's requests) leaves by the route of whoever asked, without naming one. A thread `run` starts has the
/// process's network.
pub fn within<R>(network: Arc<Network>, run: impl FnOnce() -> R) -> R {
    within_route(network, GitTls::System, run)
}

/// Runs a call with the network and git TLS choice of its route.
pub fn within_route<R>(network: Arc<Network>, git_tls: GitTls, run: impl FnOnce() -> R) -> R {
    struct Restore(Option<InstalledNetwork>);
    impl Drop for Restore {
        fn drop(&mut self) {
            WITHIN.with(|slot| *slot.borrow_mut() = self.0.take());
        }
    }
    let _restore = Restore(WITHIN.with(|slot| slot.replace(Some((network, git_tls)))));
    run()
}

/// Makes this the process's network; what was started with the old one keeps it.
pub fn install(network: Network, git_tls: GitTls) -> Arc<Network> {
    let network = (Arc::new(network), git_tls);
    let previous = {
        let mut slot = CURRENT.write().unwrap_or_else(PoisonError::into_inner);
        core::mem::replace(&mut *slot, Installed::Ready(network.clone()))
    };
    if let Installed::Pending(old) = previous {
        old.supersede();
    }
    network.0
}

/// Marks the process's network as opening on another thread: callers of [`current`] wait until the
/// returned [`PendingInstall`] finishes or fails, and never fall back to the system's network meanwhile.
#[must_use]
pub fn install_pending() -> PendingInstall {
    let gate = PendingGate::new();
    let previous = {
        let mut slot = CURRENT.write().unwrap_or_else(PoisonError::into_inner);
        core::mem::replace(&mut *slot, Installed::Pending(Arc::clone(&gate)))
    };
    if let Installed::Pending(old) = previous {
        old.supersede();
    }
    PendingInstall {
        gate,
        finished: false,
    }
}

/// The system's network.
#[must_use]
pub fn system() -> Network {
    guarded(Network::system(), None)
}

/// Builds the settings' network.
///
/// # Errors
///
/// A proxy or certificate setting cannot be used.
pub fn from_settings(settings: &NetworkSettings) -> Result<Network, NetworkError> {
    Network::new(settings).map(|network| guarded(network, Some(settings)))
}

/// Builds a network from a route lease's reach.
///
/// # Errors
///
/// The reach's settings or network cannot be used.
pub fn from_route(reach: &Reach) -> Result<Network, NetworkError> {
    from_settings(&reach.settings()?)
}

/// Builds a network using a resolver and TLS settings supplied by the caller.
#[must_use]
pub fn with_resolver(resolver: Resolver, tls: TlsBuilder) -> Network {
    guarded(Network::with(resolver, tls), None)
}

/// Builds a network with the supplied TLS roots and client identity.
///
/// # Errors
///
/// The roots or client identity cannot be read.
pub fn with_pinned_trust(
    ca_pem: Option<&[u8]>,
    client: Option<(&[u8], &[u8])>,
) -> Result<Network, NetworkError> {
    Network::pinned(ca_pem, client).map(|network| guarded(network, None))
}

/// Builds a network with the supplied client identity and TLS verification disabled.
///
/// # Errors
///
/// The client identity cannot be read.
pub fn without_verification(client: Option<(&[u8], &[u8])>) -> Result<Network, NetworkError> {
    Network::unverified(client).map(|network| guarded(network, None))
}

fn guarded(network: Network, _settings: Option<&NetworkSettings>) -> Network {
    #[cfg(feature = "test-guard")]
    let network = {
        let substitute = _settings.is_none_or(|settings| guard::substitutes(&settings.proxy));
        let bypass = _settings
            .and_then(|settings| settings.no_proxy.as_deref())
            .unwrap_or_default();
        let resolver = substitute.then(|| guard::builder(bypass).build());
        network.dialing_by(move || {
            if guard::active() {
                resolver.clone()
            } else {
                None
            }
        })
    };
    network
}

/// Marks the process as a program, enabling the test guard only when launched by a test.
pub fn run_as_program() {
    #[cfg(feature = "test-guard")]
    guard::program();
}

#[cfg(test)]
mod tests {
    use super::*;
    use batey_net::settings::ProxyChoice;
    use core::time::Duration;
    use std::time::Instant;

    static TEST_INSTALL_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn pending_install_waits_for_finish_and_returns_installed_network() {
        let _guard = TEST_INSTALL_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let pending = install_pending();
        let (started_tx, started_rx) = std::sync::mpsc::channel();
        let waiter = std::thread::spawn(move || {
            let _ = started_tx.send(());
            let started = Instant::now();
            let (network, git_tls) = current_with_git_tls();
            (started.elapsed(), network, git_tls)
        });
        started_rx.recv().expect("waiter started");
        std::thread::sleep(Duration::from_millis(80));
        assert!(try_current().is_none(), "nothing to give yet, and no wait");
        let mut settings = NetworkSettings::default();
        settings.proxy = ProxyChoice::None;
        let finished = pending.finish(
            from_settings(&settings).expect("direct network"),
            GitTls::Git,
        );
        let (waited, seen, git_tls) = waiter.join().expect("waiter joined");
        assert!(waited >= Duration::from_millis(50), "waited {waited:?}");
        assert!(Arc::ptr_eq(&seen, &finished));
        assert_eq!(git_tls, GitTls::Git);
        assert!(seen.refusal().is_none());
    }

    #[test]
    fn pending_install_fail_refuses_requests_without_falling_back_to_system() {
        let _guard = TEST_INSTALL_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let pending = install_pending();
        let waiter = std::thread::spawn(current);
        std::thread::sleep(Duration::from_millis(50));
        let refused = pending.fail("route corp: it did not open within 2 seconds");
        let seen = waiter.join().expect("waiter joined");
        assert!(Arc::ptr_eq(&seen, &refused));
        assert_eq!(
            seen.refusal(),
            Some("route corp: it did not open within 2 seconds")
        );
        let why = seen
            .agent(ureq::config::Config::default())
            .map(|_| ())
            .expect_err("refused")
            .to_string();
        assert!(why.contains("route corp"), "{why}");
        assert!(seen.tunnel("http://127.0.0.1:9").is_err());
        assert!(seen.secure_tunnel("https://127.0.0.1:9").is_err());
        let urls = ["https://example.test".to_owned()];
        assert!(seen.try_child_variables(&urls).is_err());
        // A program is never left to go direct: what it is given leads nowhere.
        for given in [seen.child_variables(&urls), seen.variables_for(&urls)] {
            assert!(
                given.iter().any(|(name, value)| {
                    name.eq_ignore_ascii_case("https_proxy") && value.contains("127.0.0.1:9")
                }),
                "{given:?}"
            );
        }
        // Restore a usable default for any later test in this binary.
        let _ = install(system(), GitTls::System);
    }
}
