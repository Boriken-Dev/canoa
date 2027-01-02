//! What a source offers before a session starts: the models of an `acp_harness` provider with their versions and each
//! model's efforts, asked of the provider itself with no session and no model turn. What `canoa options` prints.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "processes and environments are std's"
)]

use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::Ordering;
use core::time::Duration;
use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::sync::mpsc;
use std::sync::{Mutex, PoisonError};

use coqui_acp_api::guatiao::library::Object;
use coqui_acp_api::guatiao::{FromValue, Schema, ToValue};
use coqui_acp_api::{
    AccountGrant, AccountKeeper, AccountModelsQuery, AccountProvider, AcpHarness, CacheLifetime,
    HARNESS_LOGIN, LOCAL_ACCOUNT, ModelInfo, ModelListing, ProcessSpawner, UnknownKind,
};
use coqui_acp_pool::DEFAULT_MAX_ENTRIES;
use serde_json::{Map, Value};

use crate::spawn::{Command, Stdio};

pub(crate) mod limits;
pub(crate) use limits::login_file;
mod no_programs;
mod probe;

use crate::accounts::{Held, NoAccounts, Refusal};
use crate::config::{Config, EntryKind, Settings, cache_lifetime_label, cache_lifetime_name};
use crate::kind;
use crate::network::routes::{Way, account_way};
use crate::usage_splice::unix_now;

/// How long the program's `--version` is waited for.
const VERSION_WAIT: Duration = Duration::from_secs(10);
/// The most of a version line kept, in bytes.
const VERSION_BYTES: usize = 128;

/// How long a probe session is waited for, unless the caller says another.
pub const PROBE_WAIT: Duration = Duration::from_secs(20);

/// How long what an account's provider listed is kept, in seconds.
const LISTED_FOR: i64 = 600;

/// How long after a listing that gave nothing the usage page asks the same service again, in seconds.
const PAGE_RETRY: i64 = 60;

/// Who the account's lease says holds a login while its models are read.
const LISTING_HOLDER: &str = "a reading of its model list";

/// Why a list is older than it could be when the provider had not answered in the time a listing of accounts takes.
const NOT_IN_TIME: &str = "its provider had not listed its models in time";

/// Whose list is kept: the harness, the account, and a digest of where it is listed from. A list is served for this key only.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct ListedKey {
    harness: String,
    account: String,
    kind: String,
    owner: String,
    /// Of the account's settings, of what canoa.cfg declares for account providers, and of the folder of the machine's login.
    /// No credential is in it: a sign-in forgets the account's lists instead.
    source: u64,
}

impl ListedKey {
    fn of(built: &kind::Harness, account: &crate::config::AccountConfig) -> Self {
        let settings = account.settings.as_ref().map(|settings| {
            crate::accounts::written(&coqui_acp_api::guatiao::Value::from(
                settings.as_map().clone(),
            ))
        });
        let declared = built
            .config()
            .map_or_else(|| digest(""), |config| declared_digest(config));
        let folder = (account.kind == HARNESS_LOGIN)
            .then(|| built.login_usage_id())
            .flatten();
        Self {
            harness: built.id().to_owned(),
            account: account.id.clone(),
            kind: account.kind.clone(),
            owner: account.owner.clone().unwrap_or_default(),
            source: digest(&format!(
                "{}\0{declared:x}\0{}",
                settings.unwrap_or_default(),
                folder.unwrap_or_default()
            )),
        }
    }
}

/// One good model listing kept in memory, with when it was read and the state it was read in.
#[derive(Clone, Debug)]
struct KeptListing {
    state: String,
    listed_at: i64,
    listing: ModelListing,
}

/// Which account's listing is read, and the state of it and of the host that it is read in. A session is given a kept listing as
/// read just now only in the same state; after a failure the account's last good one is served whatever the state, so a renewed
/// credential or an edited canoa.cfg does not lose it.
struct ListingKey {
    listed: ListedKey,
    state: String,
}

/// What is kept of one account's listing.
#[derive(Default)]
struct Kept {
    generation: u64,
    good: Option<KeptListing>,
    /// The last answer that gave no list to keep, and when.
    failed: Option<(i64, ModelListing)>,
    /// Held while the usage page reads this list, so two readings of it at once ask once.
    asking: Arc<Mutex<()>>,
}

impl Kept {
    fn touched(&self) -> i64 {
        let good = self.good.as_ref().map_or(0, |good| good.listed_at);
        good.max(self.failed.as_ref().map_or(0, |(at, _)| *at))
    }
}

/// Each account's last good model listing, kept for as long as the host runs: served as read just now for [`LISTED_FOR`], and
/// after that only when a later lookup fails or comes back empty. No credential is in a key, and a listing that was not read, is
/// empty or says nobody is signed in is never a good one.
struct ModelCache(Mutex<CacheState>);

struct CacheState {
    entries: BTreeMap<ListedKey, Kept>,
    forgets: u64,
}

impl ModelCache {
    const fn new() -> Self {
        Self(Mutex::new(CacheState {
            entries: BTreeMap::new(),
            forgets: 0,
        }))
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, CacheState> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn entry<'a>(held: &'a mut CacheState, key: &ListedKey) -> &'a mut Kept {
        let generation = held.forgets;
        held.entries.entry(key.clone()).or_insert_with(|| Kept {
            generation,
            ..Kept::default()
        })
    }

    /// The forget count assigned to this entry, sampled before asking the provider.
    fn generation(&self, key: &ListedKey) -> u64 {
        let mut held = self.lock();
        let generation = Self::entry(&mut held, key).generation;
        Self::trim(&mut held.entries, key);
        generation
    }

    /// The listing read in this state less than [`LISTED_FOR`] seconds before `now`.
    fn fresh(&self, key: &ListingKey, now: i64) -> Option<KeptListing> {
        self.recent(&key.listed, now)
            .filter(|good| good.state == key.state)
    }

    /// The listing read less than [`LISTED_FOR`] seconds before `now`, in whatever state.
    fn recent(&self, key: &ListedKey, now: i64) -> Option<KeptListing> {
        self.last_good(key)
            .filter(|good| now.saturating_sub(good.listed_at) < LISTED_FOR)
    }

    /// The account's last good listing, whatever its age.
    fn last_good(&self, key: &ListedKey) -> Option<KeptListing> {
        self.lock().entries.get(key)?.good.clone()
    }

    /// The answer that gave no list, when it is less than [`PAGE_RETRY`] seconds old at `now`.
    fn failure(&self, key: &ListedKey, now: i64) -> Option<ModelListing> {
        let held = self.lock();
        let (at, listing) = held.entries.get(key)?.failed.as_ref()?;
        (now.saturating_sub(*at) < PAGE_RETRY).then(|| listing.clone())
    }

    /// What a reading of this list for the usage page holds while it asks.
    fn turn(&self, key: &ListedKey) -> Arc<Mutex<()>> {
        let mut held = self.lock();
        let asking = Arc::clone(&Self::entry(&mut held, key).asking);
        Self::trim(&mut held.entries, key);
        asking
    }

    /// Keeps `listing` as the account's, read at `now`.
    fn put(&self, key: ListingKey, generation: u64, listing: ModelListing, now: i64) {
        let mut held = self.lock();
        let Some(kept) = held
            .entries
            .get_mut(&key.listed)
            .filter(|kept| kept.generation == generation)
        else {
            return;
        };
        kept.failed = None;
        kept.good = Some(KeptListing {
            state: key.state,
            listed_at: now,
            listing,
        });
    }

    /// Keeps that the provider gave no list at `now`; an answer that says nobody is signed in drops the good one too.
    fn note_failure(&self, key: &ListedKey, generation: u64, listing: ModelListing, now: i64) {
        let mut held = self.lock();
        let Some(kept) = held
            .entries
            .get_mut(key)
            .filter(|kept| kept.generation == generation)
        else {
            return;
        };
        if listing.signed_out {
            kept.good = None;
        }
        kept.failed = Some((now, listing));
    }

    /// Drops what is kept of the account `account`, of the harness `harness` or of every one.
    fn forget(&self, harness: Option<&str>, account: &str) {
        let mut held = self.lock();
        held.forgets += 1;
        held.entries.retain(|key, _| {
            key.account != account || harness.is_some_and(|harness| key.harness != harness)
        });
    }

    /// Drops the entries least lately read while the cache is over its size.
    fn trim(held: &mut BTreeMap<ListedKey, Kept>, newest: &ListedKey) {
        while held.len() > DEFAULT_MAX_ENTRIES {
            let oldest = held
                .iter()
                .filter(|(key, _)| *key != newest)
                .min_by_key(|(_, kept)| kept.touched())
                .map(|(key, _)| key.clone());
            match oldest {
                Some(key) => held.remove(&key),
                None => break,
            };
        }
    }
}

static LISTED_MODELS: ModelCache = ModelCache::new();

/// Forgets what was listed for the account `account`, of the harness `harness` or of every one: a sign-in or a sign-out may have
/// put another person's login behind it.
pub(crate) fn forget_listed(harness: Option<&str>, account: &str) {
    LISTED_MODELS.forget(harness, account);
    crate::pools::gather::forget_lists();
}

/// What a probe session answered, by the entry, its program and the program's version: asked once per version.
static PROBED: Mutex<BTreeMap<String, Choices>> = Mutex::new(BTreeMap::new());

/// How a source is asked beyond its own settings.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Asking {
    /// How long a probe session is waited for.
    pub wait: Duration,
    /// The account of the entry to ask as, with the host's accounts; `None` asks as the automatic `local` account does, on the
    /// login the harness has where it runs.
    pub(crate) account: Option<(String, Arc<crate::accounts::Accounts>)>,
    /// Whether the account may be any of the provider's, as for the person at this computer or a key trusted with accounts, and
    /// not only one the entry lists.
    pub(crate) any_account: bool,
    /// Unix seconds to treat as now, for tests; `None` uses the system clock.
    #[cfg(test)]
    pub(crate) now: Option<i64>,
}

impl Default for Asking {
    fn default() -> Self {
        Self {
            wait: PROBE_WAIT,
            account: None,
            any_account: false,
            #[cfg(test)]
            now: None,
        }
    }
}

impl Asking {
    fn clock(&self) -> i64 {
        #[cfg(test)]
        if let Some(now) = self.now {
            return now;
        }
        unix_now()
    }
}

/// What one source offers before it starts.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Choices {
    /// Whether the provider listed its models; when not, `models` is empty and `unknown_because` says why.
    pub known: bool,
    /// Why it could not list them.
    pub unknown_because: Option<String>,
    /// What kind of reason that is, when the provider could not be started: `not_installed` or `failed`; `None` for a source
    /// that lists its models only in its session.
    pub unknown_kind: Option<&'static str>,
    /// Why the last attempt to refresh the model list failed, when serving the last good list instead of an empty or failed one.
    pub stale_because: Option<String>,
    /// How old the served good list is, in seconds, when [`Self::stale_because`] is set.
    pub age_seconds: Option<u64>,
    /// When the served good list was read, in Unix seconds, when known.
    pub listed_at: Option<i64>,
    /// Set when the provider was not asked because of the login, which is no failure: `in_use`, a chat holds a login only one
    /// connection may hold, or `until_chat`, such a login's models, or those a program must be run for, are read when a chat opens
    /// on it.
    pub not_read: Option<&'static str>,
    /// Whether the provider listed its models and says nobody is signed in on the machine's own login.
    pub signed_out: bool,
    /// The models in the provider's order, each with its own efforts.
    pub models: Vec<ModelInfo>,
    /// The modes a probe session listed, as (id, name), for a program that lists them only in its session; empty for any
    /// other source.
    pub modes: Vec<(String, String)>,
    /// The mode the probe session started in.
    pub default_mode: Option<String>,
    /// The program the source runs, as the provider names it.
    pub program: Option<String>,
    /// The first line of the program's `--version`, when it answered: what a cache of these choices is keyed by.
    pub program_version: Option<String>,
    /// What the provider does with a start request's cache lifetime, in its own sentence (`ignored: ...` when it has no
    /// control for it); `None` when it did not say.
    pub cache_lifetime: Option<String>,
    /// The lifetimes beyond the default the provider honours, each with the host's label for it: the only ones a session may ask.
    pub cache_choices: Vec<(CacheLifetime, String)>,
    /// The entry's own `cache_lifetime`, when canoa.cfg sets one: what its sessions ask unless the person chooses.
    pub configured_cache_lifetime: Option<String>,
    /// For the models of a pool, parallel to `models`: the accounts of the pool that list each one. Empty for one account's.
    pub model_accounts: Vec<Vec<String>>,
    /// For the models of a pool: each account of it and why it listed none, when it did not.
    pub members: Vec<(String, Option<String>)>,
}

/// Wire shape of a prompt-cache lifetime choice in `Choices`.
#[derive(ToValue, FromValue, Schema, Clone, Debug, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct CacheChoiceWire {
    id: String,
    label: String,
}

/// Wire shape of a session mode in `Choices`.
#[derive(ToValue, FromValue, Schema, Clone, Debug, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct ModeWire {
    id: String,
    name: String,
}

/// Wire shape of one model entry in `Choices`.
#[derive(ToValue, FromValue, Schema, Clone, Debug, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct ModelWire {
    id: String,
    name: Option<String>,
    description: Option<String>,
    resolved: Option<String>,
    version: Option<String>,
    #[map(default)]
    efforts: Vec<String>,
    default_effort: Option<String>,
    capabilities: Option<Vec<String>>,
    is_default: Option<bool>,
    accounts: Option<Vec<String>>,
}

/// Wire shape of a pool member's listing outcome in `Choices`.
#[derive(ToValue, FromValue, Schema, Clone, Debug, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct PoolAccountWire {
    name: String,
    listed: bool,
    why: Option<String>,
}

/// Wire shape of `Choices`, as `canoa options --format json` and `options/choices` answer it.
#[derive(ToValue, FromValue, Schema, Clone, Debug, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct ChoicesWire {
    known: bool,
    unknown_because: Option<String>,
    unknown_kind: Option<String>,
    stale_because: Option<String>,
    age_seconds: Option<u64>,
    listed_at: Option<i64>,
    not_read: Option<String>,
    signed_out: Option<bool>,
    program: Option<String>,
    program_version: Option<String>,
    cache_lifetime: Option<String>,
    cache_lifetime_setting: Option<String>,
    cache_choices: Option<Vec<CacheChoiceWire>>,
    default_mode: Option<String>,
    modes: Option<Vec<ModeWire>>,
    #[map(default)]
    models: Vec<ModelWire>,
    accounts: Option<Vec<PoolAccountWire>>,
}

impl Choices {
    fn unknown(why: impl Into<String>) -> Self {
        Self {
            known: false,
            unknown_because: Some(why.into()),
            unknown_kind: None,
            stale_because: None,
            age_seconds: None,
            listed_at: None,
            not_read: None,
            signed_out: false,
            models: Vec::new(),
            modes: Vec::new(),
            default_mode: None,
            program: None,
            program_version: None,
            cache_lifetime: None,
            cache_choices: Vec::new(),
            configured_cache_lifetime: None,
            model_accounts: Vec::new(),
            members: Vec::new(),
        }
    }

    /// Whether this fresh listing identifies `model` by its id or resolution.
    pub(crate) fn identifies(&self, model: &str) -> bool {
        self.known
            && self.stale_because.is_none()
            && self
                .models
                .iter()
                .any(|each| each.id == model || each.resolved.as_deref() == Some(model))
    }

    /// For pool routing, why `model` is not one that `who` (an account or a pool, as a sentence reads it) lists. `None` when
    /// it is listed by id or resolution, and when there is no fresh list to show it absent: the session's options decide.
    #[must_use]
    pub fn refuses(&self, who: &str, model: &str) -> Option<String> {
        if !self.known
            || self.stale_because.is_some()
            || self.models.is_empty()
            || self.identifies(model)
        {
            return None;
        }
        let listed: Vec<&str> = self.models.iter().map(|each| each.id.as_str()).collect();
        Some(format!(
            "model {model:?} is not one {who} lists (it lists: {})",
            listed.join(", ")
        ))
    }

    /// A source that could not be asked at all: `failed`, with the reason.
    fn failed(why: impl Into<String>) -> Self {
        Self {
            unknown_kind: Some("failed"),
            ..Self::unknown(why)
        }
    }

    pub(crate) fn to_wire(&self) -> ChoicesWire {
        let models = self
            .models
            .iter()
            .enumerate()
            .map(|(index, model)| ModelWire {
                id: model.id.clone(),
                name: model.name.clone(),
                description: model.description.clone(),
                resolved: model.resolved.clone(),
                version: model.version.clone(),
                efforts: model.efforts.clone(),
                default_effort: model.default_effort.clone(),
                capabilities: (!model.capabilities.is_empty()).then(|| model.capabilities.clone()),
                is_default: model.is_default.then_some(true),
                accounts: self.model_accounts.get(index).cloned(),
            })
            .collect();
        ChoicesWire {
            known: self.known,
            unknown_because: self.unknown_because.clone(),
            unknown_kind: self.unknown_kind.map(str::to_owned),
            stale_because: self.stale_because.clone(),
            age_seconds: self.age_seconds,
            listed_at: self.listed_at,
            not_read: self.not_read.map(str::to_owned),
            signed_out: self.signed_out.then_some(true),
            program: self.program.clone(),
            program_version: self.program_version.clone(),
            cache_lifetime: self.cache_lifetime.clone(),
            cache_lifetime_setting: self.configured_cache_lifetime.clone(),
            cache_choices: (!self.cache_choices.is_empty()).then(|| {
                self.cache_choices
                    .iter()
                    .map(|(lifetime, label)| CacheChoiceWire {
                        id: cache_lifetime_name(*lifetime).to_owned(),
                        label: label.clone(),
                    })
                    .collect()
            }),
            default_mode: self.default_mode.clone(),
            modes: (!self.modes.is_empty()).then(|| {
                self.modes
                    .iter()
                    .map(|(id, name)| ModeWire {
                        id: id.clone(),
                        name: name.clone(),
                    })
                    .collect()
            }),
            models,
            accounts: (!self.members.is_empty()).then(|| {
                self.members
                    .iter()
                    .map(|(name, why)| PoolAccountWire {
                        name: name.clone(),
                        listed: why.is_none(),
                        why: why.clone(),
                    })
                    .collect()
            }),
        }
    }

    /// The choices as one JSON object: `known`, `unknown_because` and `unknown_kind` (`not_installed` or `failed`) when
    /// not known, `stale_because`, `age_seconds` and `listed_at` when serving a last good list after a failure,
    /// `signed_out` when true, `program`, `program_version`,
    /// `cache_lifetime` (the provider's sentence on what it does with the prompt-cache lifetime),
    /// `cache_choices` (`[{id, label}]`, the lifetimes it honours beyond the default; absent when none) and
    /// `modes` (`[{id, name}]`, with `default_mode`, for a program that lists them in its session) and
    /// `models`, each `{id, name?, description?, resolved?, version?, efforts, default_effort?, capabilities?, is_default?}`.
    #[must_use]
    pub fn to_json(&self) -> Value {
        let value = self
            .to_wire()
            .to_value()
            .unwrap_or_else(|_| coqui_acp_api::guatiao::Value::null());
        serde_json::to_value(guatiao_serde::Serializable::from(&value)).unwrap_or(Value::Null)
    }
}

/// What a built-in harness offers, run as the `canoa agent` command would run it: `executable` when given, else the
/// variable that command reads, else the Store's copy, else the program on `PATH` or in its install folders, else the harness's own name.
#[must_use]
pub fn preset(harness: &str, executable: Option<&OsStr>) -> Choices {
    let executable = crate::sources::resolve_agent_program(Some(harness), executable, None);
    let mut map = serde_json::Map::new();
    if let Some(executable) = executable {
        map.insert(
            "executable".to_owned(),
            Value::String(executable.to_string_lossy().into_owned()),
        );
    }
    let registry = match kind::registry(None) {
        Ok(registry) => registry,
        Err(error) => return Choices::failed(error.to_string()),
    };
    match kind::Harness::new(
        &registry,
        harness,
        (
            &Settings::from_json(&map).unwrap_or_default(),
            &Settings::default(),
        ),
        false,
        Vec::new(),
        Arc::default(),
    ) {
        Ok(configured) => {
            let connection = configured.connection(None, None, CacheLifetime::Default);
            ask(
                &configured,
                connection.harness.as_ref(),
                (connection.spawner, NoAccounts.into_object()),
                Who::Local,
                unix_now(),
            )
        }
        Err(error) => Choices::failed(error.to_string()),
    }
}

/// What the entry `name` of `config` offers, asked on the machine's own login: a harness entry's provider lists its models;
/// an entry that runs a program speaking ACP is asked through a short probe session. `None` when `config` has no such entry.
#[must_use]
pub fn entry(config: &Config, name: &str) -> Option<Choices> {
    entry_with(config, name, &Asking::default())
}

/// What the entry `name` of `config` offers, asked as `asking` says: with an account of the entry when it names one, and
/// within its time.
#[must_use]
pub fn entry_with(config: &Config, name: &str, asking: &Asking) -> Option<Choices> {
    let entry = config.entry(name)?;
    Some(match &entry.kind {
        EntryKind::Harness { options, .. } => {
            let mut built =
                match harness_of(entry, crate::makers::Makers::of(config), &config.extensions) {
                    Ok(built) => built,
                    Err(why) => return Some(Choices::failed(why)),
                };
            let mut choices = match &asking.account {
                Some((account, store)) => {
                    built = match offering(config, entry, built, store, asking.any_account) {
                        Ok(built) => built,
                        Err(why) => return Some(Choices::failed(why)),
                    };
                    if built.pool_named(account, asking.any_account).is_none()
                        && built.account_named(account, asking.any_account).is_none()
                    {
                        return Some(Choices::failed(format!(
                            "{name} does not offer the account {account}"
                        )));
                    }
                    match built.pool_named(account, asking.any_account) {
                        Some(pool) => {
                            pool_choices(config, &built, pool, asking.any_account, asking.clock())
                        }
                        None => as_account_at(
                            config,
                            &built,
                            account,
                            asking.any_account,
                            asking.clock(),
                        ),
                    }
                }
                None => as_local_at(&built, asking.clock()),
            };
            choices.configured_cache_lifetime = options
                .cache_lifetime
                .map(|lifetime| cache_lifetime_name(lifetime).to_owned());
            choices
        }
        EntryKind::Agent { program, args, .. } => {
            probe_agent(name, (program, args), asking.wait, &|program| {
                crate::sources::resolve_agent_program(None, None, Some(program))
            })
        }
        EntryKind::Provider { .. } | EntryKind::Tool { .. } => Choices::unknown(
            "this source lists its models in its session, and is not asked before it starts",
        ),
    })
}

/// The provider the harness entry `entry` runs, configured as the entry says, offering no account yet.
///
/// # Errors
///
/// Why it cannot be built: the entry runs no harness, or its provider is missing or refuses its settings.
pub(crate) fn harness_of(
    entry: &crate::config::Entry,
    makers: Arc<crate::makers::Makers>,
    extensions: &[crate::config::Extension],
) -> Result<kind::Harness, String> {
    let EntryKind::Harness {
        harness,
        origin,
        executable,
        options,
        settings,
        account_settings,
        ..
    } = &entry.kind
    else {
        return Err(format!("{} runs no harness", entry.name));
    };
    let checked = origin
        .as_ref()
        .map(|origin| crate::generation::Checked::configured(origin, extensions));
    let registry = kind::registry(checked.as_ref()).map_err(|error| error.to_string())?;
    let configured = crate::serve::harness_settings(
        &registry,
        entry,
        harness,
        executable.as_ref(),
        options,
        settings.as_ref(),
    );
    kind::Harness::new(
        &registry,
        harness,
        (&configured, &account_settings.clone().unwrap_or_default()),
        false,
        Vec::new(),
        makers,
    )
    .map_err(|error| error.to_string())?
    .in_login_dir(
        &registry,
        (options.login_dir.as_deref(), options.usual_login),
    )
}

/// `built`, the provider of the harness entry `entry`, offering what the entry offers: its accounts (each pool it names standing
/// for the accounts it holds), the pools, and canoa.cfg as it stands, kept in `store`. With `any`, the accounts of the provider the
/// entry does not list are there to be chosen too.
///
/// # Errors
///
/// Why the entry's accounts cannot be offered: a pool its harness cannot take, an account it cannot run.
pub(crate) fn offering(
    config: &Config,
    entry: &crate::config::Entry,
    built: kind::Harness,
    store: &Arc<crate::accounts::Accounts>,
    any: bool,
) -> Result<kind::Harness, String> {
    let EntryKind::Harness {
        harness, accounts, ..
    } = &entry.kind
    else {
        return Err(format!("{} runs no harness", entry.name));
    };
    let listed =
        crate::serve::entry_accounts(config, harness, accounts, &built)?.unwrap_or_default();
    let pools = match built.catalog() {
        Some(_) => {
            let catalogs = crate::accounts::matching::Catalogs::with(config, harness, &built);
            crate::pools::for_entry(config, &catalogs, harness, accounts)?
        }
        None => Vec::new(),
    };
    let default_pool = accounts
        .first()
        .filter(|first| crate::pools::is_pool(config, first))
        .cloned();
    let others = if any {
        crate::serve::other_accounts(config, harness, &listed, &built)
    } else {
        Vec::new()
    };
    let unfit = crate::serve::unfit_accounts(config, harness, &built);
    Ok(built
        .offering(store, listed, others)
        .with_unfit(unfit)
        .with_pools(pools, default_pool)
        .with_config(Arc::new(config.clone())))
}

/// The harness other than `runs` whose own account provider made the account `held`, when one did: the login of another harness, or
/// a kind another harness's provider offers.
fn other_harness(config: &Config, held: &crate::accounts::Held, runs: &str) -> Option<String> {
    let kind = &held.grant().kind;
    let owner = if kind == coqui_acp_api::HARNESS_LOGIN {
        Some(held.owner().to_owned())
    } else {
        crate::accounts::matching::Catalogs::new(config)
            .made(kind)
            .and_then(|(made, _)| made.harness)
    };
    owner.filter(|owner| owner != runs)
}

/// What the harness lists on the login it has where it runs, as the automatic `local` account is.
pub(crate) fn as_local(built: &kind::Harness) -> Choices {
    as_local_at(built, unix_now())
}

fn as_local_at(built: &kind::Harness, now: i64) -> Choices {
    let connection = built.connection(None, None, CacheLifetime::Default);
    ask(
        built,
        connection.harness.as_ref(),
        (connection.spawner, NoAccounts.into_object()),
        Who::Local,
        now,
    )
}

/// What the account `account` of `built`'s entry lists, asked as a session on it would be: the account is held for the call, an
/// account another provider made is listed by that provider, which knows what its kind is, and one a gateway serves by the
/// gateway's own model. With `any`, the account may be one the entry does not list.
pub(crate) fn as_account(
    config: &Config,
    built: &kind::Harness,
    account: &str,
    any: bool,
) -> Choices {
    as_account_at(config, built, account, any, unix_now())
}

fn as_account_at(
    config: &Config,
    built: &kind::Harness,
    account: &str,
    any: bool,
    now: i64,
) -> Choices {
    if built.accounts_host().is_none() {
        return Choices::failed(format!("{} offers no accounts", built.id()));
    }
    match built.hold_account(account, LISTING_HOLDER, any) {
        Ok(held) => held_choices(config, built, &held, now),
        Err(Refusal::InUse(holder)) => match built.account_named(account, any) {
            Some((_, offered, _)) => {
                let key = ListedKey::of(built, offered);
                let looked = LookedUp::unasked(&key, NotRead::InUse, now);
                let connection = built.connection(None, None, CacheLifetime::Default);
                choices_of(connection.harness.as_ref(), looked)
            }
            None => Choices::failed(Refusal::InUse(holder).client_reason()),
        },
        Err(refusal) => Choices::failed(refusal.client_reason()),
    }
}

/// Who made the account a call lists the models of, when it was not the harness's own provider: that provider, and the number of the
/// source the keeper hears the renewals through.
type Maker = Option<(Arc<dyn AccountProvider>, u64)>;

/// The provider that lists what the account `held` lists, when another than the harness's own does.
fn maker_of(config: &Config, built: &kind::Harness, held: &Held) -> Result<Maker, String> {
    let Some(store) = built.accounts_host() else {
        return Err(format!("{} offers no accounts", built.id()));
    };
    if let Some(maker) = built.makers().for_kind(&held.grant().kind) {
        // A maker lists what it made, whichever harness is asked.
        return Ok(Some((maker.provider(), store.source())));
    }
    let Some(made_by) = other_harness(config, held, built.id()) else {
        return Ok(None);
    };
    crate::accounts::commands::provider_for(config, &made_by)
        .and_then(|other| {
            other
                .account_provider()
                .map(Arc::clone)
                .map_err(crate::cli::Failed::run)
        })
        .map(|provider| Some((provider, store.source())))
        .map_err(|failed| failed.to_string())
}

/// What the account `held` lists, asked as [`as_account`] asks it, of an account a connection already holds: it is not held again.
pub(crate) fn held_choices(
    config: &Config,
    built: &kind::Harness,
    held: &Held,
    now: i64,
) -> Choices {
    let owner = match maker_of(config, built, held) {
        Ok(owner) => owner,
        Err(why) => return Choices::failed(why),
    };
    let connection = built.connection(None, Some(held), CacheLifetime::Default);
    let keeper = held.keeper(
        owner
            .as_ref()
            .map_or_else(|| built.plain_source(), |(_, source)| *source),
    );
    ask(
        built,
        connection.harness.as_ref(),
        (connection.spawner, keeper),
        Who::Held(held, owner.map(|(provider, _)| provider)),
        now,
    )
}

/// The models the account `held` lists and nothing else of it: what a session's model choices are kept to asks no more of the
/// program than the listing takes (no version, no description of it), and a listing read in the last ten minutes is not asked again.
/// The answer says when the list was read and why it is old, when it is.
pub(crate) fn held_models(config: &Config, built: &kind::Harness, held: &Held) -> LookedUp {
    held_listing(config, built, held, (unix_now(), Ask::Session))
}

fn held_listing(
    config: &Config,
    built: &kind::Harness,
    held: &Held,
    (now, ask): (i64, Ask),
) -> LookedUp {
    let owner = match maker_of(config, built, held) {
        Ok(owner) => owner,
        Err(why) => return LookedUp::failed(why),
    };
    let connection = built.connection(None, Some(held), CacheLifetime::Default);
    let keeper = held.keeper(
        owner
            .as_ref()
            .map_or_else(|| built.plain_source(), |(_, source)| *source),
    );
    models_of_at(
        built,
        (connection.spawner, keeper),
        Who::Held(held, owner.map(|(provider, _)| provider)),
        (now, ask),
    )
}

/// What the account `name` lists, read as its usage is: with no session and no program started, and the last good list when it
/// cannot be listed now. A login that rotates is never taken for it, so only what a chat on it listed answers. A list read in the last ten minutes is not
/// asked again, nor is a provider that gave none in the last minute. `keyed` is told whose list is being read.
fn account_listing(
    config: &Config,
    (name, account): (&str, &crate::config::AccountConfig),
    store: &Arc<crate::accounts::Accounts>,
    now: i64,
    keyed: impl Fn(ListedKey),
) -> LookedUp {
    let endpoints = limits::Endpoints::default();
    let listed = crate::network::routes::on_account(&account.id, |_| {
        let built = through(config, (name, account), store, &endpoints, None)?
            .built
            .with_config(Arc::new(config.clone()));
        let key = ListedKey::of(&built, account);
        keyed(key.clone());
        let rotates = account.kind != HARNESS_LOGIN
            && built
                .account_named(name, true)
                .is_some_and(|(_, _, info)| info.rotates);
        let vendor = crate::profile::hosted::harness_identity(Some(built.id()), "");
        let looked = if rotates {
            unheld_listing(store, account, &key, now)
        } else {
            match built.hold_account(name, LISTING_HOLDER, true) {
                Ok(held) => held_listing(config, &built, &held, (now, Ask::Page)),
                Err(Refusal::InUse(_)) => LookedUp::unasked(&key, NotRead::InUse, now),
                Err(refusal) => LookedUp::failed(refusal.client_reason()),
            }
        };
        Ok::<_, String>(LookedUp { vendor, ..looked })
    });
    match listed {
        Ok(Ok(looked)) => looked,
        Ok(Err(why)) => LookedUp::failed(why),
        Err(failure) => LookedUp::failed(failure.to_string()),
    }
}

/// Why a login that rotates is not read for a listing: the account has nothing to read it with, a chat holds it, or it waits for
/// one.
fn unheld_listing(
    store: &crate::accounts::Accounts,
    account: &crate::config::AccountConfig,
    key: &ListedKey,
    now: i64,
) -> LookedUp {
    let refused = match store.load(&account.id) {
        Ok(Some(_)) => None,
        Ok(None) => Some(Refusal::NoCredentials),
        Err(error) => Some(Refusal::Store(error.to_string())),
    };
    if let Some(refusal) = refused {
        return LookedUp::failed(refusal.client_reason());
    }
    let why = if store.held(&account.id) {
        NotRead::InUse
    } else {
        NotRead::UntilChat
    };
    LookedUp::unasked(key, why, now)
}

/// How long a listing of several accounts waits for their models.
const LISTED_WITHIN: Duration = Duration::from_secs(10);

/// What a reading of several accounts' lists says while it goes on.
enum Heard {
    Key(usize, ListedKey),
    Listed(usize, Box<LookedUp>),
}

/// The lists of several accounts, being read at the same time since [`start_listings`].
pub(crate) struct Listings {
    heard: mpsc::Receiver<Heard>,
    until: std::time::Instant,
    count: usize,
}

/// Begins reading [`account_listing`] for each of `wanted`, at the same time.
pub(crate) fn start_listings(
    config: &Config,
    store: &Arc<crate::accounts::Accounts>,
    wanted: &[(String, crate::config::AccountConfig)],
) -> Listings {
    // The threads may outlive the caller, so each takes what it reads with it.
    let config = Arc::new(config.clone());
    let (sender, heard) = mpsc::channel();
    for (at, (name, account)) in wanted.iter().enumerate() {
        let (config, store, sender) = (Arc::clone(&config), Arc::clone(store), sender.clone());
        let (name, account) = (name.clone(), account.clone());
        #[cfg(test)]
        let makers = crate::makers::stand_ins::named();
        std::thread::spawn(move || {
            #[cfg(test)]
            let _makers = crate::makers::stand_ins::serving(makers);
            // Nobody listens once the listing has stopped waiting.
            let keyed = |key| {
                let _ = sender.send(Heard::Key(at, key));
            };
            let looked = account_listing(&config, (&name, &account), &store, unix_now(), keyed);
            let _ = sender.send(Heard::Listed(at, Box::new(looked)));
        });
    }
    Listings {
        heard,
        until: std::time::Instant::now() + LISTED_WITHIN,
        count: wanted.len(),
    }
}

impl Listings {
    /// The lists, in the order asked, once [`LISTED_WITHIN`] of the start at the latest: an account whose provider has not
    /// answered by then gets its last good list, or says so. The reading goes on, and what it lists is kept.
    pub(crate) fn wait(self) -> Vec<LookedUp> {
        let mut keys: Vec<Option<ListedKey>> = vec![None; self.count];
        let mut listed: Vec<Option<LookedUp>> = (0..self.count).map(|_| None).collect();
        while listed.iter().any(Option::is_none) {
            let left = self
                .until
                .saturating_duration_since(std::time::Instant::now());
            match self.heard.recv_timeout(left) {
                Ok(Heard::Key(at, key)) => keys[at] = Some(key),
                Ok(Heard::Listed(at, looked)) => listed[at] = Some(*looked),
                Err(_) => break,
            }
        }
        listed
            .into_iter()
            .zip(keys)
            .map(|(looked, key)| {
                looked.unwrap_or_else(|| match key.and_then(|key| LISTED_MODELS.last_good(&key)) {
                    Some(kept) => LookedUp::kept(kept, NOT_IN_TIME.to_owned(), unix_now()),
                    None => LookedUp::failed(NOT_IN_TIME.to_owned()),
                })
            })
            .collect()
    }
}

/// [`start_listings`] and the wait for them.
pub(crate) fn account_listings(
    config: &Config,
    store: &Arc<crate::accounts::Accounts>,
    wanted: &[(String, crate::config::AccountConfig)],
) -> Vec<LookedUp> {
    start_listings(config, store, wanted).wait()
}

/// A number that tells what `[host.account_providers]` declares from another declaring.
fn declared_digest(config: &Config) -> u64 {
    let mut text = String::new();
    for (id, settings) in &config.account_providers {
        text.push_str(id);
        text.push('\0');
        text.push_str(&crate::accounts::written(
            &coqui_acp_api::guatiao::Value::from(settings.as_map().clone()),
        ));
        text.push('\0');
    }
    digest(&text)
}

/// A number that tells `text` from other text.
fn digest(text: &str) -> u64 {
    use core::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

/// The key of what the account `held` lists for `built`'s harness, asked the way `way` leaves.
fn listing_key(built: &kind::Harness, held: &Held, way: &Way) -> ListingKey {
    let state = built.config().map_or(0, |config| {
        digest(&format!(
            "{:?}",
            (&config.entries, &config.accounts, declared_digest(config))
        ))
    });
    let route = digest(way.mark());
    ListingKey {
        listed: ListedKey::of(built, held.account()),
        state: format!(
            "{}\0{state:x}\0{route:x}\0{}",
            held.revision(),
            crate::setup::generation()
        ),
    }
}

/// What a pool lists: the models any of its accounts a connection may use lists, each once, with the accounts that list it. A
/// member that could not list says why, and the pool is known when any member is.
pub(crate) fn pool_choices(
    config: &Config,
    built: &kind::Harness,
    pool: &coqui_acp_pool::accounts::EntryPool,
    any: bool,
    now: i64,
) -> Choices {
    let mut merged = Choices::unknown("no account of the pool listed its models");
    let mut models: Vec<ModelInfo> = Vec::new();
    let mut of: Vec<Vec<String>> = Vec::new();
    let mut stale: Option<(u64, Option<i64>, String, Option<&'static str>)> = None;
    for member in pool.usable(any) {
        let one = as_account_at(config, built, &member.name, any, now);
        let why = (!one.known).then(|| {
            one.unknown_because
                .clone()
                .unwrap_or_else(|| "it lists no models before a session".to_owned())
        });
        if let Some(reason) = &one.stale_because {
            let age = one.age_seconds.unwrap_or(0);
            if stale.as_ref().is_none_or(|(best, ..)| age > *best) {
                stale = Some((
                    age,
                    one.listed_at,
                    format!("{}: {reason}", member.name),
                    one.not_read,
                ));
            }
        }
        if one.known && !merged.known {
            merged = Choices {
                models: Vec::new(),
                members: Vec::new(),
                stale_because: None,
                age_seconds: None,
                listed_at: None,
                not_read: None,
                ..one.clone()
            };
        }
        for model in one.models {
            match models.iter().position(|seen| seen.id == model.id) {
                Some(at) => of[at].push(member.name.clone()),
                None => {
                    of.push(vec![member.name.clone()]);
                    models.push(model);
                }
            }
        }
        merged.members.push((member.name.clone(), why));
    }
    if let Some((age, listed_at, reason, not_read)) = stale {
        merged.not_read = not_read;
        merged.stale_because = Some(reason);
        merged.age_seconds = Some(age);
        merged.listed_at = listed_at;
    }
    merged.models = models;
    merged.model_accounts = of;
    merged
}

/// What the program of an entry that runs one lists, asked of the file `resolve` makes of the program as canoa.cfg names it (the
/// program as written when it makes none).
pub(crate) fn probe_agent(
    name: &str,
    (program, args): (&OsString, &[OsString]),
    wait: Duration,
    resolve: &dyn Fn(&OsStr) -> Option<OsString>,
) -> Choices {
    let resolved = resolve(program).unwrap_or_else(|| program.clone());
    probed(name, &resolved, args, wait)
}

/// What a program speaking ACP lists in a session of its own, asked once per version of the program.
fn probed(name: &str, program: &OsString, args: &[OsString], wait: Duration) -> Choices {
    let program_text = program.to_string_lossy().into_owned();
    let version = version_of(&program_text);
    let key = version.as_ref().map(|version| {
        format!(
            "{name}\0{program_text}\0{}\0{version}",
            args.iter()
                .map(|arg| arg.to_string_lossy())
                .collect::<Vec<_>>()
                .join(" ")
        )
    });
    if let Some(key) = &key
        && let Some(held) = PROBED.lock().ok().and_then(|held| held.get(key).cloned())
    {
        return held;
    }
    let mut choices = match probe::ask(program, args, &[], wait) {
        Ok(probed) if probed.models.is_empty() => Choices::unknown(
            "this agent's session lists no models or efforts, so they are known once a session has started",
        ),
        Ok(probed) => Choices {
            known: true,
            unknown_because: None,
            models: probed.models,
            modes: probed.modes,
            default_mode: probed.default_mode,
            ..Choices::unknown("")
        },
        Err(probe::Failure::NotInstalled(why)) => Choices {
            unknown_kind: Some("not_installed"),
            ..Choices::unknown(why)
        },
        Err(failure) => Choices::failed(failure.text().to_owned()),
    };
    choices.program = Some(program_text);
    choices.program_version = version;
    if choices.known
        && let Some(key) = key
        && let Ok(mut held) = PROBED.lock()
    {
        held.insert(key, choices.clone());
    }
    choices
}

/// Whose models are asked for.
enum Who<'a> {
    /// The automatic `local` account: the harness on its own login, as its configuration stands.
    Local,
    /// An account held for the call, and the account provider of another harness that made it, when the harness's own did not.
    Held(&'a Held, Option<Arc<dyn AccountProvider>>),
}

/// Why a provider was not asked, which is no failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NotRead {
    /// A chat, or a command, holds a login that only one of them may hold.
    InUse,
    /// The login rotates, or its models are listed by running the agent's program, so only a chat on it reads them.
    UntilChat,
}

impl NotRead {
    /// The name a client words it by.
    pub(crate) const fn code(self) -> &'static str {
        match self {
            Self::InUse => "in_use",
            Self::UntilChat => "until_chat",
        }
    }

    /// The host's own words, for a list that is `kept` or for none.
    const fn words(self, kept: bool) -> &'static str {
        match (self, kept) {
            (Self::InUse, _) => "in use by a chat",
            (Self::UntilChat, true) => "its models are read again once a chat opens on it",
            (Self::UntilChat, false) => "its models are listed once a chat has opened on it",
        }
    }
}

/// What a model lookup answered: the listing itself, when it was read, and (when an old list is given) why it was not read again
/// and how old it is.
pub(crate) struct LookedUp {
    pub(crate) listing: ModelListing,
    pub(crate) listed_at: Option<i64>,
    pub(crate) stale_because: Option<String>,
    pub(crate) age_seconds: Option<u64>,
    pub(crate) not_read: Option<NotRead>,
    /// The agent the list was read for, as its vendor is known, when a listing of accounts read it.
    pub(crate) vendor: Option<&'static str>,
}

impl LookedUp {
    /// `listing` as it came, with nothing said of its age.
    fn of(listing: ModelListing) -> Self {
        Self {
            listing,
            listed_at: None,
            stale_because: None,
            age_seconds: None,
            not_read: None,
            vendor: None,
        }
    }

    fn failed(why: String) -> Self {
        Self::of(ModelListing::unavailable(UnknownKind::Failed, why))
    }

    /// A kept list that stands as read just now.
    fn fresh(kept: KeptListing) -> Self {
        Self {
            listed_at: Some(kept.listed_at),
            ..Self::of(kept.listing)
        }
    }

    /// A kept list said to be old because of `why`.
    fn kept(kept: KeptListing, why: String, now: i64) -> Self {
        Self {
            age_seconds: Some(u64::try_from(now.saturating_sub(kept.listed_at)).unwrap_or(0)),
            stale_because: Some(why),
            ..Self::fresh(kept)
        }
    }

    /// What a login that was not read answers: its kept list, said to be old only past [`LISTED_FOR`], or why there is none.
    fn unasked(key: &ListedKey, why: NotRead, now: i64) -> Self {
        if let Some(kept) = LISTED_MODELS.recent(key, now) {
            return Self::fresh(kept);
        }
        let looked = match LISTED_MODELS.last_good(key) {
            Some(kept) => Self::kept(kept, why.words(true).to_owned(), now),
            None => Self::of(ModelListing::unknown(why.words(false))),
        };
        Self {
            not_read: Some(why),
            ..looked
        }
    }
}

/// Guards a provider's answer so an empty or id-less list is always a named failure, even for providers not ours.
fn guard_listing(listing: ModelListing) -> ModelListing {
    if !listing.known || listing.signed_out {
        return listing;
    }
    ModelListing::read(
        "the provider's model list",
        listing.models.len(),
        listing.models,
    )
}

/// Finishes a lookup against [`LISTED_MODELS`]: stores a good listing, and on failure serves the last good listing kept in memory
/// with its age and the failure reason.
fn settle_listing(key: ListingKey, generation: u64, raw: ModelListing, now: i64) -> LookedUp {
    let listing = guard_listing(raw);
    if listing.known && !listing.models.is_empty() && !listing.signed_out {
        LISTED_MODELS.put(key, generation, listing.clone(), now);
        return LookedUp {
            listed_at: Some(now),
            ..LookedUp::of(listing)
        };
    }
    LISTED_MODELS.note_failure(&key.listed, generation, listing.clone(), now);
    after_failure(&key.listed, listing, now)
}

/// What an answer that gave no list to keep comes to: the last good list, unless the program is not there or nobody is signed in.
fn after_failure(key: &ListedKey, listing: ModelListing, now: i64) -> LookedUp {
    if !listing.known
        && listing.unknown_kind != Some(UnknownKind::NotInstalled)
        && let Some(kept) = LISTED_MODELS.last_good(key)
    {
        let reason = listing
            .unknown_because
            .unwrap_or_else(|| "the provider could not list its models".to_owned());
        return LookedUp::kept(kept, reason, now);
    }
    LookedUp::of(listing)
}

/// How a list is asked for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Ask {
    /// For a session, or for someone choosing a model: a list read in another state of the host is read again.
    Session,
    /// For a listing of accounts, which starts no program and asks no service for a list read in the last ten minutes, nor for one that gave none in
    /// the last minute.
    Page,
}

/// The models of the account asked for, as the account provider of its kind lists them (an account a gateway serves is listed by
/// the gateway's own model, which no account provider describes). A good listing stands for ten minutes and is kept for as long as
/// the host runs so a later failure or empty answer serves it with its age and the reason of the failure.
fn models_of_at(
    built: &kind::Harness,
    (spawner, keeper): (Object<dyn ProcessSpawner>, Object<dyn AccountKeeper>),
    who: Who<'_>,
    (now, ask): (i64, Ask),
) -> LookedUp {
    let listed = match &who {
        Who::Local => ListedKey::of(built, &crate::config::AccountConfig::local(built.id())),
        Who::Held(held, _) => ListedKey::of(built, held.account()),
    };
    let generation = LISTED_MODELS.generation(&listed);
    let turn = match (&who, ask) {
        (Who::Held(..), Ask::Page) => Some(LISTED_MODELS.turn(&listed)),
        _ => None,
    };
    let _turn = turn
        .as_ref()
        .map(|turn| turn.lock().unwrap_or_else(PoisonError::into_inner));
    let (grant, other, key, way) = match who {
        Who::Local => (
            AccountGrant::new(LOCAL_ACCOUNT, HARNESS_LOGIN),
            None,
            ListingKey {
                listed,
                state: String::new(),
            },
            None,
        ),
        Who::Held(held, other) => {
            // A route that cannot be used refuses here: an earlier listing would hide that.
            let way = match account_way(held.id()) {
                Ok(way) => way,
                Err(failure) => return LookedUp::failed(failure.to_string()),
            };
            let key = listing_key(built, held, &way);
            let kept = match ask {
                Ask::Session => LISTED_MODELS.fresh(&key, now),
                Ask::Page => LISTED_MODELS.recent(&key.listed, now),
            };
            if let Some(kept) = kept {
                return LookedUp::fresh(kept);
            }
            if ask == Ask::Page
                && let Some(failure) = LISTED_MODELS.failure(&key.listed, now)
            {
                return after_failure(&key.listed, failure, now);
            }
            if let Some(listing) = held.gateway_models() {
                return settle_listing(key, generation, listing, now);
            }
            // The account's own provider, a maker included, is given every credential the account holds.
            (
                if other.is_some() {
                    held.provider_grant()
                } else {
                    held.grant()
                },
                other,
                key,
                Some(way),
            )
        }
    };
    let provider = match other {
        Some(provider) => provider,
        None => match built.account_provider() {
            Ok(provider) => Arc::clone(provider),
            Err(why) => return LookedUp::of(ModelListing::unknown(why)),
        },
    };
    let id = grant.id.clone();
    // Usage is read with no program started, so a provider that lists by running one is not made to for the page.
    let (spawner, wanted_program) = match ask {
        Ask::Session => (spawner, None),
        Ask::Page => {
            let (spawner, asked) = no_programs::no_programs(spawner);
            (spawner, Some(asked))
        }
    };
    let read = || provider.models(AccountModelsQuery::new(grant), spawner, keeper);
    let raw = match &way {
        Some(way) => way.run(&id, read),
        None => read(),
    }
    .unwrap_or_else(|error| ModelListing::unavailable(UnknownKind::Failed, error.message()));
    if !raw.known && wanted_program.is_some_and(|asked| asked.load(Ordering::SeqCst)) {
        return LookedUp::unasked(&key.listed, NotRead::UntilChat, now);
    }
    settle_listing(key, generation, raw, now)
}

/// Asks the account provider for the models of the account `who` names, and `harness` for its program and its version. The
/// provider placed the account's login for the call and tells `keeper` of a renewal the program made.
fn ask(
    built: &kind::Harness,
    harness: &dyn AcpHarness,
    handed: (Object<dyn ProcessSpawner>, Object<dyn AccountKeeper>),
    who: Who<'_>,
    now: i64,
) -> Choices {
    choices_of(
        harness,
        models_of_at(built, handed, who, (now, Ask::Session)),
    )
}

/// What `looked` offers, with what `harness` says of its program and of the cache.
fn choices_of(harness: &dyn AcpHarness, looked: LookedUp) -> Choices {
    let listing = looked.listing;
    let info = harness.describe().ok();
    let program = harness.program().ok().flatten();
    let program_version = program.as_deref().and_then(version_of);
    Choices {
        known: listing.known,
        unknown_because: listing.unknown_because,
        unknown_kind: listing.unknown_kind.map(|kind| match kind {
            UnknownKind::NotInstalled => "not_installed",
            _ => "failed",
        }),
        stale_because: looked.stale_because,
        age_seconds: looked.age_seconds,
        listed_at: looked.listed_at,
        not_read: looked.not_read.map(NotRead::code),
        signed_out: listing.signed_out,
        models: listing.models,
        modes: Vec::new(),
        default_mode: None,
        program,
        program_version,
        cache_lifetime: info.as_ref().and_then(|info| info.cache_lifetime.clone()),
        cache_choices: info
            .map(|info| {
                info.cache_choices
                    .into_iter()
                    .map(|lifetime| (lifetime, cache_lifetime_label(lifetime).to_owned()))
                    .collect()
            })
            .unwrap_or_default(),
        configured_cache_lifetime: None,
        model_accounts: Vec::new(),
        members: Vec::new(),
    }
}

/// The first line `program --version` prints, when it answers in time.
fn version_of(program: &str) -> Option<String> {
    let (send, receive) = mpsc::channel();
    let program = program.to_owned();
    std::thread::spawn(move || {
        let _ = send.send(
            Command::new(program)
                .arg("--version")
                .stdin(Stdio::Null)
                .stderr(Stdio::Null)
                .output(),
        );
    });
    let output = receive.recv_timeout(VERSION_WAIT).ok()?.ok()?;
    let text = String::from_utf8_lossy(&output.stdout);
    let line = text.lines().map(str::trim).find(|line| !line.is_empty())?;
    let mut end = line.len().min(VERSION_BYTES);
    while !line.is_char_boundary(end) {
        end -= 1;
    }
    Some(line[..end].to_string())
}

/// What the provider of the account `name` of canoa.cfg reports of its allowances, with the account-side readers sent to
/// `endpoints` where it names one; see [`usage_for`].
///
/// # Errors
///
/// Why the account could not be asked: it is not in canoa.cfg, its provider could not be built, or its credential is held.
#[cfg(test)]
pub(crate) fn usage_at(
    config: &Config,
    name: &str,
    store: &Arc<crate::accounts::Accounts>,
    endpoints: &limits::Endpoints,
) -> Result<Value, String> {
    let account = config
        .accounts
        .get(name)
        .ok_or_else(|| format!("no account called {name}"))?;
    usage_for(config, (name, account), store, endpoints)
}

/// What an account's provider reported with no session: the report, and who the account is when its agent says.
#[derive(Debug)]
pub(crate) struct UsageRead {
    pub(crate) report: coqui_acp_api::UsageReport,
    /// The account's email or name and its plan, from the agent's own reader.
    pub(crate) account: Option<canoa::usage_reader::AccountDetails>,
    /// Whether the row may answer again for a while. A failed reading of what the agent stores is not kept: asking again costs
    /// nothing, and a sign-in meanwhile changes the answer.
    pub(crate) keep: bool,
}

#[cfg(test)]
impl UsageRead {
    /// The row `usage/read` and `usage/limits` list: the report, and `details` (`label`, `plan`) when the agent said who it is.
    pub(crate) fn row(self) -> Result<Value, String> {
        let mut row = serde_json::to_value(self.report).map_err(|error| error.to_string())?;
        if let (Some(object), Some(details)) = (row.as_object_mut(), self.account) {
            object.insert(
                "details".to_owned(),
                serde_json::json!({"label": details.label, "plan": details.plan}),
            );
        }
        Ok(row)
    }
}

/// What the provider of the account `name` reports of its allowances with no session, as one row of `usage/limits` (`account`,
/// `observed_at`, `buckets`, `limit`); `supported: false` with a reason when the provider learns them only in a turn. The account
/// is `name` in canoa.cfg or the automatic `local` account of a harness (`AccountConfig::local`, which no file holds). Asked
/// through an entry of the account's provider that offers it, else any that runs the provider, else the provider's own defaults.
///
/// # Errors
///
/// Why the account could not be asked: its provider could not be built, or its credential is held.
#[cfg(test)]
pub(crate) fn usage_for(
    config: &Config,
    (name, account): (&str, &crate::config::AccountConfig),
    store: &Arc<crate::accounts::Accounts>,
    endpoints: &limits::Endpoints,
) -> Result<Value, String> {
    usage_report_for(config, (name, account), store, endpoints)?.row()
}

pub(crate) fn usage_report_for(
    config: &Config,
    (name, account): (&str, &crate::config::AccountConfig),
    store: &Arc<crate::accounts::Accounts>,
    endpoints: &limits::Endpoints,
) -> Result<UsageRead, String> {
    usage_report_in(config, (name, account), store, endpoints, None)
}

/// What the login `harness` keeps in `folder` has left: the program's login read as an entry of it would with that folder as its
/// `login_dir`, whether or not canoa.cfg names the folder.
///
/// # Errors
///
/// Why it could not be asked: the harness's provider could not be built, or it names its folder by no variable.
pub(crate) fn usage_in_folder(
    config: &Config,
    harness: &str,
    folder: &std::path::Path,
    store: &Arc<crate::accounts::Accounts>,
) -> Result<coqui_acp_api::UsageReport, String> {
    let mut account = crate::config::AccountConfig::local(harness);
    account.id = kind::login_dir::usage_id(folder, harness);
    let name = coqui_acp_api::LOCAL_ACCOUNT;
    let ask = || {
        usage_report_in(
            config,
            (name, &account),
            store,
            &limits::Endpoints::default(),
            Some(folder),
        )
    };
    let read = match crate::run::readings::current() {
        Some(book) => book.ask_usage(&account.id, false, ask),
        None => ask(),
    };
    read.map(|read| read.report)
}

/// The harness an account is read through with no session, and what it is configured with.
struct Through {
    registry: Arc<coqui_acp_api::guatiao::library::Registry>,
    harness: String,
    configured: Settings,
    own: Map<String, Value>,
    built: kind::Harness,
}

fn through(
    config: &Config,
    (name, account): (&str, &crate::config::AccountConfig),
    store: &Arc<crate::accounts::Accounts>,
    endpoints: &limits::Endpoints,
    in_folder: Option<&std::path::Path>,
) -> Result<Through, String> {
    fn folder(entry: &crate::config::Entry) -> Option<std::path::PathBuf> {
        match &entry.kind {
            EntryKind::Harness { options, .. } => options.login_dir.clone(),
            _ => None,
        }
    }
    let harness = crate::accounts::matching::Catalogs::new(config).reading_harness(account)?;
    let harness = harness.as_str();
    let runs = |entry: &&crate::config::Entry| matches!(&entry.kind, EntryKind::Harness { harness: each, .. } if each == harness);
    // The login of an entry's `login_dir` is read through that entry; the program's usual login through one that names no folder.
    let entry = config
        .entries
        .iter()
        .filter(runs)
        .find(|entry| {
            folder(entry).is_some_and(|dir| kind::login_dir::usage_id(&dir, harness) == account.id)
        })
        .or_else(|| {
            config.entries.iter().filter(runs).find(|entry| {
                matches!(&entry.kind, EntryKind::Harness { accounts, .. } if accounts.iter().any(|each| each == name))
            })
        })
        .or_else(|| config.entries.iter().filter(runs).find(|entry| folder(entry).is_none()))
        .or_else(|| config.entries.iter().find(runs));
    let login_dir = in_folder
        .map(std::path::Path::to_path_buf)
        .or_else(|| entry.and_then(folder));
    let (registry, configured, mut account_settings) = match entry.map(|entry| (entry, &entry.kind))
    {
        Some((
            entry,
            EntryKind::Harness {
                origin,
                executable,
                options,
                settings,
                account_settings,
                ..
            },
        )) => {
            let checked = config.checked_origin(origin.as_ref());
            let registry = kind::registry(checked.as_ref()).map_err(|error| error.to_string())?;
            let configured = crate::serve::harness_settings(
                &registry,
                entry,
                harness,
                executable.as_ref(),
                options,
                settings.as_ref(),
            );
            (
                registry,
                configured,
                account_settings.clone().unwrap_or_default().to_json(),
            )
        }
        _ => {
            // No entry runs it: the built-in provider as the host runs it, with the Store's copy of its program when it has one.
            let registry = kind::registry(None).map_err(|error| error.to_string())?;
            let configured =
                crate::serve::builtin_provider_settings(&registry, harness, None, None);
            (registry, configured, Map::new())
        }
    };
    let own = account_settings.clone();
    // A stand-in for the provider's usage endpoint is the account provider's own setting.
    if let Some(endpoint) = endpoints.of(harness) {
        account_settings
            .entry("usage_endpoint")
            .or_insert_with(|| Value::String(endpoint.to_owned()));
    }
    let built = kind::Harness::new(
        &registry,
        harness,
        (
            &configured,
            &Settings::from_json(&account_settings).map_err(|why| why.to_string())?,
        ),
        false,
        Vec::new(),
        crate::makers::Makers::of(config),
    )
    .map_err(|error| error.to_string())?
    .in_login_dir(
        &registry,
        (
            login_dir.as_deref(),
            entry.is_some_and(|entry| {
                matches!(&entry.kind, EntryKind::Harness { options, .. } if options.usual_login)
            }),
        ),
    )?;
    let listed = crate::serve::offered_accounts(config, harness, &[name.to_owned()], &built)?;
    let built = built.offering(store, listed, Vec::new());
    Ok(Through {
        harness: harness.to_owned(),
        registry,
        configured,
        own,
        built,
    })
}

fn usage_report_in(
    config: &Config,
    (name, account): (&str, &crate::config::AccountConfig),
    store: &Arc<crate::accounts::Accounts>,
    endpoints: &limits::Endpoints,
    in_folder: Option<&std::path::Path>,
) -> Result<UsageRead, String> {
    let Through {
        registry,
        harness,
        configured,
        own,
        built,
    } = through(config, (name, account), store, endpoints, in_folder)?;
    let harness = harness.as_str();
    // The harness's reader tells of the harness's own login, so the account of a maker no harness owns is not read with it.
    let own_login = account.owner.is_some()
        || crate::accounts::matching::Catalogs::new(config)
            .made(&account.kind)
            .is_none_or(|(made, _)| made.harness.is_some());
    // Every way of reading asks as the account leaves the host: its provider, a reader of the stored login, and a program
    // started to be read.
    crate::network::routes::on_account(&account.id, |way| {
        let report = limits::read(&built, name, account)?;
        if report.supported || !own_login {
            return Ok(UsageRead {
                report,
                account: None,
                keep: true,
            });
        }
        Ok(
            usage_via_reader(&registry, harness, (&configured, &own), account, way)?.unwrap_or(
                UsageRead {
                    report,
                    account: None,
                    keep: true,
                },
            ),
        )
    })
    .map_err(|failure| failure.to_string())?
}

/// The account's figures from the harness's usage reader, with no session open: read from what the agent stores when the reader
/// can, else read from the program started for the moment.
fn usage_via_reader(
    registry: &Arc<coqui_acp_api::guatiao::library::Registry>,
    harness: &str,
    (configured, own): (&Settings, &Map<String, Value>),
    account: &crate::config::AccountConfig,
    way: &Way,
) -> Result<Option<UsageRead>, String> {
    let preset = crate::bundled::ALL
        .iter()
        .find(|bundle| bundle.preset.harness == Some(harness))
        .map(|bundle| &bundle.preset);
    let Some(reader) = preset.and_then(|preset| preset.usage).and_then(|id| {
        crate::usage_splice::Reader::offered_by(id, &[Arc::clone(registry)])
            .or_else(|| crate::usage_splice::Reader::named(id))
    }) else {
        return Ok(None);
    };
    if reader.info().stored {
        return Ok(Some(way.run(&account.id, || {
            usage_stored(&reader, configured, own, account)
        })));
    }
    let executable = configured.text("executable").map(OsString::from);
    let Some(program) =
        crate::sources::resolve_agent_program(Some(harness), executable.as_deref(), None)
    else {
        return Ok(None);
    };
    let name = preset.map_or(harness, |preset| preset.name);
    let args: Vec<OsString> = preset
        .map(|preset| preset.args.iter().map(OsString::from).collect())
        .unwrap_or_default();
    usage_from_program(&reader, name, (program, args), account, way).map(Some)
}

/// What `reader` reads of the agent `name` in the `program` started for it, which leaves by the account's way.
///
/// # Errors
///
/// The program cannot be given that way, so it is not started.
fn usage_from_program(
    reader: &crate::usage_splice::Reader,
    name: &str,
    (program, args): (OsString, Vec<OsString>),
    account: &crate::config::AccountConfig,
    way: &Way,
) -> Result<UsageRead, String> {
    let mut environment: Vec<(String, OsString)> = Vec::new();
    if way.route().is_some() {
        crate::network::session::put_variables(
            &mut environment,
            &way.variables()?,
            true,
            |value| value.into(),
        );
    } else {
        // The host's starter adds them itself, by the network this work runs on; what is asked here is whether it can.
        way.additions(&[], false)?;
    }
    let environment: Vec<(OsString, OsString)> = environment
        .into_iter()
        .map(|(name, value)| (name.into(), value))
        .collect();
    let asked = match probe::ask_usage(reader, &program, &args, &environment) {
        Ok(asked) => asked,
        Err(why) => {
            return Ok(UsageRead {
                report: coqui_acp_api::UsageReport::unsupported(format!(
                    "{name} was started to read the account and gave nothing ({}): start {name} and sign in there",
                    why.text()
                )),
                account: None,
                keep: false,
            });
        }
    };
    let mut report = coqui_acp_api::UsageReport::new();
    report.supported = true;
    report.sources = vec![coqui_acp_api::Source::Reported];
    report.account = Some(account.usage_id());
    report.observed_at = crate::usage_splice::unix_now();
    report.buckets = asked.buckets;
    Ok(UsageRead {
        report,
        account: asked.account,
        keep: true,
    })
}

/// What a reader that reads the agent's stored login says with no process (`root` 0), configured with the entry's account
/// settings and the harness's `executable` when they name none. Nothing is started: a failure is the answer, with who the
/// account is when the reader could still say.
fn usage_stored(
    reader: &crate::usage_splice::Reader,
    configured: &Settings,
    own: &Map<String, Value>,
    account: &crate::config::AccountConfig,
) -> UsageRead {
    let mut config = own.clone();
    if let Some(executable) = configured.text("executable")
        && !config.contains_key("executable")
    {
        config.insert(
            "executable".to_owned(),
            Value::String(executable.to_owned()),
        );
    }
    // A reader that declares a `search_path` is told where the host looks a program up by name.
    if reader.declares(canoa::search::SETTING) && !config.contains_key(canoa::search::SETTING) {
        config.insert(
            canoa::search::SETTING.to_owned(),
            Value::String(crate::sources::search_path().to_string_lossy().into_owned()),
        );
    }
    let read = reader
        .open_configured(&Value::Object(config))
        .and_then(|opened| {
            opened
                .reading
                .read(0, false)
                .map_err(|error| error.message().to_owned())
        });
    let (mut report, details) = match read {
        Ok(reading) => match reading.failure {
            None => {
                let mut report = coqui_acp_api::UsageReport::new();
                report.supported = true;
                report.sources = vec![coqui_acp_api::Source::Reported];
                report.buckets = reading.buckets;
                (report, reading.account)
            }
            Some(failure) => (
                coqui_acp_api::UsageReport::unsupported(failure.why),
                reading.account,
            ),
        },
        Err(why) => (coqui_acp_api::UsageReport::unsupported(why), None),
    };
    report.account = Some(account.usage_id());
    report.observed_at = crate::usage_splice::unix_now();
    UsageRead {
        keep: report.supported,
        report,
        account: details,
    }
}

#[cfg(test)]
pub(crate) mod tests;
