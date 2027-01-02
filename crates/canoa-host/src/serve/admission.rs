//! Page admission, in-process [`Local`] handles, and delegation [`Host`] implementation.

use alloc::collections::BTreeSet;
use alloc::string::{String, ToString};
use alloc::sync::{Arc, Weak};
use alloc::vec::Vec;
use core::fmt;
use core::sync::atomic::Ordering;
use std::sync::{Mutex, PoisonError};
use std::thread;

use cabuya::auth::{Proof, Trust};
use coqui_db::records::{Filter, Order};
use coqui_peer_webcrypto::{PeerId, TrustStore};
use coqui_transport::Channel;

use super::connection::{Reach, serve_proven};
use super::{Agent, Run, Served, Shared};
use crate::client_tools;
use crate::config::Config;
use crate::control;
use crate::delegate::{self, Principal};
use crate::host_db::{AdmittedPage, HostDb};
use crate::local::{self, Link};

/// What a page this host's own web server admitted holds besides what its key was given: what `[host.native] control` gives a
/// browser key, and the `services` grant when a session service has something to give its sessions (once it has what it serves and
/// its tools are on).
pub(super) fn page_grants(
    config: &Config,
    services: &crate::services::Services,
) -> BTreeSet<control::Grant> {
    let mut grants = config.native.control.clone();
    if services.offered_any() {
        grants.insert(control::Grant::Services);
    }
    // The page is the person's own app: it answers what the host needs set up, as the app on the desktop does.
    grants.insert(control::Grant::ServicesSetup);
    grants.insert(control::Grant::Asks);
    grants
}

/// Why a page's key was not admitted.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum NotAdmitted {
    /// The key is neither accepted nor waiting here: it never connected, so there is nothing to accept.
    NeverConnected,
    /// It is waiting, and the trust store knows it connected from another computer.
    NotLocal,
    /// The trust store could not be read or written.
    Store,
}

/// The host's own web server's way to accept the key of the page it serves: the page connects once, is turned away and waits
/// in the trust store, and then asks for itself by id. What the key holds on the control channel afterwards is
/// `[host.native] control`, as the browser extension's key holds through the door.
pub(crate) struct Admission {
    store: Arc<TrustStore>,
    admitted: Arc<Mutex<BTreeSet<PeerId>>>,
    /// The database the admitted keys are kept in, and whether a secret was asked for when they were admitted.
    record: Option<(Weak<HostDb>, bool)>,
}

impl Admission {
    /// Admission to `store`, holding the keys it admits in `admitted`.
    pub(crate) const fn new(
        store: Arc<TrustStore>,
        admitted: Arc<Mutex<BTreeSet<PeerId>>>,
    ) -> Self {
        Self {
            store,
            admitted,
            record: None,
        }
    }

    /// Keeps the keys it admits in `db`, a row for each, so that a host that starts again holds them as it did. `secret` is whether
    /// a request has to carry the add-in's secret: keys admitted without one are not held again once it is asked for.
    pub(crate) fn remembering(mut self, db: &Arc<HostDb>, secret: bool) -> Self {
        // Not owned: the web server outlives the host it serves by a moment, and the database is the host's to close.
        self.record = Some((Arc::downgrade(db), secret));
        self
    }

    /// Accepts the waiting key `id` when it connected from this computer, and holds it as a page's key for this run; a key
    /// accepted already is held the same way.
    pub(crate) fn admit(&self, id: &PeerId) -> Result<(), NotAdmitted> {
        let store = &self.store;
        if !store.is_accepted(id) {
            let waiting = store.waiting().map_err(|_| NotAdmitted::Store)?;
            let entry = waiting
                .iter()
                .find(|entry| entry.id == *id)
                .ok_or(NotAdmitted::NeverConnected)?;
            // A connection's source is not always known to the trust store; one that is known and is not this computer's is not
            // the page's.
            if entry
                .source
                .is_some_and(|source| !source.ip().is_loopback())
            {
                return Err(NotAdmitted::NotLocal);
            }
            store.accept(id).map_err(|_| NotAdmitted::Store)?;
        }
        self.admitted
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(*id);
        tracing::info!(%id, "the page this host serves was admitted: its key is accepted");
        if let Some((db, secret)) = &self.record
            && let Some(db) = db.upgrade()
            && let Err(error) = write_admitted(&db, *secret, id)
        {
            // The key is held for this run; after a restart the page asks again.
            tracing::warn!("the admitted keys could not be kept: {error}");
        }
        Ok(())
    }
}

/// Keeps the key `id` as admitted in `db`, the row of that key alone, with whether a secret was asked for when it was.
pub(super) fn write_admitted(
    db: &HostDb,
    secret: bool,
    id: &PeerId,
) -> Result<(), coqui_db::Error> {
    let row = AdmittedPage {
        peer: id.to_string(),
        secret,
    };
    db.store().write(|tx| {
        tx.put(&db.tables().admitted_pages, &row)?;
        Ok(())
    })
}

/// The keys `db` holds that the add-in's page may still hold: those the trust store still accepts (a key taken away with `revoke`
/// is not held again), and, when a request now has to carry the secret, only those admitted when it had to. A database that cannot
/// be read holds none.
pub(super) fn read_admitted(db: &HostDb, secret: bool, store: &TrustStore) -> BTreeSet<PeerId> {
    let rows = db.store().read(|tx| {
        tx.find(
            &db.tables().admitted_pages,
            &Filter::all(),
            &Order::by_key(),
            MAX_ADMITTED,
        )
    });
    match rows {
        Ok(rows) => rows
            .into_iter()
            .map(|stored| stored.row)
            .filter(|row| row.secret || !secret)
            .filter_map(|row| row.peer.parse::<PeerId>().ok())
            .filter(|key| store.is_accepted(key))
            .collect(),
        Err(error) => {
            tracing::warn!("the admitted keys could not be read: {error}");
            BTreeSet::new()
        }
    }
}

/// The most keys read: a page's key is one a person's browser made.
const MAX_ADMITTED: usize = 10_000;

/// Why [`Local::open`] gave no link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum LocalError {
    /// The host serves no entry of that name.
    NoEntry,
    /// The host is stopping.
    Stopped,
    /// A thread for the connection could not be started.
    Thread,
}

impl fmt::Display for LocalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NoEntry => "this host serves no entry of that name",
            Self::Stopped => "this host is stopping",
            Self::Thread => "a thread for the connection could not be started",
        })
    }
}

impl core::error::Error for LocalError {}

/// A way into every entry of a [`super::Serving`] from inside its own process. A link opened here is served as a paired key's
/// connection is, with the entry's agent, scope, worktrees and `max_peers`, but without a proof or the trust store: whoever
/// holds a `Local` is this process, and no peer on a network can obtain one. It ignores an entry's `peers` list for that
/// reason, and ends with [`super::Stopper::stop`] like any connection. It does not keep the host: once the host is gone it
/// opens nothing.
#[derive(Clone)]
pub struct Local {
    /// Not owned, and its entries are the host's: a `Local` the application or a part of the host itself keeps holds none of
    /// the host's files open.
    pub(super) shared: Weak<Shared>,
    /// The names of its entries, in the configuration's order.
    pub(super) names: Arc<[String]>,
}

impl fmt::Debug for Local {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Local").finish_non_exhaustive()
    }
}

impl Local {
    /// The host, while it is there.
    pub(super) fn host(&self) -> Option<Arc<Shared>> {
        self.shared.upgrade()
    }

    /// The names of the entries it reaches, in the configuration's order.
    #[must_use]
    pub fn entries(&self) -> Vec<&str> {
        self.names.iter().map(String::as_str).collect()
    }

    /// The entry called `name`, while the host is there.
    fn entry(&self, name: &str) -> Option<Arc<Served>> {
        self.host()?
            .entries()
            .iter()
            .find(|served| served.name == name)
            .map(Arc::clone)
    }

    /// Opens a connection to `entry`: the client's end of it, whose first message starts the entry's agent as a peer's would.
    /// Dropping or closing the end ends the connection and its agent.
    ///
    /// # Errors
    ///
    /// [`LocalError`]: no such entry, the host is stopping, or no thread could be started.
    pub fn open(&self, entry: &str) -> Result<Link, LocalError> {
        self.open_with(entry, None)
    }

    /// [`Local::open`], for the program `canoa link` carries: the same connection, under a client id of its own in a session
    /// other clients of this process's key take part in.
    pub(crate) fn open_linked(&self, entry: &str, number: u32) -> Result<Link, LocalError> {
        self.open_reaching(entry, None, Reach::Linked(number))
    }

    /// Whether `entry`'s sessions outlive their connections (`shared = true`); `None` when the host serves no such entry.
    pub(crate) fn keeps(&self, entry: &str) -> Option<bool> {
        self.entry(entry).map(|served| served.keep.is_some())
    }

    /// Why `entry` cannot be started held to `requirements` (the harness says so, or the entry is no harness's), for the person;
    /// `Ok` when it can. A connection that asks for them is turned away by the same check, so this only says why first.
    pub(crate) fn can_hold(
        &self,
        entry: &str,
        requirements: &[coqui_acp_api::Requirement],
    ) -> Result<(), String> {
        let served = self
            .entry(entry)
            .ok_or_else(|| format!("no entry called {entry}"))?;
        served.hold_refusal(requirements).map_or(Ok(()), Err)
    }

    /// Whether the shared session `session` of `entry` is running now.
    pub(crate) fn running(&self, entry: &str, session: &str) -> bool {
        self.host()
            .is_some_and(|host| host.hosted.running(entry, session))
    }

    /// Whether the log of the shared session `session` of `entry` is kept (`shared_keep_log`), so that the first client to load it
    /// starts its agent again; `false` for an entry that is not shared.
    pub(crate) fn logged(&self, entry: &str, session: &str) -> bool {
        self.entry(entry)
            .zip(self.host())
            .is_some_and(|(served, host)| {
                served
                    .keep
                    .as_ref()
                    .is_some_and(|keep| host.hosted.logged(entry, session, keep))
            })
    }

    /// Makes the session never go idle: the host does not end it for want of a client, and does not take its log for old.
    pub(crate) fn hold(&self, entry: &str, session: &str) {
        if let Some(host) = self.host() {
            host.hosted.hold(entry, session);
        }
    }

    /// The secret this host shares with an application in its process, for the secret prompts of the connections [`Local::open`]
    /// gives it: 32 bytes minted when the host started, kept in memory, sent over no wire and to no agent. The application derives
    /// its half of the binding from it (`coqui_acp::secret::LinkKey`); `None` when the system has no randomness to mint one from.
    #[must_use]
    pub fn link_secret(&self) -> Option<zeroize::Zeroizing<[u8; 32]>> {
        self.host()?.secrets.link_secret()
    }

    /// [`Local::open`], for a task of the delegation when `context` is given: what the task's connection is bounded by.
    pub(crate) fn open_with(
        &self,
        entry: &str,
        context: Option<delegate::ChildContext>,
    ) -> Result<Link, LocalError> {
        self.open_reaching(entry, context, Reach::InProcess)
    }

    fn open_reaching(
        &self,
        entry: &str,
        context: Option<delegate::ChildContext>,
        reach: Reach,
    ) -> Result<Link, LocalError> {
        if entry == control::NAME {
            // Only this process's own link opens it; a task's connection has no entry of that name, whatever the list holds.
            return if reaches_control(entry, context.as_ref()) {
                self.open_control()
            } else {
                Err(LocalError::NoEntry)
            };
        }
        if entry == client_tools::NAME {
            // A program in this process offering its tools; a task's connection has no such entry.
            return if context.is_none() {
                self.open_tools()
            } else {
                Err(LocalError::NoEntry)
            };
        }
        if !self.names.iter().any(|name| name == entry) {
            return Err(LocalError::NoEntry);
        }
        let shared = self.serving_host()?;
        let served = self.entry(entry).ok_or(LocalError::Stopped)?;
        let (client, host) = local::pair(shared.max_line);
        let client = if context.is_none()
            && matches!(
                served.run,
                Run::Agent {
                    agent: Agent::Harness(_),
                    ..
                }
            ) {
            client.waiting_for_host()
        } else {
            client
        };
        thread::Builder::new()
            .name("canoa-local".to_owned())
            .spawn(move || {
                let peer = shared.method.peer_id();
                let host = Arc::new(host);
                let raw: Arc<dyn Channel> = host.clone();
                let _open = shared.closing.add(Arc::clone(&raw));
                serve_proven(
                    &shared,
                    &served,
                    &*host,
                    &peer,
                    context.as_ref(),
                    (reach, &raw),
                );
                host.close();
            })
            .map_err(|_| LocalError::Thread)?;
        Ok(client)
    }

    /// The host, unless it is stopping or gone.
    fn serving_host(&self) -> Result<Arc<Shared>, LocalError> {
        self.host()
            .filter(|host| !host.stopped.load(Ordering::SeqCst))
            .ok_or(LocalError::Stopped)
    }

    /// `@tools`, as this process: it offers its tools to the host's sessions.
    fn open_tools(&self) -> Result<Link, LocalError> {
        let shared = self.serving_host()?;
        let (client, host) = local::pair(client_tools::MAX_MESSAGE);
        thread::Builder::new()
            .name("canoa-tools".to_owned())
            .spawn(move || {
                let host = Arc::new(host);
                let _open = shared.closing.add(host.clone());
                let grants = control::Grant::all().into_iter().collect();
                shared
                    .client_tools
                    .provide(&shared.method.peer_id().to_string(), &grants, &*host);
                host.close();
            })
            .map_err(|_| LocalError::Thread)?;
        Ok(client)
    }

    /// The control channel, as its owner.
    fn open_control(&self) -> Result<Link, LocalError> {
        let shared = self.serving_host()?;
        let (client, host) = local::pair(control::MAX_REQUEST);
        thread::Builder::new()
            .name("canoa-control".to_owned())
            .spawn(move || {
                // The whole host, so that its end waits for this thread.
                let host = Arc::new(host);
                let _open = shared.closing.add(host.clone());
                control::serve(&shared.control, &control::Caller::Owner, &*host);
                host.close();
            })
            .map_err(|_| LocalError::Thread)?;
        Ok(client)
    }
}

/// Whether `entry` names the control channel for a caller that may have it: this process's own link, never a task's connection,
/// which is bounded by the context it was opened with and so gets no entry of that name.
pub(super) fn reaches_control(entry: &str, context: Option<&delegate::ChildContext>) -> bool {
    entry == control::NAME && context.is_none()
}

/// The host as the delegation sees it: the agents it serves, who may use them, and a way to open one in process.
pub(super) struct DelegationHost {
    pub(super) shared: alloc::sync::Weak<Shared>,
    /// The entries, through the host's way in. Not owned: the roles hub keeps this host, and each entry's scope keeps the hub.
    pub(super) way_in: alloc::sync::Weak<Local>,
    pub(super) agents: Vec<delegate::Source>,
    pub(super) identity: cabuya::auth::Identity,
    pub(super) usage: Option<Arc<crate::usage_log::UsageLog>>,
}

impl DelegationHost {
    /// The entry called `name`, while the host is there.
    fn entry(&self, name: &str) -> Option<Arc<Served>> {
        self.way_in.upgrade()?.entry(name)
    }

    /// Why a role's member is left out for `who`: its agent is not one this host serves, or `who` may not use it.
    fn barred(&self, who: &Principal, member: &crate::config::RoleMember) -> Option<String> {
        if self.entry(&member.agent).is_none() {
            return Some(format!("no agent called {}", member.agent));
        }
        (!delegate::Host::may_use(self, who, &member.agent))
            .then(|| format!("this connection may not use {}", member.agent))
    }
}

impl delegate::Host for DelegationHost {
    fn sources(&self) -> Vec<delegate::Source> {
        self.agents.clone()
    }

    fn may_use(&self, who: &Principal, source: &str) -> bool {
        // Another machine's agent takes the task's text off this one: only the person's own sessions may send it there.
        let listed = &self.agents;
        if listed
            .iter()
            .any(|agent| agent.name == source && agent.remote.is_some())
        {
            return matches!(who, Principal::Owner);
        }
        let Some(shared) = self.shared.upgrade() else {
            return false;
        };
        let Some(served) = self.entry(source) else {
            return false;
        };
        match who {
            Principal::Owner => true,
            Principal::Key(peer) => shared.allows(peer, &served),
            Principal::Remote(peer) => shared.lists(peer, &served),
        }
    }

    fn kind(&self, source: &str) -> Option<String> {
        let served = self.entry(source)?;
        let entries = &self.agents;
        match &served.run {
            Run::Agent {
                agent: Agent::Harness(_),
                ..
            } => entries
                .iter()
                .find(|agent| agent.name == source)
                .and_then(|agent| agent.harness.as_deref())
                .map(|harness| format!("harness:{harness}")),
            Run::Agent {
                agent: Agent::Program { program, .. },
                ..
            } => Some(format!("program:{}", program.to_string_lossy())),
            _ => None,
        }
    }

    fn usage_of(&self, source: &str, session: &str) -> Option<serde_json::Value> {
        let served = self.entry(source)?;
        let Run::Agent { scope, .. } = &served.run else {
            return None;
        };
        self.usage
            .as_ref()?
            .session_usage(scope.account_id()?, session)
            .and_then(|used| serde_json::to_value(used).ok())
    }

    fn returned(&self, session: &str, task: &str) {
        if let Some(shared) = self.shared.upgrade() {
            shared
                .services
                .expose(session, &[alloc::format!("delegate:{task}")]);
        }
    }

    fn max_message(&self) -> usize {
        self.shared
            .upgrade()
            .map_or(crate::config::DEFAULT_MAX_MESSAGE_BYTES, |shared| {
                shared.max_line
            })
    }

    fn prover(&self, peer: &PeerId) -> Result<Proof, String> {
        Proof::builder(self.identity.clone())
            .responders(Trust::pinned([*peer]))
            .build()
            .map_err(|error| error.to_string())
    }

    fn choices(
        &self,
        source: &str,
        who: &Principal,
        account: Option<&str>,
    ) -> Option<serde_json::Value> {
        let shared = self.shared.upgrade()?;
        let caller = match who {
            Principal::Owner => control::Caller::Owner,
            Principal::Key(peer) => control::Caller::Peer {
                id: peer.to_string(),
                grants: BTreeSet::new(),
                own: shared.is_own(peer),
            },
            Principal::Remote(peer) => control::Caller::Peer {
                id: peer.to_string(),
                grants: BTreeSet::new(),
                own: false,
            },
        };
        shared.control.delegation_choices(&caller, source, account)
    }

    fn roles(&self, who: &Principal) -> Vec<delegate::role::Offer> {
        let Some(shared) = self.shared.upgrade() else {
            return Vec::new();
        };
        shared
            .control
            .delegation_roles(&|member| self.barred(who, member))
    }

    fn role_seats(&self, _who: &Principal) -> Vec<delegate::role::Offer> {
        let Some(shared) = self.shared.upgrade() else {
            return Vec::new();
        };
        shared.control.delegation_seats()
    }

    fn pick_role(
        &self,
        role: &str,
        who: &Principal,
        tried: &[String],
        left_out: &[String],
    ) -> Result<delegate::role::Pick, delegate::role::NoPick> {
        let shared = self
            .shared
            .upgrade()
            .ok_or_else(|| delegate::role::NoPick::Failed("the host is stopping".to_owned()))?;
        shared
            .control
            .delegation_pick(role, &|member| self.barred(who, member), tried, left_out)
    }

    fn seat_named(&self, source: &str, account: Option<&str>) -> Option<crate::run::seats::Ticket> {
        self.shared
            .upgrade()?
            .control
            .delegation_seat(source, account)
    }

    fn note_limit(&self, member: &str, account: Option<&str>, hit: &coqui_acp_api::LimitHit) {
        if let Some(shared) = self.shared.upgrade() {
            let until = crate::usage_splice::lapses_at(hit);
            crate::run::readings::noting_hit(hit, || {
                shared.control.note_role_limit(member, account, until);
            });
        }
    }

    fn lift_limit(
        &self,
        member: Option<&str>,
        source: &str,
        account: Option<&str>,
        model: Option<&str>,
    ) {
        if let Some(shared) = self.shared.upgrade() {
            shared
                .control
                .lift_task_limit(member, (source, account), model);
        }
    }

    fn note_source_limit(
        &self,
        source: &str,
        account: Option<&str>,
        model: Option<&str>,
        hit: &coqui_acp_api::LimitHit,
    ) {
        if let Some(shared) = self.shared.upgrade() {
            let until = crate::usage_splice::lapses_at(hit);
            crate::run::readings::noting_hit(hit, || {
                shared
                    .control
                    .note_source_limit((source, account), model, until);
            });
        }
    }

    fn moves(&self) -> Option<Arc<control::Moves>> {
        self.shared
            .upgrade()
            .map(|shared| Arc::clone(&shared.moves))
    }

    fn open(&self, source: &str, context: delegate::ChildContext) -> Result<Link, LocalError> {
        self.way_in
            .upgrade()
            .ok_or(LocalError::Stopped)?
            .open_with(source, Some(context))
    }
}

impl Served {
    /// Why this entry cannot be started held to `requirements`: its harness says so, or it is a program of its own, which holds
    /// none. `None` when it can.
    pub(super) fn hold_refusal(
        &self,
        requirements: &[coqui_acp_api::Requirement],
    ) -> Option<String> {
        match &self.run {
            Run::Agent {
                agent: Agent::Harness(harness),
                ..
            } => harness.current().refusal_of(requirements),
            _ => Some(format!(
                "{} runs a program of its own, which the host cannot hold to {}",
                self.name,
                requirements
                    .iter()
                    .map(|requirement| requirement.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            )),
        }
    }
}
