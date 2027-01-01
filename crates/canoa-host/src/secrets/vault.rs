//! What the host knows of the person's secrets: the providers that hold them (`[secrets]` of canoa.cfg), and a cache in memory of what
//! has been given for as long as the person chose. An agent's request for a secret by name is answered from here when it can be,
//! without asking the person, and the form that does ask offers how long the answer is kept.
//!
//! A value is kept no longer than the shorter of what the person chose and what its provider said of it, so a token that expires
//! is asked for again after it does. A value kept for one session ends with it. Nothing here writes a value to a log, an error or a
//! listing: the table the person sees holds names, where each came from and how long it has left.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "locks and the clock are std's"
)]

use canoa::brand::CONFIG_FILE;
use core::time::Duration;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{SystemTime, UNIX_EPOCH};

use canoa::secret_provider::{Keeping, Named, Names, SecretProvider, name_problem};
use canoa_guacara::GuacaraSecrets;
use coqui_acp_api::ProcessSpawner;
use coqui_acp_api::guatiao::library::Object;
use serde_json::{Value, json};
use zeroize::Zeroizing;

use super::catalog::{Catalog, Discovered, Listed};
use super::settings::{Entry, FORM, Keep, Settings};
use crate::generation::Following;

pub(crate) use unlock::{EntryLock, Opened};

/// Where `[secrets]` is read from each time it is needed, so a change of canoa.cfg applies at once.
pub(crate) type Source = Arc<dyn Fn() -> Result<Option<Value>, String> + Send + Sync>;

type Clock = Arc<dyn Fn() -> u64 + Send + Sync>;

/// How deep a setting that names another secret may lead: a vault opened by one that is opened by another.
const MAX_DEPTH: usize = 4;

/// Whose a cached secret is.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Scope {
    /// The session that asked for it.
    Session(String),
    /// Every session, until Canoa closes or its end.
    Process,
}

struct Cached {
    value: Zeroizing<String>,
    scope: Scope,
    /// Milliseconds on the clock at which it stops being good; none when it lasts as long as Canoa does.
    until: Option<u64>,
    /// The entry that gave it, or `form` for what the person typed.
    entry: String,
}

/// How a row of the table is kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Kept {
    /// In memory for one session.
    Session(String),
    /// In memory until Canoa closes or the time left runs out.
    Process,
    /// In a provider's own store.
    Stored,
}

/// One secret the person can see: where it is, what it is called and how long it has left, never what it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Row {
    pub(crate) provider: String,
    pub(crate) name: String,
    pub(crate) kept: Kept,
    /// Seconds until it stops being good, rounded up; none when it lasts as long as it is kept.
    pub(crate) expires_in: Option<u64>,
    /// Whether another program wrote it: an entry of the store the provider shares, which Canoa lists and reads but did not make.
    pub(crate) foreign: bool,
    /// What the store says of a foreign entry besides its name.
    pub(crate) summary: Option<String>,
    /// Whether forgetting it reaches where it is kept. False for what a provider that lists and cannot store holds: forgetting it
    /// only drops what the host cached of it, and the provider's own copy stays.
    pub(crate) can_forget: bool,
    /// Whether another entry holds the same vault with another content: the two are copies that differ.
    pub(crate) copy: bool,
}

impl Row {
    pub(crate) fn json(&self) -> Value {
        let (scope, session) = match &self.kept {
            Kept::Session(id) => ("session", Some(id.as_str())),
            Kept::Process => ("process", None),
            Kept::Stored => ("stored", None),
        };
        json!({
            "provider": self.provider, "name": self.name, "kept": scope,
            "session": session, "expires_in": self.expires_in,
            "foreign": self.foreign, "summary": self.summary, "can_forget": self.can_forget,
            "copy": self.copy,
        })
    }
}

/// An entry whose names could not be read, and why, in words that hold no value.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub(crate) struct Unread {
    pub(crate) provider: String,
    pub(crate) why: String,
}

/// What the page shows of the secrets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Listing {
    pub(crate) rows: Vec<Row>,
    pub(crate) unread: Vec<Unread>,
}

/// Makes the spawner a provider is handed for one call.
type Spawners = Arc<dyn Fn() -> Object<dyn ProcessSpawner> + Send + Sync>;

pub(crate) struct Vault {
    catalog: Mutex<Providers>,
    source: Mutex<Source>,
    cache: Mutex<HashMap<String, Cached>>,
    /// What the person typed to unlock an entry, by the entry's name, apart from `cache` so no request for a secret can reach it.
    unlocks: Mutex<HashMap<String, Cached>>,
    clock: Clock,
    spawners: Mutex<Spawners>,
    /// The host's home, where the vault of an entry that names no place of its own is.
    home: Mutex<Option<PathBuf>>,
    /// Whether an agent started this program, so that no other program is asked for its vaults: it would ask the person.
    for_agent: bool,
    /// How long an entry is waited for when the page asks all of them.
    patience: Duration,
    late: asking::Late,
    search: nearby::Search,
    /// The entries whose vault was opened, so that one taken out of the settings is closed.
    opened: Mutex<BTreeSet<String>>,
}

/// Where the vault finds the providers its entries name.
enum Providers {
    /// These, until the vault is configured again.
    Fixed(Arc<Catalog>),
    /// Those of the libraries of the generation in force.
    Following(Arc<Following<Catalog>>),
}

/// The vaults of this program, so that what one hears of a login the others do not answer with what it was.
static HERE: Mutex<Vec<Weak<Vault>>> = Mutex::new(Vec::new());

/// Drops what this program keeps in memory of the item `item` of the entry `entry`, which another program changed: it is asked for
/// again, and kept until its new end.
pub(crate) fn changed_elsewhere(entry: &str, item: &str) {
    let here: Vec<Arc<Vault>> = lock(&HERE).iter().filter_map(Weak::upgrade).collect();
    for vault in here {
        lock(&vault.cache)
            .retain(|name, cached| cached.entry != entry || name.split('#').next() != Some(item));
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn system_clock() -> Clock {
    Arc::new(|| {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| {
                u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
            })
    })
}

/// A provider's answer: the value and the end it gave itself.
struct Answer {
    value: Zeroizing<String>,
    expires_in: Option<u64>,
}

impl Vault {
    /// A vault of the built-in providers and no canoa.cfg: the form answers, and nothing is kept.
    pub(crate) fn new() -> Arc<Self> {
        Self::with_clock(Catalog::built_in(), Arc::new(|| Ok(None)), system_clock()).noted()
    }

    /// This vault, among those that are told of a change.
    fn noted(self: Arc<Self>) -> Arc<Self> {
        let mut here = lock(&HERE);
        here.retain(|vault| vault.strong_count() > 0);
        here.push(Arc::downgrade(&self));
        drop(here);
        self
    }

    pub(crate) fn with_clock(catalog: Catalog, source: Source, clock: Clock) -> Arc<Self> {
        Arc::new(Self {
            catalog: Mutex::new(Providers::Fixed(Arc::new(catalog))),
            source: Mutex::new(source),
            cache: Mutex::new(HashMap::new()),
            unlocks: Mutex::new(HashMap::new()),
            clock,
            spawners: Mutex::new(Arc::new(super::spawner::spawner)),
            home: Mutex::new(None),
            for_agent: false,
            patience: asking::PATIENCE,
            search: nearby::Search::default(),
            late: asking::Late::default(),
            opened: Mutex::new(BTreeSet::new()),
        })
    }

    /// A vault of the host's `catalog` that reads `[secrets]` from `section` (as it was when asked for), with the host's `home`: what a
    /// kind that keeps its secrets here, and runs outside the host's serving, holds.
    pub(crate) fn standalone(catalog: Catalog, section: Option<Value>, home: &Path) -> Arc<Self> {
        Self::standalone_in(catalog, section, home, crate::agent_mark::carried())
    }

    /// As [`Self::standalone`], in a program an agent started or in one it did not.
    // typed-boundary: free-form the `[secrets]` table, each entry its provider's own settings
    pub(crate) fn standalone_in(
        catalog: Catalog,
        section: Option<Value>,
        home: &Path,
        for_agent: bool,
    ) -> Arc<Self> {
        let mut vault = Self::with_clock(
            catalog,
            Arc::new(move || Ok(section.clone())),
            system_clock(),
        );
        if let Some(vault) = Arc::get_mut(&mut vault) {
            vault.for_agent = for_agent;
        }
        vault.set_home(home);
        vault.noted()
    }

    /// Tells the vault where the host's home is.
    pub(crate) fn set_home(&self, home: &Path) {
        *lock(&self.home) = Some(home.to_path_buf());
    }

    /// Hands providers `spawners` in place of this machine's: a test's stand-in for the programs they run.
    #[cfg(test)]
    pub(crate) fn with_spawners(self: &Arc<Self>, spawners: Spawners) -> Arc<Self> {
        *lock(&self.spawners) = spawners;
        Arc::clone(self)
    }

    /// The spawner for one call of a provider, which owns and destroys it.
    fn spawner(&self) -> Object<dyn ProcessSpawner> {
        let make = Arc::clone(&lock(&self.spawners));
        make()
    }

    /// Gives the vault these providers and where `[secrets]` is.
    #[cfg(test)]
    pub(crate) fn configure(&self, catalog: Catalog, source: Source) {
        *lock(&self.catalog) = Providers::Fixed(Arc::new(catalog));
        *lock(&self.source) = source;
    }

    /// As [`Vault::configure`], with the providers of the libraries of the generation in force when an entry is read, so a provider
    /// an extension installed into the running host can be named by the next one. What an entry already opened keeps its provider.
    pub(crate) fn configure_following(&self, catalog: Following<Catalog>, source: Source) {
        *lock(&self.catalog) = Providers::Following(Arc::new(catalog));
        *lock(&self.source) = source;
    }

    fn now(&self) -> u64 {
        (self.clock)()
    }

    fn settings(&self) -> Settings {
        let source = Arc::clone(&lock(&self.source));
        match source().and_then(|section| Settings::read(section.as_ref())) {
            Ok(settings) => {
                self.close_but(&settings);
                settings
            }
            Err(why) => {
                tracing::warn!("[secrets] is not used: {why}");
                Settings::default()
            }
        }
    }

    /// Closes the vaults of the entries that `settings` no longer has.
    fn close_but(&self, settings: &Settings) {
        let mut opened = lock(&self.opened);
        let gone: Vec<String> = opened
            .iter()
            .filter(|name| !settings.entries.contains_key(*name))
            .cloned()
            .collect();
        for name in gone {
            opened.remove(&name);
            canoa_guacara::close(&self.place(&name));
        }
    }

    fn catalog(&self) -> Arc<Catalog> {
        let following = match &*lock(&self.catalog) {
            Providers::Fixed(catalog) => return Arc::clone(catalog),
            Providers::Following(following) => Arc::clone(following),
        };
        following.get()
    }

    /// What the cache holds, with what ran out dropped.
    fn live(&self) -> MutexGuard<'_, HashMap<String, Cached>> {
        let now = self.now();
        let mut cache = lock(&self.cache);
        cache.retain(|_, cached| cached.until.is_none_or(|until| until > now));
        cache
    }

    /// The most a request waits for the person, whatever the agent asks for.
    pub(crate) fn max_wait(&self) -> core::time::Duration {
        core::time::Duration::from_secs(self.settings().max_wait)
    }

    /// The ways a typed secret may be kept, the one `[secrets] keep` names first, and `Remember` when there is a provider to keep it.
    pub(crate) fn keeps(&self) -> Vec<Keep> {
        let settings = self.settings();
        let mut keeps = vec![
            Keep::Once,
            Keep::Session,
            Keep::Close,
            Keep::Ttl(15 * 60),
            Keep::Ttl(60 * 60),
            Keep::Ttl(8 * 60 * 60),
            Keep::Ttl(24 * 60 * 60),
        ];
        if let Some(at) = keeps.iter().position(|keep| *keep == settings.first) {
            let first = keeps.remove(at);
            keeps.insert(0, first);
        } else {
            keeps.insert(0, settings.first);
        }
        if self.store_entry(&settings).is_some() {
            keeps.push(Keep::Store);
        }
        keeps
    }

    /// The entry "remember" keeps in, when it exists and can keep.
    fn store_entry(&self, settings: &Settings) -> Option<(String, Entry)> {
        let name = settings.store.as_ref()?;
        let entry = settings.entries.get(name)?;
        self.catalog()
            .info(&entry.provider)
            .is_some_and(|info| info.can_store)
            .then(|| (name.clone(), entry.clone()))
    }

    /// The secret `name` for `session`, from the cache or from the provider that answers for it, never by asking the person. `None`
    /// when nothing holds it: the caller then asks.
    pub(crate) fn recall(&self, session: &str, name: &str) -> Option<Zeroizing<Vec<u8>>> {
        self.find(Some(session), name)
            .map(|value| Zeroizing::new(value.as_bytes().to_vec()))
    }

    fn find(&self, session: Option<&str>, name: &str) -> Option<Zeroizing<String>> {
        if name_problem(name).is_some() {
            return None;
        }
        if let Some(value) = self.cached(session, name) {
            return Some(value);
        }
        let settings = self.settings();
        let mut asked: Vec<&str> = vec![settings.entry_for(name)];
        if let Some(store) = settings.store.as_deref()
            && !asked.contains(&store)
        {
            asked.push(store);
        }
        for entry_name in asked {
            if let Some(answer) = self.ask_entry(&settings, entry_name, name, 0) {
                self.keep_given(session, name, entry_name, &settings, &answer);
                return Some(answer.value);
            }
        }
        None
    }

    fn cached(&self, session: Option<&str>, name: &str) -> Option<Zeroizing<String>> {
        let cache = self.live();
        let cached = cache.get(name)?;
        let visible = match (&cached.scope, session) {
            (Scope::Process, _) => true,
            (Scope::Session(owner), Some(session)) => owner == session,
            (Scope::Session(_), None) => false,
        };
        visible.then(|| cached.value.clone())
    }

    /// What entry `entry_name` gives for `name`. An entry whose provider needs a person gives nothing here: only the form asks.
    fn ask_entry(
        &self,
        settings: &Settings,
        entry_name: &str,
        name: &str,
        depth: usize,
    ) -> Option<Answer> {
        let entry = settings.entries.get(entry_name)?;
        let catalog = self.catalog();
        if catalog.info(&entry.provider)?.needs_person {
            return None;
        }
        let provider = self.instance(&catalog, settings, entry_name, entry, depth)?;
        let read = self.unlocking(settings, entry_name, depth, &*provider, |provider| {
            provider.get(Named::new(name), self.spawner(), &crate::reach::host())
        });
        match read {
            Ok(held) => {
                if held.expires_in == Some(0) {
                    return None;
                }
                held.value.map(|value| Answer {
                    value: Zeroizing::new(value.expose().clone()),
                    expires_in: held.expires_in,
                })
            }
            Err(error) => {
                // The provider's words name what failed and never a value.
                tracing::info!(
                    entry = entry_name,
                    "a secret provider gave nothing: {}",
                    error.message()
                );
                None
            }
        }
    }

    /// An instance of `entry`'s provider, with each of its settings that names another secret given that secret.
    fn instance(
        &self,
        catalog: &Catalog,
        settings: &Settings,
        entry_name: &str,
        entry: &Entry,
        depth: usize,
    ) -> Option<Arc<dyn SecretProvider>> {
        let made = self.made(catalog, settings, entry_name, entry, depth);
        made.inspect_err(|why| {
            tracing::info!(
                entry = entry_name,
                provider = entry.provider,
                "a secret provider cannot be made: {why}"
            );
        })
        .ok()
    }

    /// As [`Self::instance`], with why there is none, in words that hold no value.
    fn made(
        &self,
        catalog: &Catalog,
        settings: &Settings,
        entry_name: &str,
        entry: &Entry,
        depth: usize,
    ) -> Result<Arc<dyn SecretProvider>, String> {
        if self.is_closed(catalog, entry) {
            return Ok(Arc::new(super::closed::Closed));
        }
        let config = self.configured(catalog, settings, entry_name, entry, depth)?;
        let home = lock(&self.home).clone();
        let place = self.place(entry_name);
        catalog.instance(&entry.provider, &place, home.as_deref(), &config)
    }

    /// Whether `entry` is another program's vault, which a program an agent started does not ask for.
    fn is_closed(&self, catalog: &Catalog, entry: &Entry) -> bool {
        self.for_agent && catalog.closed_to_agents(&entry.provider, &entry.config)
    }

    /// The settings `entry` is opened with: its own, what it leaves to the host, and the secrets it takes from others.
    // typed-boundary: free-form the provider names its settings
    fn configured(
        &self,
        catalog: &Catalog,
        settings: &Settings,
        entry_name: &str,
        entry: &Entry,
        depth: usize,
    ) -> Result<serde_json::Map<String, Value>, String> {
        let mut config = entry.config.clone();
        let home = lock(&self.home).clone();
        super::rests::fill(&entry.provider, &mut config, home.as_deref())?;
        if let Some(home) = home.as_ref()
            && let Some((setting, value)) = catalog.settled(&entry.provider, home)
            && !config.contains_key(&setting)
        {
            config.insert(setting, Value::String(value));
        }
        let allowed = catalog.secret_sourced_settings(&entry.provider);
        for (setting, taken) in &entry.from {
            if !allowed.contains(setting) {
                return Err(format!(
                    "the setting {setting} is not one that is taken from another secret"
                ));
            }
            if depth >= MAX_DEPTH {
                return Err(format!(
                    "the setting {setting} names a secret through too many vaults"
                ));
            }
            let held = self
                .cached(None, &taken.name)
                .map(|value| Answer {
                    value,
                    expires_in: None,
                })
                .or_else(|| self.ask_entry(settings, &taken.entry, &taken.name, depth + 1));
            let Some(held) = held else {
                return Err(format!(
                    "the setting {setting} is the secret {} of {}, which is not held",
                    taken.name, taken.entry
                ));
            };
            config.insert(setting.clone(), Value::String(held.value.to_string()));
        }
        lock(&self.opened).insert(entry_name.to_owned());
        Ok(config)
    }

    /// The vault of the entry `entry_name`, as what keeps logins.
    ///
    /// # Errors
    ///
    /// There is no such entry, it is no vault of Guácara's, or its settings are refused.
    pub(crate) fn logins(&self, entry_name: &str) -> Result<GuacaraSecrets, String> {
        let settings = self.settings();
        let entry = settings
            .entries
            .get(entry_name)
            .ok_or_else(|| format!("there is no provider entry {entry_name}"))?;
        let catalog = self.catalog();
        if self.is_closed(&catalog, entry) {
            return Err(super::closed::WHY.to_owned());
        }
        let config = self.configured(&catalog, &settings, entry_name, entry, 0)?;
        let home = lock(&self.home).clone();
        let place = self.place(entry_name);
        catalog.logins(&entry.provider, &place, home.as_deref(), &config)
    }

    /// Whether the entry `entry_name`, which was locked, is open now: by what the host holds, asking nobody.
    pub(crate) fn opens_by_itself(&self, entry_name: &str) -> bool {
        matches!(
            self.open_in(&self.settings(), entry_name, 0, false),
            Ok(Opened::Yes)
        )
    }

    /// What the vault an entry opens is kept under in this program: the host's home and the entry, so that an entry has one at a time.
    fn place(&self, entry_name: &str) -> String {
        let home = lock(&self.home);
        let home = home.as_deref().unwrap_or_else(|| Path::new(""));
        format!("{}|{entry_name}", home.display())
    }

    /// Keeps what a provider gave as its entry says, and never longer than the provider said.
    fn keep_given(
        &self,
        session: Option<&str>,
        name: &str,
        entry_name: &str,
        settings: &Settings,
        answer: &Answer,
    ) {
        let keep = settings
            .entries
            .get(entry_name)
            .map_or(Keep::Session, |entry| entry.keep);
        self.put_cache(
            session,
            name,
            entry_name,
            &answer.value,
            keep,
            answer.expires_in,
        );
    }

    fn put_cache(
        &self,
        session: Option<&str>,
        name: &str,
        entry_name: &str,
        value: &str,
        keep: Keep,
        provider_ttl: Option<u64>,
    ) {
        let (scope, ttl) = match (keep, session) {
            (Keep::Once | Keep::Store, _) => return,
            (Keep::Session, Some(session)) => (Scope::Session(session.to_owned()), None),
            // With no session to end it with, what is kept "for a session" is kept until Canoa closes.
            (Keep::Session | Keep::Close, None) | (Keep::Close, Some(_)) => (Scope::Process, None),
            (Keep::Ttl(seconds), _) => (Scope::Process, Some(seconds)),
        };
        // The shorter of what the person chose and what the provider said.
        let seconds = match (ttl, provider_ttl) {
            (Some(chosen), Some(said)) => Some(chosen.min(said)),
            (one, other) => one.or(other),
        };
        let now = self.now();
        let until = seconds.map(|seconds| now.saturating_add(seconds.saturating_mul(1000)));
        lock(&self.cache).insert(
            name.to_owned(),
            Cached {
                value: Zeroizing::new(value.to_owned()),
                scope,
                until,
                entry: entry_name.to_owned(),
            },
        );
    }

    /// A secret the person typed for `session`, kept as `keep` says (the id the form offered it by).
    ///
    /// # Errors
    ///
    /// Why it could not be kept, in words that hold no value.
    pub(crate) fn remember(
        &self,
        session: Option<&str>,
        name: &str,
        value: &[u8],
        keep: &str,
    ) -> Result<(), String> {
        let keep = Keep::parse(keep).ok_or("that is not a way to keep a secret")?;
        let value = std::str::from_utf8(value).map_err(|_| "the value is not text")?;
        if let Some(why) = name_problem(name) {
            return Err(why);
        }
        if keep == Keep::Store {
            let settings = self.settings();
            let (entry_name, entry) = self
                .store_entry(&settings)
                .ok_or("no provider is set to keep secrets")?;
            let catalog = self.catalog();
            let provider = self
                .instance(&catalog, &settings, &entry_name, &entry, 0)
                .ok_or("the provider that keeps secrets cannot be reached")?;
            self.unlocking(&settings, &entry_name, 0, &*provider, |provider| {
                provider.put(
                    Keeping::new(name, value),
                    self.spawner(),
                    &crate::reach::host(),
                )
            })
            // The person chose to keep it, not where: the message says which vault that is.
            .map_err(|error| format!("in the vault {entry_name}: {}", error.message()))?;
            // What the store holds is read from it from now on, so no copy of an older value stays in memory.
            lock(&self.cache).remove(name);
            tracing::debug!(entry = entry_name, "a secret was kept in its store");
            return Ok(());
        }
        self.put_cache(session, name, FORM, value, keep, None);
        Ok(())
    }

    /// Ends what was kept for `session`.
    pub(crate) fn end_session(&self, session: &str) {
        lock(&self.cache).retain(
            |_, cached| !matches!(&cached.scope, Scope::Session(owner) if owner == session),
        );
    }

    /// Why `section`, the `[secrets]` of every layer as a write would leave it, cannot be used, or `Ok` when it can: it must read as
    /// the section does, and every entry that `own`, what is to be written, holds must name a provider this host offers, give only
    /// settings that provider declares, keep a secret in none of them (a setting its schema marks secret is taken from another
    /// secret with `from`, and only when the schema marks it `x-from-secret`) and make an instance with the plain ones.
    ///
    /// # Errors
    ///
    /// The first thing wrong, naming the entry and the setting.
    // typed-boundary: free-form the `[secrets]` table, each entry its provider's own settings
    pub(crate) fn check_section(&self, section: &Value, own: &Value) -> Result<(), String> {
        let settings = Settings::read(Some(section))?;
        let written = |name: &str| {
            own.get("providers")
                .is_some_and(|all| all.get(name).is_some())
        };
        let catalog = self.catalog();
        let listed = catalog.list();
        if settings.accounts != super::settings::AUTO
            && (own.get("accounts").is_some() || written(&settings.accounts))
        {
            let keeps = settings
                .entries
                .get(&settings.accounts)
                .and_then(|entry| catalog.info(&entry.provider))
                .is_some_and(|info| info.can_store);
            if !keeps {
                return Err(format!(
                    "[secrets] accounts names {}, which keeps nothing it is given",
                    settings.accounts
                ));
            }
            let keeps_logins = settings
                .entries
                .get(&settings.accounts)
                .is_some_and(|entry| catalog.keeps_logins(&entry.provider));
            if !keeps_logins {
                return Err(format!(
                    "[secrets] accounts names {}, which keeps single secrets and no logins: name an entry of system, file or another vault of Guácara's",
                    settings.accounts
                ));
            }
        }
        for (name, entry) in settings.entries.iter().filter(|(name, _)| written(name)) {
            if entry.provider == name.as_str()
                && entry.config.is_empty()
                && entry.from.is_empty()
                && entry.unlock_with.is_none()
            {
                continue;
            }
            let Some(provider) = listed.iter().find(|each| each.id == entry.provider) else {
                return Err(format!(
                    "{name}: this host has no secret provider {}",
                    entry.provider
                ));
            };
            let secrets = provider
                .schema
                .as_ref()
                .map(crate::forms::Doc::secrets)
                .unwrap_or_default();
            let is_secret = |member: &str| secrets.contains(member);
            for setting in entry.config.keys() {
                if is_secret(setting) {
                    return Err(format!(
                        "{name}: {setting} is a secret, so it is not written to {CONFIG_FILE}: take it from another provider with `from`"
                    ));
                }
            }
            let allowed = catalog.secret_sourced_settings(&entry.provider);
            for setting in entry.from.keys() {
                if !allowed.contains(setting) {
                    return Err(format!(
                        "{name}: {} does not take {setting} from another provider",
                        entry.provider
                    ));
                }
            }
            if let Some(taken) = &entry.unlock_with {
                if !catalog
                    .info(&entry.provider)
                    .is_some_and(|info| info.can_lock)
                {
                    return Err(format!(
                        "{name}: {} cannot be locked, so unlock_with means nothing there",
                        entry.provider
                    ));
                }
                let asks = settings
                    .entries
                    .get(&taken.entry)
                    .and_then(|source| catalog.info(&source.provider))
                    .is_some_and(|info| info.needs_person);
                if asks {
                    return Err(format!(
                        "{name}: unlock_with names {}, which asks you each time: a typed password is kept by Unlock in Settings",
                        taken.entry
                    ));
                }
            }
            let mut config = entry.config.clone();
            super::rests::place(&entry.provider, &mut config, lock(&self.home).as_deref());
            catalog
                .check(&entry.provider, &config)
                .map_err(|why| format!("{name}: {why}"))?;
        }
        Ok(())
    }

    /// The entry `entry_name` made, for a read or a write of another kind's: its provider, its settings and any secret they are taken from.
    fn provider_of(&self, entry_name: &str) -> Result<(Settings, Arc<dyn SecretProvider>), String> {
        let settings = self.settings();
        // An entry the settings hold wins; a name only a provider's discovery gives is made from what the provider said.
        let found;
        let entry = if let Some(entry) = settings.entries.get(entry_name) {
            entry
        } else if let Some(instance) = self
            .discovered()
            .into_iter()
            .find(|found| found.id == entry_name)
        {
            found = Entry {
                provider: instance.provider,
                keep: settings.first,
                config: instance.config,
                from: std::collections::BTreeMap::new(),
                unlock_with: None,
            };
            &found
        } else {
            return Err(format!("there is no provider entry {entry_name}"));
        };
        let catalog = self.catalog();
        let provider = self
            .made(&catalog, &settings, entry_name, entry, 0)
            .map_err(|why| format!("the provider entry {entry_name} cannot be reached: {why}"))?;
        Ok((settings, provider))
    }

    /// What the entry `entry` holds under `name`, asked of the provider now and never of the cache, for a kind that keeps its secrets
    /// here. `None` when it holds nothing; the provider's words, which hold no value, when it cannot answer.
    ///
    /// # Errors
    ///
    /// Why the provider could not be asked or could not answer.
    pub(crate) fn get_in(
        &self,
        entry: &str,
        name: &str,
    ) -> Result<Option<Zeroizing<String>>, String> {
        if let Some(why) = name_problem(name) {
            return Err(why);
        }
        let (settings, provider) = self.provider_of(entry)?;
        let held = self
            .unlocking(&settings, entry, 0, &*provider, |provider| {
                provider.get(Named::new(name), self.spawner(), &crate::reach::host())
            })
            .map_err(|error| error.message().to_owned())?;
        Ok(held
            .value
            .map(|value| Zeroizing::new(value.expose().clone())))
    }

    /// Keeps `value` as `name` in the entry `entry`, for a kind that keeps its secrets here.
    ///
    /// # Errors
    ///
    /// Why the provider could not keep it.
    pub(crate) fn put_in(&self, entry: &str, name: &str, value: &str) -> Result<(), String> {
        if let Some(why) = name_problem(name) {
            return Err(why);
        }
        let (settings, provider) = self.provider_of(entry)?;
        self.unlocking(&settings, entry, 0, &*provider, |provider| {
            provider.put(
                Keeping::new(name, value),
                self.spawner(),
                &crate::reach::host(),
            )
        })
        .map_err(|error| error.message().to_owned())?;
        // What the cache held of that name is not what the provider holds now.
        lock(&self.cache).remove(name);
        crate::setup::changed();
        Ok(())
    }

    /// Forgets `name` in the entry `entry`; not having it is no error.
    ///
    /// # Errors
    ///
    /// Why the provider could not forget it.
    pub(crate) fn forget_in(&self, entry: &str, name: &str) -> Result<(), String> {
        if let Some(why) = name_problem(name) {
            return Err(why);
        }
        let (settings, provider) = self.provider_of(entry)?;
        self.unlocking(&settings, entry, 0, &*provider, |provider| {
            provider.forget(Named::new(name), self.spawner(), &crate::reach::host())
        })
        .map_err(|error| error.message().to_owned())?;
        lock(&self.cache).remove(name);
        crate::setup::changed();
        Ok(())
    }

    /// The providers this host offers.
    pub(crate) fn providers(&self) -> Vec<Listed> {
        self.catalog().list()
    }

    /// The instances the providers find on this computer that no entry of the settings names (an entry of the same name wins).
    pub(crate) fn discovered(&self) -> Vec<Discovered> {
        let settings = self.settings();
        let spawners = Arc::clone(&lock(&self.spawners));
        self.catalog()
            .discovered(&*spawners, &crate::reach::host())
            .into_iter()
            .filter(|found| !settings.entries.contains_key(&found.id))
            .collect()
    }

    /// The entries the settings hold, as the table names them.
    pub(crate) fn entries(&self) -> Vec<(String, Entry)> {
        self.settings().entries.into_iter().collect()
    }

    /// What the machine an entry asks knows this program by, by the entry's name, for those that name a machine. Nothing in a program
    /// an agent started, which makes no key.
    pub(crate) fn known_as(&self) -> BTreeMap<String, String> {
        let home = lock(&self.home).clone();
        let Some(home) = home.filter(|_| !self.for_agent) else {
            return BTreeMap::new();
        };
        let catalog = self.catalog();
        let mut known = BTreeMap::new();
        for (name, entry) in self.settings().entries {
            match catalog.known_as(&entry.provider, &home, &entry.config) {
                Some(Ok(id)) => drop(known.insert(name, id)),
                Some(Err(why)) => {
                    tracing::warn!(
                        entry = name,
                        "the key of this program cannot be used: {why}"
                    );
                }
                None => {}
            }
        }
        known
    }

    /// What the person can see, without the entries that could not be read.
    #[cfg(test)]
    pub(crate) fn rows(self: &Arc<Self>) -> Vec<Row> {
        self.listing().rows
    }

    /// The names the entry `entry_name` holds now.
    fn names_of(&self, settings: &Settings, entry_name: &str) -> Result<Names, String> {
        let Some(entry) = settings.entries.get(entry_name) else {
            return Err(format!("there is no provider entry {entry_name}"));
        };
        let provider = self.made(&self.catalog(), settings, entry_name, entry, 0)?;
        provider
            .names(self.spawner(), &crate::reach::host())
            .map_err(|error| error.message().to_owned())
    }

    /// What the person can see: what is cached, what a provider that lists says it holds, and which entries could not be read.
    pub(crate) fn listing(self: &Arc<Self>) -> Listing {
        let now = self.now();
        let mut rows: Vec<Row> = self
            .live()
            .iter()
            .map(|(name, cached)| Row {
                provider: cached.entry.clone(),
                name: name.clone(),
                kept: match &cached.scope {
                    Scope::Session(id) => Kept::Session(id.clone()),
                    Scope::Process => Kept::Process,
                },
                expires_in: cached
                    .until
                    .map(|until| until.saturating_sub(now).div_ceil(1000)),
                foreign: false,
                summary: None,
                can_forget: true,
                copy: false,
            })
            .collect();
        let settings = Arc::new(self.settings());
        let catalog = self.catalog();
        let mut seen = ways::Ways::default();
        let mut unread = Vec::new();
        // A vault this program opens itself is shown before one another program shares.
        let mut entries: Vec<_> = settings.entries.iter().collect();
        entries.sort_by_key(|(_, entry)| catalog.reaches_out(&entry.provider));
        // What a provider lists is listed whether or not it also keeps: keeping governs `set` and a persistent forget.
        entries.retain(|(_, entry)| {
            catalog
                .info(&entry.provider)
                .is_some_and(|info| info.can_list)
        });
        let listed = entries.iter().map(|(name, _)| (*name).clone()).collect();
        let mut answers = self.ask_each("names", &settings, listed, Self::names_of);
        for (entry_name, entry) in entries {
            let writable = catalog
                .info(&entry.provider)
                .is_some_and(|info| info.can_store);
            let answer = answers.remove(entry_name);
            let names = match answer.unwrap_or_else(|| Err(self.no_answer(&entry.provider))) {
                Ok(names) => names,
                Err(why) => {
                    unread.push(Unread {
                        provider: entry_name.clone(),
                        why,
                    });
                    continue;
                }
            };
            seen.way(entry_name, names.vaults);
            for name in names.names {
                if seen.is_shown(&name) {
                    continue;
                }
                // A secret the host read from a provider that keeps nothing is one secret, in the cache and in the provider.
                if !writable
                    && rows
                        .iter()
                        .any(|row| row.provider == *entry_name && row.name == name)
                {
                    continue;
                }
                rows.push(Row {
                    provider: entry_name.clone(),
                    name,
                    kept: Kept::Stored,
                    expires_in: None,
                    foreign: false,
                    summary: None,
                    can_forget: writable,
                    copy: false,
                });
            }
            for other in names.others {
                if name_problem(&other.name).is_some() || seen.is_shown(&other.name) {
                    continue;
                }
                rows.push(Row {
                    provider: entry_name.clone(),
                    name: other.name,
                    kept: Kept::Stored,
                    expires_in: None,
                    foreign: true,
                    summary: other.summary,
                    can_forget: writable,
                    copy: false,
                });
            }
        }
        for row in rows.iter_mut().filter(|row| row.kept == Kept::Stored) {
            row.copy = seen.is_copy(&row.provider, &row.name);
        }
        rows.sort_by(|a, b| (&a.provider, &a.name).cmp(&(&b.provider, &b.name)));
        unread.sort_by(|a, b| a.provider.cmp(&b.provider));
        Listing { rows, unread }
    }

    /// The value of the secret `name` in `provider`'s entry, for the person who asked to see it: none when it holds nothing by that
    /// name.
    ///
    /// # Errors
    ///
    /// The provider's words (which hold no value) when it holds the entry and cannot show it, such as a value that is not text.
    pub(crate) fn reveal(
        &self,
        provider: &str,
        name: &str,
    ) -> Result<Option<Zeroizing<String>>, String> {
        if let Some(cached) = self
            .live()
            .get(name)
            .filter(|cached| cached.entry == provider)
        {
            return Ok(Some(cached.value.clone()));
        }
        let settings = self.settings();
        let Some(entry) = settings.entries.get(provider) else {
            return Ok(None);
        };
        let catalog = self.catalog();
        if catalog
            .info(&entry.provider)
            .is_none_or(|info| info.needs_person)
        {
            return Ok(None);
        }
        let Some(instance) = self.instance(&catalog, &settings, provider, entry, 0) else {
            return Ok(None);
        };
        let held = self
            .unlocking(&settings, provider, 0, &*instance, |instance| {
                instance.get(Named::new(name), self.spawner(), &crate::reach::host())
            })
            .map_err(|error| error.message().to_owned())?;
        Ok(match held.value {
            Some(value) if held.expires_in != Some(0) => {
                Some(Zeroizing::new(value.expose().clone()))
            }
            _ => None,
        })
    }

    /// Sets a secret by hand: in `provider`'s entry when it keeps, else in memory as `keep` says.
    ///
    /// # Errors
    ///
    /// Why it could not be set, in words that hold no value.
    pub(crate) fn set(
        &self,
        provider: &str,
        name: &str,
        value: &[u8],
        keep: &str,
    ) -> Result<(), String> {
        let settings = self.settings();
        let entry = settings
            .entries
            .get(provider)
            .ok_or_else(|| format!("there is no provider entry {provider}"))?;
        let info = self
            .catalog()
            .info(&entry.provider)
            .map(|info| (info.can_store, info.needs_person))
            .ok_or_else(|| format!("this host has no provider {}", entry.provider))?;
        if info.0 {
            let text = std::str::from_utf8(value).map_err(|_| "the value is not text")?;
            let catalog = self.catalog();
            let instance = self.made(&catalog, &settings, provider, entry, 0)?;
            self.unlocking(&settings, provider, 0, &*instance, |instance| {
                instance.put(
                    Keeping::new(name, text),
                    self.spawner(),
                    &crate::reach::host(),
                )
            })
            .map_err(|error| error.message().to_owned())?;
            lock(&self.cache).remove(name);
            crate::setup::changed();
            return Ok(());
        }
        if !info.1 {
            return Err(format!(
                "{provider} keeps nothing: it answers from what it holds"
            ));
        }
        self.remember(None, name, value, keep).map(|()| {
            // What the person typed by hand is the form's, whichever entry they chose to open it from.
            if let Some(cached) = lock(&self.cache).get_mut(name) {
                cached.entry = provider.to_owned();
            }
        })
    }

    /// Forgets the secret `name` of `provider`: what is cached, and what the provider keeps when it keeps.
    ///
    /// # Errors
    ///
    /// Why the provider could not forget it.
    pub(crate) fn forget(&self, provider: &str, name: &str) -> Result<bool, String> {
        let mut forgot = lock(&self.cache).remove(name).is_some();
        let settings = self.settings();
        let Some(entry) = settings.entries.get(provider) else {
            return Ok(forgot);
        };
        let catalog = self.catalog();
        if catalog
            .info(&entry.provider)
            .is_some_and(|info| info.can_store)
            && let Some(instance) = self.instance(&catalog, &settings, provider, entry, 0)
        {
            instance
                .forget(Named::new(name), self.spawner(), &crate::reach::host())
                .map_err(|error| error.message().to_owned())?;
            forgot = true;
            crate::setup::changed();
        }
        Ok(forgot)
    }
}

impl core::fmt::Debug for Vault {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Vault")
            .field("cached", &lock(&self.cache).len())
            .finish_non_exhaustive()
    }
}

mod asking;
mod nearby;
mod unlock;
mod ways;

#[cfg(test)]
mod tests;
