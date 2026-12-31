//! What belongs to no agent entry: the person's session ledger, kept by the host and reached over one JSON-RPC service, `@control`,
//! by this process (as the owner) or by a paired key with the grants it was given. See the control channel in `AGENTS.md`.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "files, locks and clocks are std's"
)]

#[cfg(test)]
use std::collections::BTreeSet;
// The test modules under this one take `fs` from here with their `use super::*`.
#[cfg(test)]
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use coqui_peer_webcrypto::{PeerId, TrustStore};
use coqui_transport::{Channel, Failure};

use crate::terminal::{self, Terminals};
#[cfg(test)]
use dispatch::ROUTES;
pub(crate) use extension_install::ExtensionInstall;
#[cfg(test)]
pub(crate) use files::advanced;
pub use files::{
    DEFAULT_LIST, DEFAULT_MAX_UPLOAD_BYTES, DEFAULT_MAX_UPLOAD_TOTAL, DEFAULT_MAX_UPLOADS,
    MAX_CHUNK, MAX_SECTION_BYTES, SECTIONS,
};
pub(crate) use files::{Files, UploadLimits, table_in};
pub(crate) use grants::Caller;
#[cfg(test)]
use grants::GRANT_SPECS;
pub use grants::Grant;
use grants::allow;
pub(crate) use import::{Homes, IMPORT_KEY};
use ledger::private_file;
pub(crate) use moves::Moves;
pub(crate) use overlays::rows as overlay_rows;
pub use overlays::{DEFAULT_MAX_OVERLAY_PLANS, DEFAULT_OVERLAY_PLAN_SECONDS};
pub(crate) use overlays::{
    Fetched, GitNode, HEAD, OverlayLimits, Overlays, Trust, valid_skill_name,
};
pub(crate) use registry::Registry;
use routes::whole_machine;
use serde_json::{Value, json};
pub(crate) use stores::Stores;

/// The name the service is opened by; an entry cannot have it.
pub const NAME: &str = "@control";

/// Ledger records the host keeps unless `[host.control] max_records` says otherwise.
pub const DEFAULT_MAX_RECORDS: usize = 10_000;
/// The largest record, in bytes of JSON, unless `max_record_bytes` says otherwise.
pub const DEFAULT_MAX_RECORD_BYTES: usize = 256 * 1024;
/// The most records one `ledger/list` answers.
pub const MAX_PAGE: usize = 500;
/// The longest record id, in characters.
pub const MAX_ID: usize = 128;
/// The largest request, in bytes.
pub const MAX_REQUEST: usize = 16 * 1024 * 1024;

/// What one owner (the app, or a key) may hold in the ledger, in bytes of records.
pub const OWNER_BYTES: usize = 64 * 1024 * 1024;
/// What the whole ledger may hold; the last [`OWNER_RESERVE`] of it is the app's alone, so a full ledger never refuses the app.
pub const TOTAL_BYTES: usize = 256 * 1024 * 1024;
/// The room only the app's records may take.
pub const OWNER_RESERVE: usize = 64 * 1024 * 1024;
/// How long a key's connection to the control channel may stay silent before the host ends it.
const IDLE: Duration = Duration::from_secs(15 * 60);

const POLL: Duration = Duration::from_millis(50);

/// How many requests of one link are answered at once; past it the link answers the next itself, so a client that asks without
/// end cannot take the host's threads.
const IN_FLIGHT: usize = 64;

const NOT_JSON: i32 = -32700;
pub(crate) const NO_METHOD: i32 = -32601;
pub(crate) const BAD_PARAMS: i32 = -32602;
pub(crate) const DENIED: i32 = -32001;
pub(crate) const REFUSED: i32 = -32002;
pub(crate) const NOT_FOUND: i32 = -32003;

/// The working roots of one entry, and the keys that may use it: what a key's worktrees may be made under.
#[derive(Clone, Debug)]
pub(crate) struct EntryRoots {
    /// The keys that may use the entry; `None` lets every paired key.
    pub(crate) peers: Option<Vec<String>>,
    pub(crate) roots: Vec<PathBuf>,
}

/// The host's secrets, which make the asker of a form for whoever a request came from.
#[derive(Clone)]
pub(crate) struct Sealer(Arc<crate::secrets::Hub>, Duration);

impl Sealer {
    pub(crate) fn new(hub: Arc<crate::secrets::Hub>, wait: Duration) -> Self {
        Self(hub, wait)
    }
}

impl core::fmt::Debug for Sealer {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Sealer").finish_non_exhaustive()
    }
}

/// The shared sessions running on this host, as the control channel lists, measures and watches them. `who` is a key's id, or
/// `None` for the host's own link; a session the key could not attach to is not shown to it.
pub(crate) trait SharedSessions: Send + Sync {
    /// `sessions/running`: each session as a JSON object, newest activity first.
    fn running(&self, who: Option<&str>) -> Vec<Value>;
    /// `sessions/activity`: each session (or the one named `session`) with how long it has been quiet and what its agent's
    /// processes use.
    fn activity(&self, who: Option<&str>, session: Option<&str>) -> Vec<Value>;
    /// `sessions/watch`: arms, changes or takes away the watch of the session `params` names.
    ///
    /// # Errors
    ///
    /// The control channel's code and why, in words for the person.
    fn watch(&self, who: Option<&str>, params: &Value) -> Result<Value, (i32, String)>;
}

/// The shared sessions a host keeps.
#[derive(Clone)]
pub(crate) struct RunningSessions(pub(crate) Arc<dyn SharedSessions>);

impl core::fmt::Debug for RunningSessions {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("RunningSessions").finish_non_exhaustive()
    }
}

/// The ledger and its limits.
#[derive(Debug)]
pub(crate) struct Control {
    /// The shared sessions running in this host, once it keeps any.
    sessions: Option<RunningSessions>,
    /// The program stores, built on the first request that needs them unless handed in.
    stores: OnceLock<Result<Stores, String>>,
    /// The generation of the libraries this host serves, when it has one; the stores' extension types follow it.
    generations: Option<Arc<crate::generation::Generations>>,
    /// The stores as the generation they were made for adds its extensions to `stores`, with that generation's number.
    stores_at: Mutex<Option<(u64, Arc<Stores>)>>,
    /// The recorded histories and the harnesses a session may be moved to.
    history: Option<Moves>,
    /// The owner's accounts, once the host knows where canoa.cfg is.
    accounts: Option<accounts::Accounts>,
    /// The sign-ins the host keeps for as long as it runs, beside the Store's jobs and not in that queue.
    sign_ins: sign_ins::SignIns,
    /// The prompts the host runs on a schedule, once it knows where canoa.cfg is.
    schedules: Option<Arc<crate::schedules::Schedules>>,
    /// The assistant's session (`[host.assistant]`), which `assistant/*` answers.
    assistant: Option<Arc<crate::assistant::Assistant>>,
    /// The host's own model work, which `kb/offers` and `kb/test` read the opening of its harnesses from.
    assist: Option<Arc<crate::assist::Assist>>,
    /// The session services the loaded libraries offer, which answer the control methods of their own namespaces.
    services: Option<Arc<crate::services::Services>>,
    /// The layers the loaded libraries put on connections, and the control methods of their namespaces.
    layers: Option<Arc<crate::layers::Layers>>,
    /// What the agents spent, once the host has a home to keep it in.
    usage: Option<Arc<crate::usage_log::UsageLog>>,
    /// The sessions roles serve.
    roles: Option<Arc<crate::roles::Hub>>,
    /// The seats of the home's runs, so a role's pick counts every process's runs; `None` when the runs' database could not be
    /// opened, and a pick counts nothing.
    pub(crate) seats: Option<Arc<crate::run::seats::SeatBook>>,
    /// What this host exports of its sessions; export that does not run until the host hands its own in.
    telemetry: Arc<crate::telemetry::Telemetry>,
    /// Per-host `usage/read` allowance cache.
    usage_cache: usage_read::Cache,
    /// The paired keys, so a key can take itself out.
    trust: Option<Arc<TrustStore>>,
    /// What seals a form the host puts to the person, for the accounts' sign-in and a program install alike.
    sealer: Option<Sealer>,
    entries: Vec<EntryRoots>,
    /// What a page may do with this computer's files.
    files: Arc<Files>,
    /// The shells this host runs for the person.
    terminals: Terminals,
    /// What canoa.cfg says of which shell the host, a terminal and each agent use.
    shells: crate::shells::Plan,
    /// The speech providers canoa.cfg defines, and the recordings open on them.
    speech: speech::Speech,
    /// The text-to-speech providers canoa.cfg defines, and the utterances open on them.
    say: say::Say,
    /// The sounds `assist/speak` makes as it goes, and the clients reading them.
    assist_streams: assist_stream::Streams,
    overlays: Arc<Overlays>,
    /// Registry reads and the cache of what catalogs provide.
    registry: Registry,
    /// What `[host.worktrees]` says of the worktrees this channel makes.
    worktrees: crate::config::WorktreeConfig,
    /// The requests the app sends through this host's network.
    fetch: fetch::Fetch,
    /// The connections the app makes to a remote host, carried through this host's network.
    tunnel: tunnel::Tunnel,
    /// The client certificates a profile's network item may name.
    client_certificates: client_certificates::ClientCertificates,
    /// The catalogs and programs, indexed for `store/index`.
    index: Arc<crate::store::index::StoreIndex>,
    /// What the Store keeps so that opening it asks nobody, and how often it is renewed while a client is connected.
    caches: Arc<crate::store::caches::StoreCaches>,
    /// How many links are being served now.
    clients: AtomicUsize,
    /// Where an extension a catalog lists is kept, and how it is fetched.
    extensions: extension_install::ExtensionInstall,
    /// Set by `host/restart`, with `stop` raised so the host ends and its supervisor starts it again.
    restart: Arc<AtomicBool>,
    stop: Option<Arc<AtomicBool>>,
    /// A restart was asked and its answer is not yet sent; [`serve`] raises `stop` once it is.
    restart_due: AtomicBool,
    max_records: usize,
    max_record_bytes: usize,
    /// The store the session list is kept in: the host's own when it has one, else one in memory.
    ledger: Mutex<crate::history::Db>,
    /// The documents `state/*` keeps in the home.
    state: state::State,
    /// What `host/pair` pairs by, once the host has its identity and a home.
    pairing: Option<hosting::Pairing>,
    pairings: hosting::Running,
    /// What tells the person of events, once the host has one.
    notices: Option<Arc<crate::notify::Hub>>,
    /// What must be in place before something starts, when this host keeps track of it.
    setup: Option<Arc<crate::setup::Setup>>,
    /// The files a test reads the portal's settings from, in place of the system's.
    #[cfg(all(test, unix, feature = "portal"))]
    portal_files: Option<crate::portal::admin::Files>,
}

/// Why a control channel could not be opened.
#[derive(Debug)]
pub struct ControlError {
    path: PathBuf,
    what: String,
}

impl core::fmt::Display for ControlError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{}: {}", self.path.display(), self.what)
    }
}

impl core::error::Error for ControlError {}

impl Control {
    /// A ledger in memory until the history store takes it over (`with_history`); `dir`, when given, is made this user's alone.
    pub(crate) fn open(
        dir: Option<&Path>,
        max_records: usize,
        max_record_bytes: usize,
        entries: Vec<EntryRoots>,
    ) -> Result<Self, ControlError> {
        let memory = canoa::history_store::memory::MemoryDb::new();
        canoa::history_store::HistoryDb::migrate(&memory, canoa::history_store::schema::v1())
            .map_err(|error| ControlError {
                path: PathBuf::new(),
                what: error.message.to_string(),
            })?;
        let ledger = crate::history::Db::new(memory);
        if let Some(dir) = dir {
            // Whoever made it before this host did may have made it open; it is this user's alone.
            let _ = restrict(dir, 0o700);
        }
        Ok(Self {
            sessions: None,
            stores: OnceLock::new(),
            generations: None,
            stores_at: Mutex::new(None),
            history: None,
            accounts: None,
            sign_ins: sign_ins::SignIns::new(),
            schedules: None,
            assistant: None,
            assist: None,
            services: None,
            layers: None,
            usage: None,
            roles: None,
            seats: None,
            telemetry: Arc::new(crate::telemetry::Telemetry::default()),
            usage_cache: usage_read::Cache::default(),
            trust: None,
            sealer: None,
            entries,
            files: Arc::new(Files::default()),
            terminals: Terminals::default(),
            shells: crate::shells::Plan::default(),
            speech: speech::Speech::default(),
            say: say::Say::default(),
            assist_streams: assist_stream::Streams::default(),
            overlays: Arc::new(Overlays::default()),
            registry: Registry::default(),
            worktrees: crate::config::WorktreeConfig::default(),
            fetch: fetch::Fetch::default(),
            tunnel: tunnel::Tunnel::default(),
            client_certificates: client_certificates::ClientCertificates::default(),
            index: Arc::new(crate::store::index::StoreIndex::default()),
            caches: Arc::new(crate::store::caches::StoreCaches::in_memory()),
            clients: AtomicUsize::new(0),
            extensions: extension_install::ExtensionInstall::default(),
            restart: Arc::new(AtomicBool::new(false)),
            stop: None,
            restart_due: AtomicBool::new(false),
            max_records,
            max_record_bytes,
            ledger: Mutex::new(ledger),
            state: state::State::new(dir.map(|dir| dir.join("state"))),
            pairing: None,
            pairings: hosting::Running::default(),
            notices: None,
            setup: None,
            #[cfg(all(test, unix, feature = "portal"))]
            portal_files: None,
        })
    }

    /// Offers these stores instead of the built-in ones.
    #[must_use]
    pub(crate) fn with_assist(mut self, assist: Arc<crate::assist::Assist>) -> Self {
        self.assist = Some(assist);
        self
    }

    pub(crate) fn with_stores(self, stores: Stores) -> Self {
        let _ = self.stores.set(Ok(stores));
        self
    }

    /// Follows `generations`: the extension types of the stores, the answers of `extension/*` and `providers/switch`.
    #[must_use]
    pub(crate) fn with_generations(
        mut self,
        generations: Arc<crate::generation::Generations>,
    ) -> Self {
        self.generations = Some(generations);
        self
    }

    /// The generation of the libraries this host serves, when it keeps track of one.
    pub(crate) fn generations(&self) -> Option<&Arc<crate::generation::Generations>> {
        self.generations.as_ref()
    }

    /// Offers `fs/*`, `config/*` and `upload/*` over these files.
    #[must_use]
    pub(crate) fn with_files(mut self, files: impl Into<Arc<Files>>) -> Self {
        self.files = files.into();
        self
    }

    /// Offers `extension/*`, keeping what it installs as this does.
    #[must_use]
    pub(crate) fn with_extensions(
        mut self,
        extensions: extension_install::ExtensionInstall,
    ) -> Self {
        self.extensions = extensions;
        self
    }

    /// Offers `terminal/*` with this shell, started in this folder unless a request names another.
    #[must_use]
    pub(crate) fn with_terminals(mut self, terminals: Terminals) -> Self {
        self.terminals = terminals;
        self
    }

    /// Answers `shell/list` from what canoa.cfg says of shells.
    #[must_use]
    pub(crate) fn with_shells(mut self, shells: crate::shells::Plan) -> Self {
        self.shells = shells;
        self
    }

    /// Makes the open speech recordings look `by` older.
    #[cfg(test)]
    pub(crate) fn age_recordings(&self, by: Duration) {
        self.speech.age(by);
    }

    /// Makes the open utterances look `by` older.
    #[cfg(test)]
    pub(crate) fn age_utterances(&self, by: Duration) {
        self.say.age(by);
    }

    /// The voices the Store's programs are offered as, as a test says them.
    #[cfg(test)]
    pub(crate) fn with_offered_voices(mut self, tables: Vec<(String, Value)>) -> Self {
        self.say = core::mem::take(&mut self.say).offering(tables);
        self
    }

    /// Replaces the `account_speech_output` services with `services`, as a test points a stand-in service at loopback.
    #[cfg(test)]
    pub(crate) fn with_account_voices(self, services: speech_accounts::OutputServices) -> Self {
        self.say.with_output_services(services);
        self
    }

    /// Holds `models` as what the key of the offer `SERVICE:ACCOUNT` lists for speech, in place of the vendor's server.
    #[cfg(test)]
    pub(crate) fn with_account_models(self, offer: &str, models: &[&str]) -> Self {
        self.say.with_account_models(offer, models);
        self
    }

    /// The terminals this host runs.
    #[cfg(test)]
    pub(crate) fn terminals(&self) -> &Terminals {
        &self.terminals
    }

    /// Offers `overlay/*` and `catalog/*` over these overlays.
    #[must_use]
    pub(crate) fn with_overlays(mut self, overlays: Overlays) -> Self {
        self.overlays = Arc::new(overlays);
        self
    }

    /// Makes the worktrees this channel's callers ask for under `[host.worktrees]`' limits.
    #[must_use]
    pub(crate) const fn with_worktree_limits(
        mut self,
        worktrees: crate::config::WorktreeConfig,
    ) -> Self {
        self.worktrees = worktrees;
        self
    }

    /// Offers `registry/fetch` and `store/contents` over this registry.
    #[must_use]
    pub(crate) fn with_registry(mut self, registry: Registry) -> Self {
        self.registry = registry;
        self
    }

    /// Sends `network/fetch` requests through `network` instead of the process's.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn with_fetch(mut self, fetch: fetch::Fetch) -> Self {
        self.fetch = fetch;
        self
    }

    /// Carries `network/tunnel` connections through `tunnel`'s network instead of the process's.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn with_tunnel(mut self, tunnel: tunnel::Tunnel) -> Self {
        self.tunnel = tunnel;
        self
    }

    /// Lists `network/client_certificates` from `certificates`' network instead of the process's.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn with_client_certificates(
        mut self,
        certificates: client_certificates::ClientCertificates,
    ) -> Self {
        self.client_certificates = certificates;
        self
    }

    /// Keeps the index `store/index` answers from in this cache, instead of in memory.
    #[must_use]
    pub(crate) fn with_index(mut self, index: crate::store::index::StoreIndex) -> Self {
        self.index = Arc::new(index);
        self
    }

    /// Keeps what the Store learns in `caches`, which the stores handed to [`Control::with_stores`] must share.
    #[must_use]
    pub(crate) fn with_caches(mut self, caches: Arc<crate::store::caches::StoreCaches>) -> Self {
        self.caches = caches;
        self
    }

    /// Lets `host/restart` end the host by raising `stop`; [`Control::restart_flag`] then says it was asked.
    #[must_use]
    pub(crate) fn with_stop(mut self, stop: Arc<AtomicBool>) -> Self {
        self.sign_ins.follow_stop(Arc::clone(&stop));
        self.stop = Some(stop);
        self
    }

    /// Raised when a key asked the host to end so that it starts again.
    pub(crate) fn restart_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.restart)
    }

    /// Answers `history/*` from the recorded histories, moving a session to one of the harnesses it names.
    #[must_use]
    pub(crate) fn with_history(mut self, history: Moves) -> Self {
        // The session list lives in the same store as the histories, so one file holds what the person has done.
        if let Some(db) = history.store.db() {
            *self
                .ledger
                .get_mut()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = db.clone();
        }
        self.history = Some(history);
        self
    }

    /// Puts a program install's questions to the person sealed, as the accounts' sign-in does.
    #[must_use]
    pub(crate) fn with_sealer(mut self, sealer: Sealer) -> Self {
        self.sealer = Some(sealer);
        self
    }

    /// Lets `host/pair` show a PIN under this identity, with the extension's door and the origins keys are bound to in `home`.
    #[must_use]
    pub(crate) fn with_pairing(mut self, pairing: hosting::Pairing) -> Self {
        self.pairing = Some(pairing);
        self
    }

    /// The keys the person marked as their own devices, in the home the pairing names.
    fn own_keys(&self) -> Option<crate::own::OwnKeys> {
        self.pairing
            .as_ref()
            .map(|pairing| crate::own::OwnKeys::at(&pairing.home))
    }

    /// The trust store `host/keys`, `host/accept` and `host/revoke` answer from.
    fn keys_store(&self) -> Result<&Arc<TrustStore>, (i32, String)> {
        self.trust.as_ref().ok_or((
            REFUSED,
            "this host keeps no trust store a key can manage".to_owned(),
        ))
    }

    /// Lets a paired key remove itself (`peer/forget`).
    #[must_use]
    pub(crate) fn with_trust(mut self, trust: Arc<TrustStore>) -> Self {
        self.trust = Some(trust);
        self
    }

    /// A key removes its own pairing: the real revoke, which ends its links within about a second. No grant is needed for what
    /// only takes access away; the owner holds no key.
    fn forget(&self, caller: &Caller) -> Result<Value, (i32, String)> {
        let Caller::Peer { id, .. } = caller else {
            return Err((REFUSED, "this link holds no key to forget".to_owned()));
        };
        let trust = self
            .trust
            .as_ref()
            .ok_or((REFUSED, "this host cannot unpair a key".to_owned()))?;
        let peer: PeerId = id
            .parse()
            .map_err(|_| (REFUSED, "this key is not an id".to_owned()))?;
        let removed = trust
            .remove(&peer)
            .map_err(|_| (REFUSED, "the key could not be removed".to_owned()))?;
        if let Some(own) = self.own_keys() {
            let _ = own.revoked_all(id, &removed);
        }
        Ok(json!({ "removed": !removed.is_empty() }))
    }

    /// Answers `accounts/*` for the owner.
    #[must_use]
    pub(crate) fn with_accounts(mut self, accounts: accounts::Accounts) -> Self {
        self.sign_ins.set_ask(accounts.ask_wait());
        self.accounts = Some(accounts);
        self
    }

    /// Answers `schedules/*` for the owner, and gives the host the tasks to run.
    #[must_use]
    pub(crate) fn with_schedules(mut self, schedules: Arc<crate::schedules::Schedules>) -> Self {
        self.schedules = Some(schedules);
        self
    }

    /// Answers `assistant/*` for the owner.
    #[must_use]
    pub(crate) fn with_assistant(mut self, assistant: Arc<crate::assistant::Assistant>) -> Self {
        self.assistant = Some(assistant);
        self
    }

    /// The assistant's session, when this host keeps one.
    pub(crate) fn assistant(&self) -> Option<&Arc<crate::assistant::Assistant>> {
        self.assistant.as_ref()
    }

    /// The scheduled tasks, when this host keeps any.
    pub(crate) fn schedules(&self) -> Option<&Arc<crate::schedules::Schedules>> {
        self.schedules.as_ref()
    }

    /// Answers the control methods of each service's namespace (`ID/METHOD`) for a key that holds `services.setup`.
    #[must_use]
    pub(crate) fn with_services(mut self, services: Arc<crate::services::Services>) -> Self {
        self.services = Some(services);
        self
    }

    /// Answers the control methods of the namespaces of `layers`.
    pub(crate) fn with_layers(mut self, layers: Arc<crate::layers::Layers>) -> Self {
        self.layers = Some(layers);
        self
    }

    /// Answers `setup/*` from `setup`.
    #[must_use]
    pub(crate) fn with_setup(mut self, setup: Arc<crate::setup::Setup>) -> Self {
        self.setup = Some(setup);
        self
    }

    /// Tells the person of events through `hub`, and answers `notify/*`.
    #[must_use]
    pub(crate) fn with_notices(mut self, hub: Arc<crate::notify::Hub>) -> Self {
        self.notices = Some(hub);
        self
    }

    /// Answers `sessions/running` from the sessions this host keeps.
    #[must_use]
    pub(crate) fn with_sessions(mut self, sessions: RunningSessions) -> Self {
        self.sessions = Some(sessions);
        self
    }

    /// `sessions/running`: the shared sessions running now that this caller may attach to, as the attach itself would admit it.
    fn running_sessions(&self, caller: &Caller) -> Result<Value, (i32, String)> {
        let list = self
            .sessions
            .as_ref()
            .map_or_else(Vec::new, |sessions| sessions.0.running(caller.key()));
        Ok(json!({"sessions": list}))
    }

    /// `sessions/activity {session?}`: the shared sessions this caller may attach to, with what their agents' processes use.
    fn session_activity(&self, caller: &Caller, params: &Value) -> Result<Value, (i32, String)> {
        let session = text_param(params, "session")?;
        let list = self.sessions.as_ref().map_or_else(Vec::new, |sessions| {
            sessions.0.activity(caller.key(), session)
        });
        Ok(json!({"sessions": list}))
    }

    /// `sessions/watch {session, ...}`: arms, changes or takes away the watch of a shared session this caller may prompt.
    fn session_watch(&self, caller: &Caller, params: &Value) -> Result<Value, (i32, String)> {
        let sessions = self
            .sessions
            .as_ref()
            .ok_or_else(|| (NOT_FOUND, "this host keeps no shared sessions".to_owned()))?;
        sessions.0.watch(caller.key(), params)
    }

    /// Answers `roles/bind` and `roles/unbind` for the sessions `roles` serves.
    #[must_use]
    pub(crate) fn with_roles(mut self, roles: Arc<crate::roles::Hub>) -> Self {
        self.roles = Some(roles);
        self
    }

    /// Counts a role's runs in `seats`, as every process of the home does.
    #[must_use]
    pub(crate) fn with_seats(mut self, seats: Option<Arc<crate::run::seats::SeatBook>>) -> Self {
        if let (Some(hub), Some(book)) = (&self.roles, &seats) {
            hub.keeps(Arc::clone(book));
        }
        self.seats = seats;
        self
    }

    /// Answers `usage/*` from this log.
    #[must_use]
    pub(crate) fn with_usage(mut self, usage: Arc<crate::usage_log::UsageLog>) -> Self {
        self.usage = Some(usage);
        self
    }

    /// Answers `telemetry/*` from `telemetry`.
    #[must_use]
    pub(crate) fn with_telemetry(mut self, telemetry: Arc<crate::telemetry::Telemetry>) -> Self {
        self.telemetry = telemetry;
        self
    }

    fn usage_call(&self, method: &str, params: &Value) -> Result<Value, (i32, String)> {
        let log = self
            .usage
            .as_ref()
            .ok_or((REFUSED, "this host keeps no usage records".to_owned()))?;
        match method {
            "usage/summary" => {
                let asked: crate::usage_log::SummaryParams = params::read(method, params)?;
                log.summary(&asked)
                    .map(|summary| params::reply(&summary))
                    .map_err(|what| bad(&what))
            }
            _ => {
                let mut answer = log.limits();
                self.fill_limit_providers(&mut answer);
                Ok(answer)
            }
        }
    }

    fn fill_limit_providers(&self, answer: &mut Value) {
        let Some(entries) = answer.get_mut("accounts").and_then(Value::as_array_mut) else {
            return;
        };
        let config = self
            .accounts
            .as_ref()
            .and_then(|accounts| accounts.config().ok());
        for entry in entries {
            let Some(fields) = entry.as_object_mut() else {
                continue;
            };
            let existing = fields
                .get("provider")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty());
            let canonical = existing
                .and_then(|value| {
                    canonical_usage_provider(config.as_ref(), value)
                        .or_else(|| Some(value.to_owned()))
                })
                .or_else(|| {
                    fields
                        .get("account")
                        .and_then(Value::as_str)
                        .and_then(|account| canonical_usage_provider(config.as_ref(), account))
                });
            if let Some(provider) = canonical {
                fields.insert("provider".to_owned(), Value::String(provider));
            }
        }
    }

    /// What `entry` lists before a session starts, as `options/choices` answers it, for a task's source: `None` when this host
    /// manages no accounts or the entry cannot be asked.
    pub(crate) fn delegation_choices(
        &self,
        caller: &Caller,
        entry: &str,
        account: Option<&str>,
    ) -> Option<Value> {
        let mut params = json!({"entry": entry});
        if let Some(account) = account {
            params["account"] = json!(account);
        }
        choices::call(self.accounts().ok()?, caller, &params).ok()
    }

    /// canoa.cfg as the host serves it, for what the loaded agents say of themselves; a host that keeps no accounts has none, and
    /// then only the bundled agents are loaded.
    fn loaded_config(&self) -> Result<crate::config::Config, (i32, String)> {
        match &self.accounts {
            Some(accounts) => accounts.config(),
            // A host that manages no accounts still reads the canoa.cfg it edits, so what the file says (the providers it leaves
            // off) is what a listing says.
            None => match self.files.config_store() {
                Some(store) => crate::config::Config::from_store(store)
                    .map_err(|error| (REFUSED, error.to_string())),
                None => crate::config::Config::from_str_in("", Path::new("."))
                    .map_err(|error| (REFUSED, error.to_string())),
            },
        }
    }

    /// Puts in `proofs` what canoa.cfg records now for each extension, since the Store may have updated one while the host ran.
    /// One the file no longer records, or a file that cannot be read, leaves what was recorded when the host started.
    pub(crate) fn recorded_now(&self, proofs: &mut [crate::provider::ExtensionProof]) {
        if proofs.is_empty() {
            return;
        }
        let Ok(config) = self.loaded_config() else {
            return;
        };
        for proof in proofs {
            let now = config
                .extensions
                .iter()
                .find(|each| each.name == proof.name);
            if let Some(check) = now.and_then(|each| each.check.clone()) {
                proof.check = check;
            }
        }
    }

    /// The host's home, where the secrets of a Settings section are kept under; none for a host that manages no accounts.
    fn section_home(&self) -> Option<&Path> {
        self.accounts.as_ref().map(|accounts| accounts.home_dir())
    }

    fn accounts(&self) -> Result<&accounts::Accounts, (i32, String)> {
        self.accounts
            .as_ref()
            .ok_or((REFUSED, "this host does not manage accounts".to_owned()))
    }

    /// Whether `caller` may call the control method `method` of a layer: it holds the grant the layer names, or `services.setup`.
    fn allow_layer(
        &self,
        caller: &Caller,
        layers: &crate::layers::Layers,
        method: &str,
    ) -> Result<(), (i32, String)> {
        let grant = layers
            .grant_of(method)
            .and_then(|name| Grant::named(&name))
            .unwrap_or(Grant::ServicesSetup);
        allow(caller, grant)
    }

    /// Whether `caller` may call the control method `method` of a service: `services.setup`, or the narrower grant the service
    /// declares when it names one (`asks` for `asks/*`).
    fn allow_service(&self, caller: &Caller, method: &str) -> Result<(), (i32, String)> {
        if caller.may(Grant::ServicesSetup) {
            return Ok(());
        }
        let grant = self
            .services
            .as_ref()
            .and_then(|services| services.grant_of(method))
            .and_then(|name| Grant::named(&name))
            .unwrap_or(Grant::ServicesSetup);
        allow(caller, grant)
    }

    /// The stores of the generation of libraries now in force: the stores this host was given or built, with the Store types the
    /// extensions of that generation add. Made again when a generation is published, never when it is not.
    fn stores(&self) -> Result<Arc<Stores>, (i32, String)> {
        let base = self
            .stores
            .get_or_init(|| {
                let config = self.loaded_config().unwrap_or_else(|_| {
                    crate::config::Config::from_str_in("", Path::new("."))
                        .expect("an empty configuration parses")
                });
                Stores::built_in(&config).map(|stores| stores.with_caches(Arc::clone(&self.caches)))
            })
            .as_ref()
            .map_err(|why| (REFUSED, format!("this host keeps no programs: {why}")))
            .inspect(|stores| {
                stores.jobs().seal_with(|| {
                    let hub = self.sealer.as_ref().map(|sealer| Arc::clone(&sealer.0));
                    Arc::new(move |owner: &str| {
                        hub.as_ref()?
                            .asker_of((owner != Caller::Owner.owner()).then_some(owner))
                    })
                });
                stores.jobs().tell_failures(|| {
                    let notices = self.notices.clone();
                    Arc::new(move || {
                        if let Some(hub) = &notices {
                            drop(hub.fire("update_failed", crate::notify::Occurrence::default()));
                        }
                    })
                });
            })?;
        let current = self.generations.as_ref().map(|each| each.current());
        let epoch = current.as_ref().map_or(0, |each| each.epoch());
        let mut held = self
            .stores_at
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((at, stores)) = held.as_ref()
            && *at == epoch
        {
            return Ok(Arc::clone(stores));
        }
        let made = Arc::new(match &current {
            Some(generation) => base
                .clone()
                .extended(&generation.config().extensions)
                .with_overlay_extensions(generation.config()),
            None => base.clone(),
        });
        *held = Some((epoch, Arc::clone(&made)));
        Ok(made)
    }
}

/// Canonical provider `groupId` (`harness` if agent-owned, else maker provider id) for a usage row whose account id is `account_id`.
pub(super) fn canonical_usage_provider(
    config: Option<&crate::config::Config>,
    account_id: &str,
) -> Option<String> {
    if account_id.is_empty() {
        return None;
    }
    let local = account_id
        .strip_prefix("local:")
        .or_else(|| account_id.strip_suffix(":local"));
    if let Some(config) = config {
        let catalogs = crate::accounts::matching::Catalogs::new(config);
        if let Some(account) = config
            .accounts
            .values()
            .find(|account| account.usage_id() == account_id)
            && let Some((made, _)) = catalogs.made(&account.kind)
        {
            return Some(made.harness.unwrap_or(made.provider));
        }
        let providers = crate::accounts::providers::all(config);
        let from_providers = |candidate: &str| -> Option<String> {
            providers.iter().find_map(|listed| {
                (listed.harness.as_deref() == Some(candidate) || listed.id == candidate)
                    .then(|| listed.harness.clone().unwrap_or_else(|| listed.id.clone()))
            })
        };
        if let Some(harness) = local {
            if let Some(found) = from_providers(harness) {
                return Some(found);
            }
            if catalogs.harnesses().iter().any(|known| known == harness) {
                return Some(harness.to_owned());
            }
        }
        if let Some(found) = from_providers(account_id) {
            return Some(found);
        }
    }
    let bundled = local.unwrap_or(account_id);
    crate::bundled::harness_sources()
        .any(|(_, harness)| harness == bundled)
        .then(|| bundled.to_owned())
}

fn bad(what: &str) -> (i32, String) {
    (BAD_PARAMS, what.to_owned())
}

/// `params[key]` as text: `None` when absent or null.
fn text_param<'a>(params: &'a Value, key: &str) -> Result<Option<&'a str>, (i32, String)> {
    match params.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text)),
        Some(_) => Err(bad(&format!("{key} is text"))),
    }
}

#[derive(serde::Serialize)]
struct FieldRefusal<'a> {
    keyword: &'static str,
    member: &'a str,
    setting: &'a str,
}

#[derive(serde::Serialize)]
struct RefusalMessage<'a> {
    code: i32,
    message: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    data: Option<FieldRefusal<'a>>,
}

fn error_line(id: &Value, code: i32, message: &str) -> Vec<u8> {
    // The one place a refusal of a saved secret is written: its sentence, and the two members as data.
    let refused = canoa::destination::Refused::from_wire(message);
    let sentence;
    let mut data = None;
    let message = if let Some(refused) = &refused {
        sentence = refused.to_string();
        data = Some(FieldRefusal {
            keyword: match refused.why {
                canoa::destination::Why::Changed => "enterAgain",
                canoa::destination::Why::Named => "needsSecrets",
            },
            member: &refused.secret,
            setting: &refused.setting,
        });
        &sentence
    } else {
        message
    };
    let error = RefusalMessage {
        code,
        message,
        data,
    };
    serde_json::to_vec(&json!({"jsonrpc": "2.0", "id": id, "error": error})).unwrap_or_default()
}

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        })
}

/// Whether `line` is a request for a terminal, which needs the link it came on to push the shell's output back.
fn is_terminal(line: &[u8]) -> bool {
    line.windows(b"terminal/".len())
        .any(|window| window == b"terminal/")
        && serde_json::from_slice::<Value>(line).is_ok_and(|request| {
            request.get("id").is_some()
                && request
                    .get("method")
                    .and_then(Value::as_str)
                    .is_some_and(|method| method.starts_with("terminal/"))
        })
}

/// Whether `line` is a request that belongs to the link it came on: `notify/subscribe` and `notify/attended`.
fn is_notify_link(line: &[u8]) -> bool {
    line.windows(b"notify/".len())
        .any(|window| window == b"notify/")
        && serde_json::from_slice::<Value>(line).is_ok_and(|request| {
            request.get("id").is_some()
                && request
                    .get("method")
                    .and_then(Value::as_str)
                    .is_some_and(notify::is_link_method)
        })
}

/// Whether `line` is `asks/watch`, subscribing this link to `asks/changed` pushes alone.
fn is_asks_watch(line: &[u8]) -> bool {
    line.windows(b"asks/watch".len())
        .any(|window| window == b"asks/watch")
        && serde_json::from_slice::<coqui_acp_api::jsonrpc::Request>(line)
            .is_ok_and(|request| notify::is_asks_watch(&request.method))
}

/// Whether `line` is `accounts/sign_ins` asking to hear of every change on its link.
fn is_sign_ins_watch(line: &[u8]) -> bool {
    line.windows(b"accounts/sign_ins".len())
        .any(|window| window == b"accounts/sign_ins")
        && serde_json::from_slice::<Value>(line).is_ok_and(|request| {
            request.get("id").is_some()
                && request.get("method").and_then(Value::as_str) == Some("accounts/sign_ins")
                && request
                    .get("params")
                    .and_then(|params| params.get("watch"))
                    .is_some_and(|watch| watch.as_bool() == Some(true))
        })
}

/// Whether `line` is `store/jobs` asking to hear of every change on its link.
fn is_jobs_watch(line: &[u8]) -> bool {
    line.windows(b"store/jobs".len())
        .any(|window| window == b"store/jobs")
        && serde_json::from_slice::<Value>(line).is_ok_and(|request| {
            request.get("id").is_some()
                && request.get("method").and_then(Value::as_str) == Some("store/jobs")
                && request
                    .get("params")
                    .and_then(|params| params.get("watch"))
                    .is_some_and(|watch| watch.as_bool() == Some(true))
        })
}

impl Control {
    /// Whether `line` is a request that talks on the link while it runs.
    fn is_apply(&self, line: &[u8]) -> bool {
        serde_json::from_slice::<Value>(line).is_ok_and(|request| {
            request.get("id").is_some()
                && request
                    .get("method")
                    .and_then(Value::as_str)
                    .is_some_and(|method| {
                        method == "store/apply"
                            || method == "host/pair"
                            || self
                                .layers
                                .as_ref()
                                .is_some_and(|layers| layers.is_asking(method))
                    })
        })
    }
}

impl Control {
    /// An install or an update ended in failure: the person is told when canoa.cfg says so.
    pub(crate) fn update_failed(&self) {
        self.telemetry.update_failed();
        if let Some(hub) = &self.notices {
            drop(hub.fire("update_failed", crate::notify::Occurrence::default()));
        }
    }

    /// `notify/subscribe` and `notify/attended`, for the window whose link `notices` is.
    fn notify_link(&self, caller: &Caller, notices: &notify::Link, line: &[u8]) -> Vec<u8> {
        let request: Value = serde_json::from_slice(line).unwrap_or(Value::Null);
        let id = request.get("id").cloned().unwrap_or(Value::Null);
        let outcome = allow(caller, Grant::Notify).and_then(|()| {
            let method = request.get("method").and_then(Value::as_str).unwrap_or("");
            notices.call(method, request.get("params").unwrap_or(&Value::Null))
        });
        if outcome.is_ok() {
            notices.read_services(
                caller.may(Grant::ServicesSetup),
                caller.may(Grant::Asks) || caller.may(Grant::ServicesSetup),
            );
        }
        match outcome {
            Ok(result) => {
                serde_json::to_vec(&json!({"jsonrpc": "2.0", "id": id, "result": result}))
                    .unwrap_or_default()
            }
            Err((code, message)) => error_line(&id, code, &message),
        }
    }

    /// `asks/watch`: subscribes the link to `asks/changed` pushes alone, for a key holding `asks` or `services.setup`.
    fn asks_watch(&self, caller: &Caller, notices: &notify::Link, line: &[u8]) -> Vec<u8> {
        #[derive(serde::Serialize)]
        struct Empty {}
        use coqui_acp_api::jsonrpc::{Carried, Request, Response, RpcError};
        let Ok(request) = serde_json::from_slice::<Request>(line) else {
            return Vec::new();
        };
        let allowed = if caller.may(Grant::ServicesSetup) {
            Ok(())
        } else {
            allow(caller, Grant::Asks)
        };
        let response = match allowed.and_then(|()| notices.watch_asks()) {
            Ok(()) => Response::<Empty, Carried>::ok(request.id, Empty {}),
            Err((code, message)) => Response::<Empty, Carried>::failed(
                request.id,
                RpcError::new(i64::from(code), message),
            ),
        };
        serde_json::to_vec(&response).unwrap_or_default()
    }

    /// `store/jobs` with `watch`: the list now, and from then on `store/job` notifications on this link.
    fn jobs_watch(&self, caller: &Caller, watch: &store_jobs::Watch, line: &[u8]) -> Vec<u8> {
        let request: Value = serde_json::from_slice(line).unwrap_or(Value::Null);
        let id = request.get("id").cloned().unwrap_or(Value::Null);
        let outcome = allow(caller, Grant::StorePrograms)
            .and_then(|()| self.stores())
            .map(|stores| {
                // Started before the list is read, so a change between the two is heard of twice and never missed.
                watch.start(stores.jobs());
                json!({"jobs": stores.jobs().rows(), "watching": true})
            });
        match outcome {
            Ok(result) => {
                serde_json::to_vec(&json!({"jsonrpc": "2.0", "id": id, "result": result}))
                    .unwrap_or_default()
            }
            Err((code, message)) => error_line(&id, code, &message),
        }
    }

    /// `accounts/sign_ins` with `watch`: the list now, and from then on `accounts/sign_in` notifications on this link.
    fn sign_ins_watch(&self, caller: &Caller, watch: &sign_ins::Watch, line: &[u8]) -> Vec<u8> {
        use coqui_acp_api::jsonrpc::{Carried, Request, Response, RpcError};
        let Ok(request) = serde_json::from_slice::<Request>(line) else {
            return Vec::new();
        };
        let response =
            match allow(caller, Grant::Accounts).and_then(|()| self.accounts().map(|_| ())) {
                Ok(()) => {
                    // Started before the list is read, so a change between the two is heard of twice and never missed.
                    watch.start(&self.sign_ins, caller);
                    let listed = sign_ins::Listed {
                        sign_ins: self.sign_ins.list(caller, true),
                        watching: true,
                    };
                    Response::<sign_ins::Listed, Carried>::ok(request.id, listed)
                }
                Err((code, message)) => Response::<sign_ins::Listed, Carried>::failed(
                    request.id,
                    RpcError::new(i64::from(code), message),
                ),
            };
        serde_json::to_vec(&response).unwrap_or_default()
    }

    /// A `terminal/*` request, for the terminals of the link it came on.
    fn terminal<C: Channel>(
        &self,
        caller: &Caller,
        link: &terminal::Link<'_, '_, C>,
        line: &[u8],
    ) -> Vec<u8> {
        let request: Value = serde_json::from_slice(line).unwrap_or(Value::Null);
        let id = request.get("id").cloned().unwrap_or(Value::Null);
        let outcome = allow(caller, Grant::Terminal).and_then(|()| {
            let method = request.get("method").and_then(Value::as_str).unwrap_or("");
            let params = request.get("params").unwrap_or(&Value::Null);
            link.call(method, params).map_err(|fail| match fail {
                terminal::Fail::Bad(what) => (BAD_PARAMS, what),
                terminal::Fail::Refused(what) => (REFUSED, what),
                terminal::Fail::NotFound(what) => (NOT_FOUND, what),
            })
        });
        match outcome {
            Ok(result) => {
                serde_json::to_vec(&json!({"jsonrpc": "2.0", "id": id, "result": result}))
                    .unwrap_or_default()
            }
            Err((code, message)) => error_line(&id, code, &message),
        }
    }

    /// `store/apply` on `channel`, which carries its progress and questions until the answer.
    fn apply<C: Channel>(&self, caller: &Caller, line: &[u8], channel: &C) -> Vec<u8> {
        let request: Value = serde_json::from_slice(line).unwrap_or(Value::Null);
        let id = request.get("id").cloned().unwrap_or(Value::Null);
        if request.get("method").and_then(Value::as_str) == Some("host/pair") {
            return hosting::pair(
                caller,
                self.pairing.as_ref(),
                self.trust.as_ref(),
                &self.pairings,
                line,
                channel,
                &|other| self.handle(caller, other),
            );
        }
        if let Some(layers) = self.layers.as_ref().filter(|layers| {
            request
                .get("method")
                .and_then(Value::as_str)
                .is_some_and(|method| layers.is_asking(method))
        }) {
            let method = request.get("method").and_then(Value::as_str).unwrap_or("");
            if let Err((code, message)) = self.allow_layer(caller, layers, method) {
                return error_line(&id, code, &message);
            }
            let peer = match caller {
                Caller::Owner => None,
                Caller::Peer { id, .. } => Some(id.as_str()),
            };
            let asker = self
                .sealer
                .as_ref()
                .and_then(|sealer| sealer.0.asker_of(peer));
            return layers.control_asking(
                &request,
                asker.as_ref(),
                self.sealer
                    .as_ref()
                    .map_or(crate::secrets::ask::ASK_WAIT, |sealer| sealer.1),
                channel,
                &|other| self.handle(caller, other),
            );
        }
        if let Err((code, message)) = allow(caller, Grant::StorePrograms) {
            return error_line(&id, code, &message);
        }
        match self.stores() {
            Ok(stores) => {
                // A job that fails tells the person itself, whether or not a link follows it.
                stores.apply(caller.owner(), &request, channel, &|other| {
                    self.handle(caller, other)
                })
            }
            Err((code, message)) => error_line(&id, code, &message),
        }
    }
}

/// A link being served: counted while it lasts, which is what the background renewal waits for.
struct Connected<'a>(&'a AtomicUsize);

impl<'a> Connected<'a> {
    fn new(count: &'a AtomicUsize) -> Self {
        count.fetch_add(1, Ordering::SeqCst);
        Self(count)
    }
}

impl Drop for Connected<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Control {
    /// Starts the thread that, every `[host.store] refresh_every` while a link is being served, asks again what the Store keeps
    /// that is past its time: the publishers' newest versions, the overlays' looks, the catalogs' index, the models of each type and the catalogs read through a source. Nothing is asked that was never asked
    /// before, and nothing while no client is connected. The thread ends once the host is `stopped`. Zero starts none.
    pub(crate) fn keep_fresh(
        self: &Arc<Self>,
        stopped: Arc<AtomicBool>,
    ) -> Option<std::thread::JoinHandle<()>> {
        let every = self.caches.refresh_every;
        if every.is_zero() {
            return None;
        }
        let weak = Arc::downgrade(self);
        std::thread::Builder::new()
            .name("store-refresh".to_owned())
            .spawn(move || {
                let step = every.min(Duration::from_millis(50));
                let mut last = std::time::Instant::now();
                loop {
                    std::thread::sleep(step);
                    let Some(control) = weak.upgrade() else {
                        return;
                    };
                    // The host's end waits for this thread, whether or not a key may ask it to stop.
                    if stopped.load(Ordering::SeqCst) {
                        return;
                    }
                    if last.elapsed() < every {
                        continue;
                    }
                    last = std::time::Instant::now();
                    if control.clients.load(Ordering::SeqCst) > 0 {
                        control.renew_stale();
                    }
                }
            })
            .ok()
    }

    /// Looks, in the background, at the source of each installed overlay, as the host starts: whether any holds something newer.
    pub(crate) fn look_at_overlays(&self) {
        self.overlays.look_in_background(self.caches.latest.ttl());
    }

    /// Asks again, on this thread, what the Store keeps that is past its time.
    pub(crate) fn renew_stale(&self) {
        let _ = self.overlays.look_at_all(self.caches.latest.ttl(), false);
        let section = self.store_section();
        if self.stores.get().is_some_and(Result::is_ok)
            && let Ok(stores) = self.stores()
        {
            stores.refresh_latest();
            stores.refresh_models();
            stores.refresh_sources(&section);
            for request in self.caches.catalog.due() {
                let _ = self.store_catalog(&Caller::Owner, &request);
            }
        }
        self.index.use_sources(self.content_sources());
        self.index.keep_fresh(
            &self.overlays,
            &crate::store::index::catalog_rows(crate::store::catalogs::table_of(
                &section, "overlays",
            )),
        );
        self.index
            .keep_fresh(&self.overlays, &self.extension_rows());
    }
}

/// Answers `channel`'s requests as `caller` until it closes or the host stops it.
pub(crate) fn serve<C: Channel>(control: &Control, caller: &Caller, channel: &C) {
    let _connected = Connected::new(&control.clients);
    // What this link's requests unlock ends with it.
    let link = link::Link::open();
    // A link that may read roles is told as they move sessions.
    let roles = control
        .roles
        .as_deref()
        .filter(|_| caller.may(Grant::Accounts))
        .map(crate::roles::Hub::watch);
    // The shells this link opens run on threads of this scope, and end with the link.
    std::thread::scope(|scope| {
        let terminals = terminal::Link::new(scope, channel, &control.terminals);
        let notices = notify::Link::new(control.notices.clone());
        let jobs = store_jobs::Watch::default();
        let sign_ins = sign_ins::Watch::default();
        serve_requests(
            scope,
            control,
            caller,
            channel,
            (&terminals, &notices, roles.as_ref(), &jobs, &sign_ins),
            link.id(),
        );
        // A reader waiting to hand output to a link that nobody reads is let go by closing it.
        terminals.close_all();
        channel.close();
    });
}

/// Reads `channel`'s requests and answers them. A request that only needs `handle` is answered on a thread of `scope`, so a slow
/// one never holds up the rest and answers come back in the order they are ready, each under its request's `id`; a client that
/// relies on the effect of one request waits for its answer first. `store/apply` and the other requests that talk on the link
/// while they run, and `terminal/*`, are answered here, in order, since they read or write the link themselves.
fn serve_requests<'scope, 'env, C: Channel>(
    scope: &'scope std::thread::Scope<'scope, 'env>,
    control: &'env Control,
    caller: &'env Caller,
    channel: &'env C,
    (terminals, notices, roles, jobs, sign_ins): (
        &terminal::Link<'_, '_, C>,
        &notify::Link,
        Option<&std::sync::mpsc::Receiver<Value>>,
        &store_jobs::Watch,
        &sign_ins::Watch,
    ),
    link: u64,
) {
    let mut last = std::time::Instant::now();
    let running = Arc::new(AtomicUsize::new(0));
    loop {
        // What roles did since the last look goes to the link first, in the order it happened.
        while let Some(note) = roles.and_then(|roles| roles.try_recv().ok()) {
            if channel.send(note.to_string().as_bytes()).is_err() {
                return;
            }
        }
        // What the notifications of this link have to say goes out whether or not the person is asking anything.
        for notice in notices
            .pending()
            .into_iter()
            .chain(jobs.pending())
            .chain(sign_ins.pending())
        {
            if channel.send(&notice).is_err() {
                return;
            }
        }
        match channel.receive(Some(POLL)) {
            Ok(Some(line)) => {
                last = std::time::Instant::now();
                if line.len() > MAX_REQUEST {
                    return;
                }
                let answer = if control.is_apply(&line) {
                    Some(control.apply(caller, &line, channel))
                } else if is_terminal(&line) {
                    Some(control.terminal(caller, terminals, &line))
                } else if is_notify_link(&line) {
                    Some(control.notify_link(caller, notices, &line))
                } else if is_asks_watch(&line) {
                    Some(control.asks_watch(caller, notices, &line))
                } else if is_jobs_watch(&line) {
                    Some(control.jobs_watch(caller, jobs, &line))
                } else if is_sign_ins_watch(&line) {
                    Some(control.sign_ins_watch(caller, sign_ins, &line))
                } else if running.load(Ordering::SeqCst) < IN_FLIGHT {
                    running.fetch_add(1, Ordering::SeqCst);
                    let running = Arc::clone(&running);
                    scope.spawn(move || {
                        let _answering = link::answering(link);
                        if let Some(answer) = control.handle(caller, &line) {
                            // A link that cannot be written ends the loop's next read.
                            let _ = channel.send(&answer);
                        }
                        control.stop_if_restarting();
                        running.fetch_sub(1, Ordering::SeqCst);
                    });
                    continue;
                } else {
                    let _answering = link::answering(link);
                    control.handle(caller, &line)
                };
                let sent = answer.is_none_or(|answer| channel.send(&answer).is_ok());
                control.stop_if_restarting();
                if !sent {
                    return;
                }
            }
            Err(Failure::Timeout) => {
                // A key's connection that says nothing is ended; the app's own link lasts as long as the host.
                // A shell the person left running is not silence: its output is what the link is for, and a request still
                // being answered is not silence either.
                if matches!(caller, Caller::Peer { .. })
                    && last.elapsed() > IDLE
                    && !terminals.any_running()
                    && running.load(Ordering::SeqCst) == 0
                {
                    return;
                }
            }
            Ok(None) | Err(_) => return,
        }
    }
}

use canoa::owned_files::restrict;
pub(crate) use canoa::owned_files::{owned_dir, owned_file, private_dir};

mod account_keeping;
pub(crate) mod accounts;
mod accounts_rows;
#[cfg(test)]
mod accounts_rows_tests;
#[cfg(test)]
mod advanced_tests;
mod agent_entries;
pub(crate) mod assist_lend;
mod assist_stream;
mod assist_voice;
#[cfg(test)]
mod assist_voice_tests;
mod assistant;
#[cfg(test)]
mod catalog_layers_tests;
mod catalog_read;
#[cfg(test)]
mod catalog_read_tests;
mod catalog_set;
#[cfg(test)]
mod catalog_set_tests;
mod catalog_types;
#[cfg(test)]
mod catalog_types_tests;
mod changes;
#[cfg(test)]
mod changes_tests;
mod choices;
mod content_read;
#[cfg(test)]
mod content_read_tests;
mod content_schemes;
#[cfg(test)]
mod content_schemes_tests;
pub(crate) mod discover;
mod dispatch;
mod environments;
mod extension_install;
#[cfg(test)]
mod extension_install_tests;
pub(crate) mod file_viewers;
mod files;
#[cfg(test)]
mod files_read_tests;
#[cfg(test)]
mod files_tests;
#[cfg(test)]
mod files_write_tests;
#[cfg(test)]
mod folders_tests;
mod grants;
mod history_stores;
#[cfg(test)]
mod history_stores_tests;
pub(crate) mod hosting;
#[cfg(test)]
mod hosting_tests;
mod import;
#[cfg(test)]
mod import_tests;
mod index;
pub(crate) mod index_rows;
mod kb_offers;
#[cfg(test)]
mod kb_offers_tests;
mod kb_rows;
mod ledger;
mod link;
mod looks;
#[cfg(test)]
mod looks_tests;
mod network_routes;
#[cfg(test)]
mod network_routes_tests;
pub(crate) mod notify;
#[cfg(test)]
mod notify_tests;
#[cfg(test)]
mod own_tests;
pub(crate) mod panel_tabs;
pub(super) mod params;
mod pools;
mod pools_rows;
#[cfg(test)]
mod pools_tests;
mod portal_instances;
#[cfg(all(unix, feature = "portal"))]
mod portal_rows;
#[cfg(all(test, unix, feature = "portal"))]
mod portal_tests;
pub(crate) mod profile_items;
mod provider_rows;
pub(crate) mod providers;
#[cfg(test)]
mod providers_tests;
mod roles;
mod roles_rows;
mod route_unlock;
#[cfg(test)]
mod route_unlock_tests;
mod routes;
mod say;

mod say_rows;
#[cfg(test)]
mod say_tests;
mod secret_shares;
#[cfg(test)]
mod secret_shares_tests;
#[cfg(test)]
mod secrets_tests;
#[cfg(test)]
mod services_tests;
pub(crate) mod settings_sections;
#[cfg(test)]
mod settings_sections_input_tests;
mod setup;
#[cfg(test)]
mod setup_tests;
mod source_form;
mod speech;

#[cfg(test)]
mod assist_lend_tests;
#[cfg(test)]
mod source_check_tests;
pub(crate) mod speech_accounts;
#[cfg(test)]
mod speech_layers_tests;
#[cfg(test)]
mod speech_lend_tests;
mod speech_offers;
#[cfg(test)]
mod speech_origin_tests;
mod speech_route;
mod speech_rows;
#[cfg(test)]
mod speech_script_tests;
#[cfg(test)]
mod speech_tests;
mod state;
#[cfg(test)]
mod state_tests;
pub(crate) mod typed_wire;
#[cfg(test)]
mod typed_wire_tests;
#[cfg(all(test, windows))]
mod unc_tests;
mod usage_read;
#[cfg(test)]
mod workspace_tests;
pub(crate) use index::ToolsBackend;
mod account_move;
mod client_certificates;
#[cfg(test)]
mod client_certificates_tests;
mod fetch;
#[cfg(test)]
mod fetch_tests;
#[cfg(test)]
mod index_tests;
mod moves;
#[cfg(test)]
mod network_tests;
#[cfg(test)]
mod overlay_folders_tests;
mod overlays;
#[cfg(test)]
mod overlays_content_tests;
#[cfg(test)]
mod overlays_isolation_tests;
#[cfg(test)]
mod overlays_rows_tests;
#[cfg(test)]
mod overlays_tests;
#[cfg(test)]
mod overlays_updates_tests;
#[cfg(test)]
mod profiles_tests;
pub(crate) mod registry;
pub(crate) mod sealed;
pub(crate) mod sign_ins;
#[cfg(test)]
mod skill_scan_tests;
mod skill_search;
#[cfg(test)]
mod skills_tests;
mod store_jobs;
#[cfg(test)]
mod store_jobs_tests;
pub(super) mod store_rows;
pub(crate) mod stores;
#[cfg(test)]
mod telemetry_tests;
pub(crate) mod tunnel;
#[cfg(test)]
mod tunnel_tests;
#[cfg(test)]
mod words_tests;

#[cfg(test)]
mod concurrent_tests;

#[cfg(test)]
mod store_cache_tests;

#[cfg(test)]
mod store_open_tests;

#[cfg(test)]
mod tests;

impl Control {
    /// Ends the host if `host/restart` was asked: called once the answer to a request is sent, so the key that asked has it.
    fn stop_if_restarting(&self) {
        if self.restart_due.swap(false, Ordering::SeqCst)
            && let Some(stop) = &self.stop
        {
            stop.store(true, Ordering::SeqCst);
        }
    }

    /// `host/restart`: ends the host once this answer is sent.
    fn restart_now(&self) -> Result<Value, (i32, String)> {
        if self.stop.is_none() {
            return Err((
                REFUSED,
                "restart is not available: no supervisor starts this host again".to_owned(),
            ));
        }
        // An install the host ends half way is lost: the staged copy is swept when the shelf is next used.
        if let Some(Ok(stores)) = self.stores.get()
            && stores.installing()
        {
            return Err((
                REFUSED,
                "a Store install is running and a restart would end it: ask again when it has finished".to_owned(),
            ));
        }
        self.restart.store(true, Ordering::SeqCst);
        self.restart_due.store(true, Ordering::SeqCst);
        Ok(json!({"restarting": true}))
    }
}

impl Control {
    /// Whether `caller` may name the place on this computer that `repo` stands for.
    fn may_read_source(&self, caller: &Caller, repo: &str) -> bool {
        self.files.may_read_source(caller, repo)
    }
}
