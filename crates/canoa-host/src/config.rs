//! The `[host]` table of canoa.cfg: what the host serves, and to whom. The other tables belong to the app and are not read.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use canoa::brand::CONFIG_FILE;
use std::ffi::OsString;
use std::path::Path;
#[cfg(test)]
use std::path::PathBuf;

use crate::format::{is_table, unset};
use guatiao::{Map, Value};
use indexmap::IndexMap;

mod assistant;
mod entries;
mod entries_parse;
pub(crate) mod layers;
mod limits;
mod notifications;
mod policy;
mod profiles;
mod raw;
mod sections;
mod types;

#[cfg(test)]
mod coverage_tests;
#[cfg(test)]
mod kb_tests;
#[cfg(test)]
mod limits_tests;
#[cfg(test)]
mod no_toml_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod today_tests;

pub use assistant::{AssistantConfig, AssistantSource};
pub use entries::{
    AccountConfig, AccountKeeping, CACHE_LIFETIMES, ConfigError, DEFAULT_SHARED_IDLE_SECONDS,
    Entry, EntryKind, HarnessOptions, HostProfile, ImportSearch, Listen, Origin, OverlayFolder,
    PoolConfig, SETTING_SOURCES, Settings, TransportListen, WebConfig, WebMode, WebTls,
    cache_lifetime_label, cache_lifetime_name, cache_lifetime_named,
};
pub(crate) use entries::{Bound, PoolIssue, usage_id};
pub use entries::{Handover, RoleConfig, RoleMember, RunLimits};
use entries_parse::{
    OriginKeys, TransportKeys, built_in_settings, check_unique, entry, extension_check,
    harness_options, local_agents_of, origin_of, remote_agents_of, tool_of, transport_of,
};
pub use entries_parse::{built_in_harnesses, is_built_in_harness};
pub use layers::{ENTRIES, INSTALLED_DIR_VARIABLE, Layers, merge_into};

/// What the host protects when the person wrote no `[permissions] protected` list: the app's recommended list, one file both read.
pub(crate) const RECOMMENDED_PROTECTED: &str = include_str!("protected_default.txt");
pub use limits::{
    DEFAULT_WARN_PERMILLE, LimitConfig, LimitFigure, LimitScope, LimitWindow, MAX_LIMIT_NAME,
};
use policy::{PolicyLayer, policy_of};
pub use profiles::CLIENT_KINDS;
use profiles::{
    any_hooks_are_folders, client_loadouts_of, default_loadout_of, loadouts_of, local_profiles_of,
    overlay_kb_of, overlay_options_of, presets_of, profile_of, skill_pins_of,
};
use raw::{
    RawAccount, RawAgent, RawAsks, RawCommon, RawDelegate, RawEnvironment, RawExtension, RawFile,
    RawHost, RawKb, RawLines, RawPool, RawProvider, RawRole, RawTelemetry, assist_of, network_of,
    schedules_of,
};
use sections::{
    account_of, check_title, config_error, control_of, directory_of, history_of, invalid,
    native_of, pool_of, raw_of, read_value, role_of, web_of,
};
pub(crate) use sections::{check_label, check_name, plain_absolute};
pub use types::{
    AgentProfile, AssistChoice, AssistConfig, AssistPool, Config, ContentConfig, ControlConfig,
    DEFAULT_CHOICE, DEFAULT_DAEMON_WAIT_SECONDS, DEFAULT_LINK_IDLE_SECONDS,
    DEFAULT_MAX_MESSAGE_BYTES, DEFAULT_MAX_PEERS, DEFAULT_MAX_SESSIONS, DEFAULT_PRESET,
    DIRECT_ROUTE, DelegateConfig, Extension, ExtensionCheck, HarnessTable, HistoryConfig,
    HistoryStoreEntry, KbConfig, KbEmbedder, KbRanker, KbSearch, Loadout, LocalProfiles, MAX_NAME,
    MAX_TITLE, McpChoice, McpListConfig, NativeConfig, NetworkRoutes, NotificationsConfig,
    NotifierConfig, OpenerConfig, Preset, ReachConfig, RemoteAgent, Repeat, ResolvedLoadout,
    RouteConfig, SYSTEM_ROUTE, ScheduleConfig, SdkTable, SecretConfig, SessionsConfig, StoreConfig,
    UnknownLoadout, UnknownPreset, UsageConfig, WarmConfig, WorktreeConfig,
};
pub use types::{
    DEFAULT_EXEC_SECONDS, DEFAULT_HOOK_HANDLERS, DEFAULT_HOOK_READ_MS, DEFAULT_HOOK_SECONDS,
    DEFAULT_MAX_PREPARED, DEFAULT_MAX_TOOL_SESSIONS, DEFAULT_OUTPUT_BYTES,
    DEFAULT_PREPARED_SECONDS, DEFAULT_SCROLLBACK_BYTES, DEFAULT_TELEMETRY_BATCH_SECONDS,
    DEFAULT_TELEMETRY_QUEUE, DEFAULT_TELEMETRY_STOP_WAIT_SECONDS, EnvironmentConfig, HostEnv,
    TELEMETRY_SAMPLE_ALL, TelemetryConfig, TelemetryExporterConfig,
};

struct TopLevel {
    network: NetworkRoutes,
    secrets: Option<serde_json::Value>,
    limit_phrases: Option<Vec<String>>,
    warn_permille: u32,
    protected_paths: Option<Vec<String>>,
    approvers: crate::approve::Approvers,
    keep_awake: bool,
    local_agents: Vec<Entry>,
    remote_agents: Vec<RemoteAgent>,
    local_profiles: LocalProfiles,
    skill_pins: BTreeMap<String, String>,
    options: BTreeMap<String, coqui_aos::Document>,
    kb_choice: BTreeMap<String, bool>,
}

struct Subsystems {
    store: StoreConfig,
    content: ContentConfig,
    kb: KbConfig,
    mcp_list: McpListConfig,
    services: IndexMap<String, String>,
    delegate: DelegateConfig,
    control: Option<ControlConfig>,
    native: NativeConfig,
    history: HistoryConfig,
    worktrees: WorktreeConfig,
    usage: UsageConfig,
    warm: WarmConfig,
    sessions: SessionsConfig,
    reach: ReachConfig,
    web: Option<WebConfig>,
}

impl Config {
    pub(crate) fn checked_origin(
        &self,
        origin: Option<&Origin>,
    ) -> Option<crate::generation::Checked> {
        origin.map(|origin| crate::generation::Checked::configured(origin, &self.extensions))
    }

    /// Reads the one file `path`, in the format its name or first line gives. Relative `library` and `source` paths are
    /// taken from the file's directory, where a provider runs.
    ///
    /// # Errors
    ///
    /// [`ConfigError::Read`] when the file cannot be read, and as [`Config::from_str_in`].
    pub fn load(path: &Path) -> Result<Self, ConfigError> {
        Self::load_layers(&Layers::only(path))
    }

    /// Reads canoa.cfg's layers, the highest winning key by key (see [`merge_into`]); a layer that does not exist is
    /// skipped. Relative `library` and `source` paths are taken from the directory of [`Layers::own`]. The files are read
    /// through the host's own configuration store ([`Config::from_store`]).
    ///
    /// # Errors
    ///
    /// [`ConfigError::Read`] for the person's own file when no layer exists, [`ConfigError::Parse`] naming the file of a
    /// layer that is malformed, and as [`Config::from_str_in`].
    pub fn load_layers(layers: &Layers) -> Result<Self, ConfigError> {
        crate::contributions::note_layers(layers);
        let store = crate::config_store::FileStore::of(layers);
        if !store.any_present() {
            return Err(ConfigError::Read {
                path: layers.own.clone(),
                source: std::io::Error::from(std::io::ErrorKind::NotFound),
            });
        }
        let files = Self::from_store(&store)?;
        // What the loaded libraries contribute joins below and above the files. The files are read first, so a contribution that
        // is refused leaves what the person wrote readable.
        let collected = crate::contributions::ensure(&files);
        if collected
            .layers(canoa::config_store::LayerRole::Defaults)
            .is_empty()
            && collected
                .layers(canoa::config_store::LayerRole::Enforced)
                .is_empty()
        {
            return Ok(files);
        }
        match Self::from_store(&crate::config_store::LayeredStore::new(store, collected)) {
            Ok(mut layered) => {
                // The libraries are the files' (a contribution names none), already opened for the contributions.
                layered.providers = files.providers.shared_with();
                Ok(layered)
            }
            Err(error) => {
                tracing::warn!("what extensions contribute is left out: {error}");
                Ok(files)
            }
        }
    }

    /// Reads the configuration a [`canoa::config_store::ConfigStore`] holds: each layer on its own first, so that a refusal
    /// names it, and the layers merged by [`merge_into`] after, lowest first. Relative `library` and `source` paths are taken
    /// from the store's `base_dir`.
    ///
    /// # Errors
    ///
    /// [`ConfigError::Parse`] when the store cannot be read or a layer is not of the expected shape, and as
    /// [`Config::from_str_in`].
    pub fn from_store(store: &dyn canoa::config_store::ConfigStore) -> Result<Self, ConfigError> {
        Self::read_store(store).map(|(config, _)| config)
    }

    /// [`Config::from_store`] with the revision of what was read.
    pub(crate) fn read_store(
        store: &dyn canoa::config_store::ConfigStore,
    ) -> Result<(Self, String), ConfigError> {
        let unread = |error: coqui_acp_api::guatiao::library::ProviderError| ConfigError::Parse {
            file: None,
            line: None,
            column: None,
            what: error.to_string(),
        };
        let info = store.describe().map_err(unread)?;
        let snapshot = store.read(&crate::reach::host()).map_err(unread)?;
        let mut merged = Value::from(Map::new());
        let mut policy_layers: Vec<PolicyLayer> = Vec::new();
        let mut not_own = BTreeSet::new();
        for layer in &snapshot.layers {
            let mut document = unset(&layer.document)
                .filter(is_table)
                .unwrap_or_else(|| Value::from(Map::new()));
            let held = info.layers.iter().find(|each| each.id == layer.id);
            raw_of(&document).map_err(|error| {
                config_error(
                    &error,
                    held.and_then(|each| each.origin.as_deref()).map(Path::new),
                )
            })?;
            // The policy of each layer is read on its own: an install's or a system's rules are limits, not a layer to merge into.
            policy_layers.push(PolicyLayer::take(
                &mut document,
                held.map_or_else(|| CONFIG_FILE.to_owned(), |each| each.label.clone()),
                held.is_none_or(|each| {
                    each.writable || each.role == canoa::config_store::LayerRole::Defaults
                }),
            ));
            // A higher layer replaces an entry of `[overlays]` whole, so the last one to name it says whose it is.
            let persons = !matches!(layer.id.as_str(), "installed" | "system")
                && held.is_none_or(|each| each.role == canoa::config_store::LayerRole::File);
            for name in overlay_names(&document) {
                if persons {
                    not_own.remove(&name);
                } else {
                    not_own.insert(name);
                }
            }
            merge_into(&mut merged, document);
        }
        let base = info.base_dir.as_deref().map_or(Path::new(""), Path::new);
        let mut config = Self::from_value(&merged, base)?;
        config.refuse_folders(&not_own);
        config.policy = Arc::new(policy_of(&policy_layers)?);
        Ok((config, snapshot.revision))
    }

    /// Marks the folders of `names` as not taken: only the person's own files may name an overlay by folder.
    fn refuse_folders(&mut self, names: &BTreeSet<String>) {
        static REASON: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
            format!(
                "only your own {CONFIG_FILE} may name an overlay by folder, not the installed copy, the system's file or an extension"
            )
        });
        let folders = core::iter::once(&mut self.local_profiles.overlay_folders).chain(
            self.profiles
                .values_mut()
                .map(|profile| &mut profile.overlay_folders),
        );
        for folders in folders {
            for (name, folder) in folders.iter_mut() {
                if names.contains(name) {
                    folder.refused = Some(&REASON);
                }
            }
        }
    }

    /// The policy in force for canoa.cfg's `layers`, and nothing else of the configuration read: what a command that does not load
    /// the host's configuration (`canoa pair`) judges by.
    ///
    /// # Errors
    ///
    /// As [`Config::from_store`] for a layer that cannot be read, and the reason a `[policies]` table cannot be used.
    pub fn policy_of_layers(layers: &Layers) -> Result<canoa::policy::Policy, ConfigError> {
        let store = crate::config_store::FileStore::of(layers);
        let unread = |error: coqui_acp_api::guatiao::library::ProviderError| ConfigError::Parse {
            file: None,
            line: None,
            column: None,
            what: error.to_string(),
        };
        let info = canoa::config_store::ConfigStore::describe(&store).map_err(unread)?;
        let snapshot = canoa::config_store::ConfigStore::read(&store, &crate::reach::host())
            .map_err(unread)?;
        let mut taken = Vec::new();
        for layer in &snapshot.layers {
            let mut document = unset(&layer.document)
                .filter(is_table)
                .unwrap_or_else(|| Value::from(Map::new()));
            let held = info.layers.iter().find(|each| each.id == layer.id);
            taken.push(PolicyLayer::take(
                &mut document,
                held.map_or_else(|| CONFIG_FILE.to_owned(), |each| each.label.clone()),
                held.is_none_or(|each| {
                    each.writable || each.role == canoa::config_store::LayerRole::Defaults
                }),
            ));
        }
        policy_of(&taken)
    }

    /// Parses canoa.cfg's text, in TOML, or in YAML or JSON when its first line says `#!yaml` or `#!json`, with relative
    /// `library` and `source` paths taken from `base`, where a provider runs. Touches no file.
    ///
    /// # Errors
    ///
    /// [`ConfigError::Parse`] for text that is not of this shape, naming the key or giving the position, never a value;
    /// [`ConfigError::Invalid`] for a setting the host refuses.
    pub fn from_str_in(text: &str, base: &Path) -> Result<Self, ConfigError> {
        Self::from_str_named(text, CONFIG_FILE, base)
    }

    /// Whether `task`, a JSON object, is a `[schedules.ID]` table this host reads; the refusal is in the reader's words.
    pub(crate) fn check_schedule(id: &str, task: &serde_json::Value) -> Result<(), String> {
        let value = guatiao_serde::from_serde(task.clone()).map_err(|error| error.to_string())?;
        let raw = <raw::RawSchedule as coqui_acp_api::guatiao::FromValue>::from_value(&value)
            .map_err(|error| error.to_string())?;
        let mut tasks = IndexMap::new();
        tasks.insert(id.to_owned(), raw);
        schedules_of(&tasks)
            .map(|_| ())
            .map_err(|error| error.to_string())
    }

    /// As [`Config::from_str_in`] for text that is a file called `name`, whose extension (`.yaml`, `.json`, `.toml`) fixes
    /// its format; `.cfg` leaves it to the first line.
    pub(crate) fn from_str_named(text: &str, name: &str, base: &Path) -> Result<Self, ConfigError> {
        let value =
            read_value(text.as_bytes(), Some(name)).map_err(|error| config_error(&error, None))?;
        Self::from_value(&value, base)
    }

    /// The configuration a document holds, as [`crate::format::read`] gives it or [`merge_into`] merges it.
    fn from_value(value: &Value, base: &Path) -> Result<Self, ConfigError> {
        let raw = raw_of(value).map_err(|error| config_error(&error, None))?;
        let own = PolicyLayer::of(value, CONFIG_FILE.to_owned(), true);
        Self::from_raw(raw, base, &own)
    }

    fn from_raw(mut raw: RawFile, base: &Path, own: &PolicyLayer) -> Result<Self, ConfigError> {
        let assist = assist_of(
            &raw.assist,
            &raw.sdk,
            &raw.assist_harness,
            raw.assist_pool.as_ref(),
        )?;
        let notifications = notifications::notifications_of(raw.notifications.take(), base)?;
        approvers_notifiers_exist(raw.permissions.as_ref(), &notifications)?;
        let schedules = schedules_of(&raw.schedules)?;
        let ext = ext_of(core::mem::take(&mut raw.ext).into_inner())?;
        let (env, service_providers, secrets_shared) = match raw.host.as_mut() {
            Some(host) => (
                host_env_of(core::mem::take(&mut host.env).into_inner(), base)?,
                service_providers_of(core::mem::take(&mut host.service_providers).into_inner())?,
                raw::secrets_shared_of(core::mem::take(&mut host.secrets).into_inner())?,
            ),
            None => (IndexMap::new(), IndexMap::new(), IndexMap::new()),
        };
        let policy = policy_of(core::slice::from_ref(own))?;
        let mut config = Self::from_raw_tables(raw, base)?;
        config.policy = Arc::new(policy);
        config.ext = ext;
        config.env = env;
        config.service_providers = service_providers;
        config.secrets_shared = secrets_shared;
        config.assist = assist;
        config.notifications = notifications;
        config.schedules = schedules;
        Ok(config)
    }

    fn from_raw_tables(mut raw: RawFile, base: &Path) -> Result<Self, ConfigError> {
        let top = resolve_top_level(&mut raw, base)?;
        let Some(mut host) = raw.host.take() else {
            return Ok(Self {
                usage: UsageConfig {
                    warn_permille: top.warn_permille,
                    ..UsageConfig::default()
                },
                limit_phrases: top.limit_phrases,
                protected_paths: top.protected_paths,
                keep_awake: top.keep_awake,
                local_agents: top.local_agents,
                remote_agents: top.remote_agents,
                local_profiles: top.local_profiles,
                skill_pins: top.skill_pins,
                secrets: top.secrets,
                network: top.network,
                ..Self::default()
            });
        };
        if host.network.is_some() {
            return Err(ConfigError::Invalid {
                entry: None,
                what: "[host.network] is now [network]: the proxy and certificate keys belong to a route in [network.routes.NAME], whose provider is manual, pac, system or direct, and `route` names the host's; `endpoints` and `proxy_idle_seconds` (now `idle_seconds`) move to [network]".to_owned(),
            });
        }
        let directory = directory_of(base);
        let profiles = build_host_profiles(&mut host, &directory, &top)?;
        let (accounts, pools) = build_accounts_and_pools(
            core::mem::take(&mut host.accounts).into_inner(),
            core::mem::take(&mut host.pools).into_inner(),
        )?;
        let roles = build_roles(
            core::mem::take(&mut host.roles).into_inner(),
            &accounts,
            &pools,
            &profiles,
        )?;
        let (entries, extensions) = build_entries_and_extensions(
            &mut host,
            base,
            &directory,
            &profiles,
            &accounts,
            &pools,
            &top.remote_agents,
        )?;
        let mut environments = IndexMap::new();
        for (name, raw) in core::mem::take(&mut host.environments) {
            let environment = environment_of(&name, raw, base, &directory)?;
            environments.insert(name, environment);
        }
        for served in &entries {
            let Some(environment) = &served.environment else {
                continue;
            };
            if environment != crate::environments::HERE && !environments.contains_key(environment) {
                return Err(invalid(
                    &served.name,
                    "environment names an environment [host.environments] does not hold, and is not here",
                ));
            }
            if served.shared {
                return Err(invalid(
                    &served.name,
                    "environment goes with shared = false: a shared session's agent runs on this computer",
                ));
            }
        }
        let telemetry = telemetry_of(host.telemetry.take(), base, &directory)?;
        let openers = raw::openers_of(host.openers.take())?;
        let max_message_bytes = host.max_message_bytes.unwrap_or(DEFAULT_MAX_MESSAGE_BYTES);
        if max_message_bytes == 0 {
            return Err(ConfigError::Invalid {
                entry: None,
                what: "host: max_message_bytes must be at least 1".to_owned(),
            });
        }
        let daemon_wait_seconds = host
            .daemon_wait_seconds
            .unwrap_or(DEFAULT_DAEMON_WAIT_SECONDS);
        let link_idle_seconds = host.link_idle_seconds.unwrap_or(DEFAULT_LINK_IDLE_SECONDS);
        let disabled = core::mem::take(&mut host.disabled);
        let account_providers = core::mem::take(&mut host.account_providers)
            .into_inner()
            .into_iter()
            .map(|(id, raw)| (id, Settings::new(raw.settings.unwrap_or_default())))
            .collect();
        let assistant = assistant::assistant_of(
            host.assistant.take(),
            &entries,
            &roles,
            &top.local_profiles.presets,
        )?;
        let sub = build_subsystems(&mut host, &directory, &entries, top.warn_permille)?;
        let (allow_extensions, any) = profiles::overlay_allowances(&host.allow_extensions)
            .map_err(|what| invalid("host", &format!("allow_extensions{what}")))?;
        if let Some(name) = any.first() {
            return Err(invalid(
                "host",
                &format!("allow_extensions.{name} is not sha256: and 64 hex digits"),
            ));
        }
        let overlay_python = match host.overlay_python {
            Some(raw) => origin_of(
                "host.overlay_python",
                base,
                &directory,
                OriginKeys {
                    library: None,
                    source: Some(&raw.source),
                    source_settings: raw.source_settings,
                    import_search: raw.import_search.as_deref(),
                },
            )?,
            None => None,
        };
        Ok(Self {
            origins: host.origins,
            entries,
            profiles,
            web: sub.web,
            limit_phrases: top.limit_phrases,
            protected_paths: top.protected_paths,
            accounts,
            pools,
            roles,
            secrets: top.secrets,
            shell: host.shell,
            openers,
            max_message_bytes,
            daemon_wait_seconds,
            link_idle_seconds,
            environments,
            telemetry,
            keep_awake: top.keep_awake,
            local_agents: top.local_agents,
            remote_agents: top.remote_agents,
            local_profiles: top.local_profiles,
            control: sub.control,
            native: sub.native,
            history: sub.history,
            worktrees: sub.worktrees,
            usage: sub.usage,
            warm: sub.warm,
            sessions: sub.sessions,
            assistant,
            reach: sub.reach,
            store: sub.store,
            content: sub.content,
            disabled: crate::disabled::Disabled::new(disabled),
            network: top.network,
            kb: sub.kb,
            assist: AssistConfig::default(),
            notifications: NotificationsConfig::default(),
            schedules: IndexMap::new(),
            mcp_list: sub.mcp_list,
            services: sub.services,
            delegate: sub.delegate,
            skill_pins: top.skill_pins,
            extensions,
            allow_extensions,
            overlay_python,
            ext: IndexMap::new(),
            env: IndexMap::new(),
            service_providers: IndexMap::new(),
            account_providers,
            secrets_shared: IndexMap::new(),
            policy: Arc::new(canoa::policy::Policy::shipped()),
            makers: crate::makers::Cell::default(),
            providers: crate::control::providers::Cell::default(),
        })
    }

    /// The entry called `name`.
    #[must_use]
    pub fn entry(&self, name: &str) -> Option<&Entry> {
        self.entries.iter().find(|entry| entry.name == name)
    }

    /// What `canoa check` says of a role's member whose `agent` no entry of this configuration is called: the role, the member's
    /// place in `members` and the entry nearest to it by name, never the text written. It is a note and not a refusal: the file is
    /// read layer by layer, an extension's defaults or a layer read later may supply the entry, and `roles/list` says "no agent
    /// called ..." for a member that is still without one when the role is used.
    #[must_use]
    pub fn role_agent_notes(&self) -> Vec<String> {
        let mut notes = Vec::new();
        for (role, config) in &self.roles {
            for (index, member) in config.members.iter().enumerate() {
                if self.entry(&member.agent).is_some() {
                    continue;
                }
                let near = crate::closest::nearest_of(
                    &member.agent,
                    self.entries.iter().map(|entry| entry.name.as_str()),
                );
                notes.push(match near {
                    Some(near) => format!(
                        "[host.roles.{role}] members[{index}] names an agent no entry is called; did you mean `{near}`?"
                    ),
                    None => format!(
                        "[host.roles.{role}] members[{index}] names an agent no entry is called"
                    ),
                });
            }
        }
        notes
    }
}

/// Whether `document` is a layer of canoa.cfg this host reads, in the reader's words when it is not.
///
/// # Errors
///
/// Why the document is not one.
pub(crate) fn check_layer_document(document: &Value) -> Result<(), String> {
    raw_of(document)
        .map(|_| ())
        .map_err(|error| config_error(&error, None).to_string())
}

/// `[ext.ID]`: each id is an extension id (the key its `extension_contribution` provider names) and each value is a table.
fn ext_of(
    tables: IndexMap<String, Value>,
) -> Result<IndexMap<String, serde_json::Value>, ConfigError> {
    let mut out = IndexMap::new();
    for (id, table) in tables {
        let ok = !id.is_empty()
            && id.len() <= canoa::contribution::MAX_ID
            && id
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_');
        let table = profiles::as_table(&table)
            .and_then(|table| {
                guatiao_serde::adapt::from_value::<serde_json::Value>(&Value::from(table.clone()))
                    .ok()
            })
            .filter(|_| ok);
        let Some(table) = table else {
            return Err(ConfigError::Invalid {
                entry: None,
                what: format!(
                    "[ext.{id}] the id is 1 to {} lower-case letters, digits and _, and holds a table",
                    canoa::contribution::MAX_ID
                ),
            });
        };
        out.insert(id, table);
    }
    Ok(out)
}

/// `[host.env.NAME]`: one of `value`, `from_env`, `from_file`, `remove = true`, or `prepend` and `append`.
fn host_env_of(
    tables: IndexMap<String, raw::RawHostEnv>,
    base: &Path,
) -> Result<IndexMap<String, HostEnv>, ConfigError> {
    let directory = directory_of(base);
    let mut out = IndexMap::new();
    for (name, raw) in tables {
        let refuse = |what: &str| ConfigError::Invalid {
            entry: None,
            what: format!("[host.env.{name}] {what}"),
        };
        if name.is_empty() || name.contains(['=', '\0']) || name.chars().any(char::is_whitespace) {
            return Err(refuse("the name is not a variable name"));
        }
        let remove = raw.remove == Some(true);
        let whole = [
            raw.value.is_some(),
            raw.from_env.is_some(),
            raw.from_file.is_some(),
            remove,
        ]
        .into_iter()
        .filter(|set| *set)
        .count();
        let lists = raw.prepend.is_some() || raw.append.is_some();
        if whole + usize::from(lists) != 1 {
            return Err(refuse(
                "takes exactly one of value, from_env, from_file, remove = true, or prepend and append",
            ));
        }
        let from_file = raw.from_file.map(|file| {
            let file = Path::new(&file);
            if file.is_absolute() {
                file.to_owned()
            } else {
                directory.join(file)
            }
            .display()
            .to_string()
        });
        out.insert(
            name,
            HostEnv {
                value: raw.value,
                from_env: raw.from_env,
                from_file,
                remove,
                prepend: raw.prepend,
                append: raw.append,
            },
        );
    }
    Ok(out)
}

/// `[host.service_providers]`: a service name and the id of the provider that answers it.
fn service_providers_of(
    names: IndexMap<String, String>,
) -> Result<IndexMap<String, String>, ConfigError> {
    for (name, provider) in &names {
        if provider.is_empty() || name.is_empty() {
            return Err(ConfigError::Invalid {
                entry: None,
                what: format!("[host.service_providers] {name} names no provider"),
            });
        }
    }
    Ok(names)
}

/// The names a document's `[overlays]` holds.
fn overlay_names(document: &Value) -> Vec<String> {
    profiles::as_table(document)
        .and_then(|root| profiles::as_table(root.get("overlays")?))
        .map(|overlays| {
            overlays
                .iter()
                .map(|entry| entry.key().to_owned())
                .collect()
        })
        .unwrap_or_default()
}

/// `[project_trust]`: a directory and the SHA-256 of its project profile as the person trusted it, in hex.
fn project_trust_ok(trust: &IndexMap<String, String>) -> Result<(), ConfigError> {
    for (directory, digest) in trust {
        if digest.len() != 64 || !digest.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(ConfigError::Invalid {
                entry: None,
                what: format!("[project_trust] {directory:?} is the SHA-256 of a profile, in hex"),
            });
        }
    }
    Ok(())
}

fn resolve_top_level(raw: &mut RawFile, base: &Path) -> Result<TopLevel, ConfigError> {
    let secrets = raw.secrets.take().and_then(|table| {
        guatiao_serde::adapt::from_value::<serde_json::Value>(&Value::from(table)).ok()
    });
    let mut network = raw
        .network
        .take()
        .map(network_of)
        .transpose()?
        .unwrap_or_default();
    network.base_dir = Some(directory_of(base).to_string_lossy().into_owned());
    let (limit_phrases, warn_permille) = match raw.usage.take() {
        None => (None, DEFAULT_WARN_PERMILLE),
        Some(usage) => {
            let warn = usage.warn_permille.unwrap_or(DEFAULT_WARN_PERMILLE);
            if warn > 1000 {
                return Err(ConfigError::Invalid {
                    entry: None,
                    what: "[usage] warn_permille is a whole number from 0 to 1000".to_owned(),
                });
            }
            (usage.limit_phrases, warn)
        }
    };
    let keep_awake = raw
        .settings
        .take()
        .and_then(|settings| settings.power)
        .and_then(|power| power.keep_awake)
        .unwrap_or(false);
    let permissions = raw.permissions.take();
    let approvers = approvers_of(
        permissions
            .as_ref()
            .and_then(|each| each.approvers.as_ref())
            .map(|named| &**named),
    )?;
    let protected_paths = permissions
        .and_then(|permissions| permissions.protected)
        .map(RawLines::lines);
    let local_agents = local_agents_of(&raw.agents)?;
    let remote_agents = remote_agents_of(&raw.agents, &local_agents)?;
    let mut local_profiles =
        local_profiles_of(raw.profile.take(), &raw.overlays, &raw.agents, base)?;
    if limit_phrases
        .iter()
        .flatten()
        .any(|phrase| phrase.trim().is_empty())
    {
        return Err(ConfigError::Invalid {
            entry: None,
            what:
                "[usage] limit_phrases holds an empty phrase, which would match every failed turn"
                    .to_owned(),
        });
    }
    project_trust_ok(&raw.project_trust)?;
    let skill_pins = skill_pins_of(&raw.skill_pins)?;
    local_profiles.skill_pins.clone_from(&skill_pins);
    let options = overlay_options_of(&raw.overlays)?;
    local_profiles.options.clone_from(&options);
    let kb_choice = overlay_kb_of(&raw.overlays)?;
    local_profiles.kb_choice.clone_from(&kb_choice);
    local_profiles.loadouts = loadouts_of(&raw.loadouts)?;
    local_profiles.presets = presets_of(&raw.profiles)?;
    local_profiles.default_loadout =
        default_loadout_of(raw.defaults.as_ref(), &local_profiles.loadouts)?;
    local_profiles.client_loadouts = client_loadouts_of(raw.defaults.as_ref())?;
    local_profiles.protected.clone_from(&protected_paths);
    local_profiles.approvers.clone_from(&approvers);
    for (label, agent) in &local_profiles.agents {
        any_hooks_are_folders(
            &format!("agents.{label}.hooks"),
            &agent.any_hooks,
            &local_profiles.overlay_folders,
        )?;
    }
    Ok(TopLevel {
        network,
        secrets,
        limit_phrases,
        warn_permille,
        protected_paths,
        approvers,
        keep_awake,
        local_agents,
        remote_agents,
        local_profiles,
        skill_pins,
        options,
        kb_choice,
    })
}

fn build_host_profiles(
    host: &mut RawHost,
    directory: &Path,
    top: &TopLevel,
) -> Result<IndexMap<String, HostProfile>, ConfigError> {
    for origin in &host.origins {
        if origin.is_empty() || origin.chars().any(|c| c.is_control() || c.is_whitespace()) {
            return Err(ConfigError::Invalid {
                entry: None,
                what: "an origin is empty or holds spaces or control characters".to_owned(),
            });
        }
    }
    if host
        .shell
        .as_deref()
        .is_some_and(|shell| shell.is_empty() || shell.chars().any(char::is_control))
    {
        return Err(ConfigError::Invalid {
            entry: None,
            what: "shell is the name or path of a program".to_owned(),
        });
    }
    let mut profiles = IndexMap::new();
    for (name, table) in core::mem::take(&mut host.profiles) {
        let mut profile = profile_of(&name, &table, directory)?;
        profile
            .overlay_folders
            .clone_from(&top.local_profiles.overlay_folders);
        any_hooks_are_folders(
            &format!("host.profiles.{name}.allow_hooks"),
            &profile.allow_any_hooks,
            &profile.overlay_folders,
        )?;
        profile.skill_pins.clone_from(&top.skill_pins);
        profile.options.clone_from(&top.options);
        profile.kb_choice.clone_from(&top.kb_choice);
        profile.protected.clone_from(&top.protected_paths);
        profile.approvers.clone_from(&top.approvers);
        profiles.insert(name, profile);
    }
    Ok(profiles)
}

type AccountsAndPools = (
    IndexMap<String, AccountConfig>,
    IndexMap<String, PoolConfig>,
);

fn build_accounts_and_pools(
    raw_accounts: IndexMap<String, RawAccount>,
    raw_pools: IndexMap<String, RawPool>,
) -> Result<AccountsAndPools, ConfigError> {
    let mut accounts = IndexMap::new();
    for (name, raw) in raw_accounts {
        if name == coqui_acp_api::LOCAL_ACCOUNT {
            return Err(ConfigError::Invalid {
                entry: None,
                what: format!(
                    "account {name}: that name is taken by the automatic account every harness that has a login of its own offers"
                ),
            });
        }
        if coqui_acp_pool::accounts::automatic_standard(&name).is_some() {
            return Err(ConfigError::Invalid {
                entry: None,
                what: format!(
                    "account {name}: that name is taken by the pool the host makes of every account that provides that standard"
                ),
            });
        }
        let account = account_of(&name, raw)?;
        if accounts
            .values()
            .any(|other: &AccountConfig| other.id == account.id)
        {
            return Err(ConfigError::Invalid {
                entry: None,
                what: format!("account {name}: its id is another account's"),
            });
        }
        accounts.insert(name, account);
    }
    let mut pools = IndexMap::new();
    for (name, raw) in raw_pools {
        let pool = pool_of(&name, raw, &accounts)?;
        pools.insert(name, pool);
    }
    Ok((accounts, pools))
}

/// Every `[host.roles.NAME]`, checked against what the file holds: the accounts, pools and profiles a member names. Whether an agent
/// is installed, or an account signed in, is for the host to say when it asks (`roles/list`), not for the file to refuse.
fn build_roles(
    raw_roles: IndexMap<String, RawRole>,
    accounts: &IndexMap<String, AccountConfig>,
    pools: &IndexMap<String, PoolConfig>,
    profiles: &IndexMap<String, HostProfile>,
) -> Result<IndexMap<String, RoleConfig>, ConfigError> {
    let mut roles = IndexMap::new();
    for (name, raw) in raw_roles {
        let role = role_of(&name, raw, (accounts, pools, profiles))?;
        roles.insert(name, role);
    }
    Ok(roles)
}

fn build_entries_and_extensions(
    host: &mut RawHost,
    base: &Path,
    directory: &Path,
    profiles: &IndexMap<String, HostProfile>,
    accounts: &IndexMap<String, AccountConfig>,
    pools: &IndexMap<String, PoolConfig>,
    remote_agents: &[RemoteAgent],
) -> Result<(Vec<Entry>, Vec<Extension>), ConfigError> {
    let mut extensions = Vec::new();
    for (name, extension) in core::mem::take(&mut host.extensions) {
        extensions.push(build_extension(name, extension, base, directory)?);
    }
    let mut entries = Vec::new();
    for (name, agent) in core::mem::take(&mut host.agents) {
        entries.push(build_agent_entry(
            name,
            agent,
            base,
            directory,
            profiles,
            accounts,
            pools,
            &extensions,
        )?);
    }
    for (name, provider) in core::mem::take(&mut host.providers) {
        entries.push(build_provider_entry(name, provider, base, directory)?);
    }
    for (name, table) in core::mem::take(&mut host.tools) {
        check_name(&name)?;
        let (common, spec) = tool_of(&name, base, directory, table)?;
        entries.push(entry(name, EntryKind::Tool { spec }, common)?);
    }
    check_unique(&entries)?;
    if let Some(remote) = remote_agents
        .iter()
        .find(|remote| entries.iter().any(|entry| entry.name == remote.name))
    {
        return Err(invalid(
            &remote.name,
            "an entry and an agent on another machine share this name",
        ));
    }
    Ok((entries, extensions))
}

/// One `[host.environments.NAME]`. Errors name a key, never a value: a setting may be a credential.
fn environment_of(
    name: &str,
    raw: RawEnvironment,
    base: &Path,
    directory: &Path,
) -> Result<EnvironmentConfig, ConfigError> {
    check_label(name)?;
    let refused = |what: String| ConfigError::Invalid {
        entry: None,
        what: format!("environment {name}: {what}"),
    };
    if name == crate::environments::HERE {
        return Err(refused(
            "that name is taken by this computer, which every host has".to_owned(),
        ));
    }
    let Some(kind) = raw.kind.filter(|kind| !kind.is_empty()) else {
        return Err(refused("kind is missing or empty".to_owned()));
    };
    let origin = origin_of(
        name,
        base,
        directory,
        OriginKeys {
            library: raw.library.as_deref(),
            source: raw.source.as_deref(),
            source_settings: raw.source_settings,
            import_search: raw.import_search.as_deref(),
        },
    )?;
    let settings = Settings::new(raw.settings);
    Ok(EnvironmentConfig {
        kind,
        origin,
        settings,
        exec_seconds: raw.exec_seconds,
        output_bytes: raw.output_bytes,
        scrollback_bytes: raw.scrollback_bytes,
        max_tool_sessions: raw.max_tool_sessions,
        max_prepared: raw.max_prepared,
        prepared_seconds: raw.prepared_seconds,
        hook_read_ms: raw.hook_read_ms,
        hook_handlers: raw.hook_handlers,
        hook_seconds: raw.hook_seconds,
    })
}

/// The names an exporter may have: 1 to 32 lower-case letters, digits, hyphens and underscores.
fn telemetry_name_ok(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 32
        && name.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
}

/// `[host.telemetry]`. Errors name a key, never a value: an exporter's settings may hold a credential.
fn telemetry_of(
    raw: Option<RawTelemetry>,
    base: &Path,
    directory: &Path,
) -> Result<TelemetryConfig, ConfigError> {
    let Some(raw) = raw else {
        return Ok(TelemetryConfig::default());
    };
    let refused = |what: String| ConfigError::Invalid {
        entry: None,
        what: format!("telemetry: {what}"),
    };
    let defaults = TelemetryConfig::default();
    let record = match raw.record {
        None => defaults.record,
        Some(groups) => {
            let mut kept: Vec<String> = Vec::new();
            for group in groups {
                if !matches!(group.as_str(), "spans" | "metrics" | "logs") {
                    return Err(refused(
                        "record names a group that is not spans, metrics or logs".to_owned(),
                    ));
                }
                if !kept.contains(&group) {
                    kept.push(group);
                }
            }
            kept
        }
    };
    let mut exporters = IndexMap::new();
    for (name, each) in raw.exporters {
        if !telemetry_name_ok(&name) {
            return Err(refused(
                "an exporter's name is 1 to 32 lower-case letters, digits, - and _".to_owned(),
            ));
        }
        let exporter_refused = |what: &str| refused(format!("exporter {name}: {what}"));
        let Some(provider) = each.provider.filter(|provider| !provider.is_empty()) else {
            return Err(exporter_refused("provider is missing or empty"));
        };
        let origin = origin_of(
            &name,
            base,
            directory,
            OriginKeys {
                library: each.library.as_deref(),
                source: each.source.as_deref(),
                source_settings: each.source_settings,
                import_search: each.import_search.as_deref(),
            },
        )?;
        let settings = Settings::new(each.settings.unwrap_or_default());
        let queue = match each.queue {
            None => DEFAULT_TELEMETRY_QUEUE,
            Some(0) => return Err(exporter_refused("queue must be at least 1")),
            Some(queue) => usize::try_from(queue).unwrap_or(usize::MAX),
        };
        let batch_seconds = match each.batch_seconds {
            None => DEFAULT_TELEMETRY_BATCH_SECONDS,
            Some(0) => return Err(exporter_refused("batch_seconds must be at least 1")),
            Some(seconds) => seconds,
        };
        let sample = match each.sample {
            None => TELEMETRY_SAMPLE_ALL,
            Some(fraction) if (0.0..=1.0).contains(&fraction) => {
                #[allow(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "a fraction between 0 and 1, scaled to millionths"
                )]
                let millionths = (fraction * f64::from(TELEMETRY_SAMPLE_ALL)).round() as u32;
                millionths
            }
            Some(_) => return Err(exporter_refused("sample is a fraction from 0 to 1")),
        };
        exporters.insert(
            name,
            TelemetryExporterConfig {
                provider,
                origin,
                settings,
                queue,
                batch_seconds,
                sample,
            },
        );
    }
    Ok(TelemetryConfig {
        enabled: raw.enabled.unwrap_or(false),
        acknowledged: raw.acknowledged.unwrap_or_default(),
        record,
        stop_wait_seconds: raw
            .stop_wait_seconds
            .unwrap_or(DEFAULT_TELEMETRY_STOP_WAIT_SECONDS),
        exporters,
    })
}

#[allow(clippy::too_many_arguments)]
fn build_agent_entry(
    name: String,
    agent: RawAgent,
    base: &Path,
    directory: &Path,
    profiles: &IndexMap<String, HostProfile>,
    accounts: &IndexMap<String, AccountConfig>,
    pools: &IndexMap<String, PoolConfig>,
    extensions: &[Extension],
) -> Result<Entry, ConfigError> {
    check_name(&name)?;
    let offered = agent.profiles.unwrap_or_default();
    if let Some(title) = &agent.title {
        check_title(&name, title)?;
    }
    let title = agent.title;
    let shared = agent.shared.unwrap_or(false);
    if !shared && agent.shared_idle_seconds.is_some() {
        return Err(invalid(
            &name,
            "shared_idle_seconds goes with shared = true",
        ));
    }
    if !shared && agent.shared_permission_window_seconds.is_some() {
        return Err(invalid(
            &name,
            "shared_permission_window_seconds goes with shared = true",
        ));
    }
    for (set, key) in [
        (agent.shared_keep_log.is_some(), "shared_keep_log"),
        (agent.shared_log_entries.is_some(), "shared_log_entries"),
        (agent.shared_log_bytes.is_some(), "shared_log_bytes"),
    ] {
        if set && !shared {
            return Err(invalid(&name, &format!("{key} goes with shared = true")));
        }
    }
    let shared_keep_log = agent.shared_keep_log.unwrap_or(true);
    let (shared_log_entries, shared_log_bytes) = (agent.shared_log_entries, agent.shared_log_bytes);
    let shared_permission_window = agent
        .shared_permission_window_seconds
        .filter(|seconds| *seconds > 0)
        .map(core::time::Duration::from_secs);
    let shared_idle = match agent.shared_idle_seconds {
        _ if !shared => None,
        Some(0) => None,
        Some(seconds) => Some(core::time::Duration::from_secs(seconds)),
        None => Some(core::time::Duration::from_secs(DEFAULT_SHARED_IDLE_SECONDS)),
    };
    for (index, profile) in offered.iter().enumerate() {
        if !profiles.contains_key(profile) {
            return Err(invalid(
                &name,
                "profiles names a profile [host.profiles] does not hold",
            ));
        }
        if offered[..index].contains(profile) {
            return Err(invalid(&name, "profiles names a profile twice"));
        }
    }
    let offered_accounts = agent.accounts.unwrap_or_default();
    for (index, account) in offered_accounts.iter().enumerate() {
        if account != coqui_acp_api::LOCAL_ACCOUNT
            && !accounts.contains_key(account)
            && !pools.contains_key(account)
            && coqui_acp_pool::accounts::automatic_standard(account).is_none()
        {
            return Err(invalid(
                &name,
                "accounts names an account [host.accounts] does not hold, or a pool [host.pools] does not hold",
            ));
        }
        if offered_accounts[..index].contains(account) {
            return Err(invalid(&name, "accounts names an account twice"));
        }
    }
    let common = RawCommon {
        listen: agent.listen,
        transport: transport_of(
            &name,
            base,
            directory,
            TransportKeys {
                id: agent.transport,
                library: agent.transport_library,
                source: agent.transport_source,
                source_settings: agent.transport_source_settings,
                import_search: agent.transport_import_search,
                settings: agent.transport_settings,
            },
        )?,
        working_roots: agent.working_roots,
        worktrees: agent.worktrees,
        peers: agent.peers,
        max_peers: agent.max_peers,
    };
    let asks = RawAsks {
        setting_sources: agent.setting_sources,
    };
    let cache_lifetime = agent
        .cache_lifetime
        .as_deref()
        .map(|text| {
            cache_lifetime_named(text).ok_or_else(|| {
                invalid(
                    &name,
                    &format!("cache_lifetime is one of {}", CACHE_LIFETIMES.join(", ")),
                )
            })
        })
        .transpose()?;
    let shell = agent.shell.clone();
    if shell
        .as_deref()
        .is_some_and(|shell| shell.trim().is_empty() || shell.chars().any(char::is_control))
    {
        return Err(invalid(
            &name,
            "shell is the id of a shell/list shell, or the name or path of a program",
        ));
    }
    let kind = match (agent.program, agent.harness) {
        (Some(program), None) => build_program_kind(
            &name,
            program,
            agent.args,
            (agent.usage, agent.usage_settings.map(Settings::new)),
            &asks,
            &offered_accounts,
            offered,
            &AgentForbiddenKeys {
                executable: agent.executable.is_some(),
                cache_lifetime: agent.cache_lifetime.is_some(),
                login_dir: agent.login_dir.is_some(),
                shell: agent.shell.is_some(),
                library: agent.library.is_some(),
                source: agent.source.is_some(),
                source_settings: agent.source_settings.is_some(),
                import_search: agent.import_search.is_some(),
                settings: agent.settings.is_some(),
                account_settings: agent.account_settings.is_some(),
            },
        )?,
        (None, Some(harness)) => build_harness_kind(
            &name,
            harness,
            HarnessRaw {
                usage: agent.usage,
                usage_settings: agent.usage_settings,
                args: agent.args,
                executable: agent.executable,
                shell: agent.shell,
                library: agent.library,
                source: agent.source,
                source_settings: agent.source_settings,
                import_search: agent.import_search,
                settings: agent.settings,
                account_settings: agent.account_settings,
                login_dir: agent.login_dir,
                asks: &asks,
                extensions,
                cache_lifetime,
                profiles: offered,
                accounts: offered_accounts,
            },
            base,
            directory,
        )?,
        _ => {
            return Err(invalid(
                &name,
                "an agent names a program or harness, one of the two",
            ));
        }
    };
    let mut served = entry(name, kind, common)?;
    served.title = title;
    served.shared = shared;
    served.environment = agent.environment;
    served.shared_idle = shared_idle;
    served.shared_permission_window = shared_permission_window;
    served.shared_keep_log = shared_keep_log;
    served.shared_log_entries = shared_log_entries;
    served.shared_log_bytes = shared_log_bytes;
    served.shell = shell;
    Ok(served)
}

struct AgentForbiddenKeys {
    executable: bool,
    cache_lifetime: bool,
    login_dir: bool,
    shell: bool,
    library: bool,
    source: bool,
    source_settings: bool,
    import_search: bool,
    settings: bool,
    account_settings: bool,
}

#[allow(clippy::too_many_arguments)]
fn build_program_kind(
    name: &str,
    program: String,
    args: Option<Vec<String>>,
    (usage, usage_settings): (Option<String>, Option<Settings>),
    asks: &RawAsks,
    offered_accounts: &[String],
    offered: Vec<String>,
    forbidden: &AgentForbiddenKeys,
) -> Result<EntryKind, ConfigError> {
    if program.is_empty() {
        return Err(invalid(name, "program is empty"));
    }
    if forbidden.executable {
        return Err(invalid(name, "executable goes with harness, not program"));
    }
    for (set, key) in [
        (asks.setting_sources.is_some(), "setting_sources"),
        (forbidden.cache_lifetime, "cache_lifetime"),
        (forbidden.login_dir, "login_dir"),
        (forbidden.shell, "shell"),
        (forbidden.library, "library"),
        (forbidden.source, "source"),
        (forbidden.source_settings, "source_settings"),
        (forbidden.import_search, "import_search"),
        (forbidden.settings, "settings"),
        (forbidden.account_settings, "account_settings"),
        (!offered_accounts.is_empty(), "accounts"),
    ] {
        if set {
            return Err(invalid(
                name,
                &format!("{key} goes with harness, not program"),
            ));
        }
    }
    let usage = match usage.as_deref() {
        None => None,
        Some(text) => {
            // A reader a library or source of this file offers is known only once that is loaded, which the host does
            // when it serves; here the id is held to what an id is.
            if !canoa::usage_reader::ReaderInfo::is_id(text) {
                return Err(invalid(
                    name,
                    &format!(
                        "usage names a reader by an id of letters, digits, `_` and `-` (bundled: {})",
                        crate::usage_splice::Reader::ids().join(", ")
                    ),
                ));
            }
            Some(text.to_owned())
        }
    };
    if usage_settings.is_some() && usage.is_none() {
        return Err(invalid(name, "usage_settings goes with usage"));
    }
    Ok(EntryKind::Agent {
        program: OsString::from(program),
        args: args
            .unwrap_or_default()
            .into_iter()
            .map(OsString::from)
            .collect(),
        profiles: offered,
        usage,
        usage_settings,
    })
}

struct HarnessRaw<'a> {
    usage: Option<String>,
    usage_settings: Option<Map>,
    args: Option<Vec<String>>,
    executable: Option<String>,
    shell: Option<String>,
    library: Option<String>,
    source: Option<String>,
    source_settings: Option<Map>,
    import_search: Option<String>,
    settings: Option<Map>,
    account_settings: Option<Map>,
    login_dir: Option<String>,
    asks: &'a RawAsks,
    extensions: &'a [Extension],
    cache_lifetime: Option<coqui_acp_api::CacheLifetime>,
    profiles: Vec<String>,
    accounts: Vec<String>,
}

fn build_harness_kind(
    name: &str,
    harness: String,
    raw: HarnessRaw<'_>,
    base: &Path,
    directory: &Path,
) -> Result<EntryKind, ConfigError> {
    if raw.usage.is_some() || raw.usage_settings.is_some() {
        return Err(invalid(
            name,
            "usage and usage_settings go with program, not harness",
        ));
    }
    if harness.is_empty() {
        return Err(invalid(name, "harness must not be empty"));
    }
    if raw.args.is_some() {
        return Err(invalid(name, "args go with program; a harness takes none"));
    }
    if raw.executable.as_deref() == Some("") {
        return Err(invalid(name, "executable is empty"));
    }
    let origin = origin_of(
        name,
        base,
        directory,
        OriginKeys {
            library: raw.library.as_deref(),
            source: raw.source.as_deref(),
            source_settings: raw.source_settings,
            import_search: raw.import_search.as_deref(),
        },
    )?;
    let built_in = is_built_in_harness(&harness);
    if built_in && origin.is_some() {
        return Err(invalid(
            name,
            &format!(
                "{} are built in: library and source load an outside provider under its own id",
                built_in_harnesses().collect::<Vec<_>>().join(", ")
            ),
        ));
    }
    if origin.is_none() && !built_in {
        return Err(invalid(
            name,
            &format!(
                "harness is {}, or the id of an outside provider that library or source loads",
                built_in_harnesses().collect::<Vec<_>>().join(", ")
            ),
        ));
    }
    let settings = raw.settings.map(Settings::new);
    let account_settings = raw.account_settings.map(Settings::new);
    let settings = if built_in {
        built_in_settings(name, settings, raw.executable.is_some(), directory)?
    } else {
        settings
    };
    let options = if built_in {
        harness_options(name, &harness, None, raw.asks, settings.as_ref())?
    } else {
        for (set, key) in [
            (raw.executable.is_some(), "executable"),
            (raw.shell.is_some(), "shell"),
        ] {
            if set {
                return Err(invalid(
                    name,
                    &format!(
                        "{key} goes with a built-in harness; an outside provider takes its own settings"
                    ),
                ));
            }
        }
        let checked = origin
            .as_ref()
            .filter(|_| raw.asks.setting_sources.is_some())
            .map(|origin| crate::generation::Checked::configured(origin, raw.extensions));
        harness_options(
            name,
            &harness,
            checked.as_ref(),
            raw.asks,
            settings.as_ref(),
        )?
    };
    if raw.login_dir.as_deref() == Some("") {
        return Err(invalid(name, "login_dir is empty"));
    }
    let options = HarnessOptions {
        cache_lifetime: raw.cache_lifetime,
        // Made absolute from canoa.cfg's directory, as executable is: a session runs in a folder a client chooses.
        login_dir: raw.login_dir.map(|dir| directory.join(dir)),
        ..options
    };
    // A path is canoa.cfg's, as a provider's library is: the command line runs in a session's directory,
    // which a client chooses.
    let executable = raw.executable.map(|executable| {
        if executable.contains(['/', '\\']) {
            directory.join(executable).into_os_string()
        } else {
            OsString::from(executable)
        }
    });
    Ok(EntryKind::Harness {
        harness,
        origin,
        executable,
        options,
        settings,
        account_settings,
        profiles: raw.profiles,
        accounts: raw.accounts,
    })
}

fn build_provider_entry(
    name: String,
    provider: RawProvider,
    base: &Path,
    directory: &Path,
) -> Result<Entry, ConfigError> {
    check_name(&name)?;
    if provider.provider.is_empty() {
        return Err(invalid(&name, "provider must not be empty"));
    }
    let Some(origin) = origin_of(
        &name,
        base,
        directory,
        OriginKeys {
            library: provider.library.as_deref(),
            source: provider.source.as_deref(),
            source_settings: provider.source_settings,
            import_search: provider.import_search.as_deref(),
        },
    )?
    else {
        return Err(invalid(&name, "a provider needs library or source"));
    };
    let settings = provider.settings.map(Settings::new);
    let max_sessions = provider.max_sessions.unwrap_or(DEFAULT_MAX_SESSIONS);
    if max_sessions == 0 {
        return Err(invalid(&name, "max_sessions must be at least 1"));
    }
    let common = RawCommon {
        listen: provider.listen,
        transport: transport_of(
            &name,
            base,
            directory,
            TransportKeys {
                id: provider.transport,
                library: provider.transport_library,
                source: provider.transport_source,
                source_settings: provider.transport_source_settings,
                import_search: provider.transport_import_search,
                settings: provider.transport_settings,
            },
        )?,
        working_roots: provider.working_roots,
        worktrees: Some(false),
        peers: provider.peers,
        max_peers: provider.max_peers,
    };
    let kind = EntryKind::Provider {
        origin,
        provider: provider.provider,
        settings,
        directory: directory.to_owned(),
        max_sessions,
    };
    entry(name, kind, common)
}

fn build_extension(
    name: String,
    extension: RawExtension,
    base: &Path,
    directory: &Path,
) -> Result<Extension, ConfigError> {
    check_name(&name)?;
    if extension.provider.is_empty() {
        return Err(invalid(&name, "provider must not be empty"));
    }
    let Some(origin) = origin_of(
        &name,
        base,
        directory,
        OriginKeys {
            library: extension.library.as_deref(),
            source: extension.source.as_deref(),
            source_settings: extension.source_settings,
            import_search: extension.import_search.as_deref(),
        },
    )?
    else {
        return Err(invalid(&name, "an extension needs library or source"));
    };
    let check = extension_check(
        &name,
        base,
        &origin,
        extension.pin,
        extension.sha256,
        extension.root,
    )?;
    Ok(Extension {
        name,
        origin,
        provider: extension.provider,
        check,
    })
}

fn build_subsystems(
    host: &mut RawHost,
    directory: &Path,
    entries: &[Entry],
    warn_permille: u32,
) -> Result<Subsystems, ConfigError> {
    let store = host
        .store
        .take()
        .map_or_else(StoreConfig::default, |raw| StoreConfig {
            protected: raw.protected.map(RawLines::lines),
            credential_variables: raw.credential_variables.map(RawLines::lines),
            skill_folders: raw.skill_folders.map(RawLines::lines),
            index_ttl: raw.index_ttl,
            index_cache_bytes: raw.index_cache_bytes,
            latest_ttl: raw.latest_ttl,
            models_ttl: raw.models_ttl,
            catalog_ttl: raw.catalog_ttl,
            refresh_every: raw.refresh_every,
            connect_timeout: raw.connect_timeout,
            lookup_timeout: raw.lookup_timeout,
            tools: raw.tools,
            verify_copies: raw.verify_copies,
        });
    let content = host
        .content
        .take()
        .map_or_else(ContentConfig::default, |raw| ContentConfig {
            ttl: raw.ttl,
            document_bytes: raw.document_bytes,
            cache_bytes: raw.cache_bytes,
        });
    let kb = host
        .kb
        .take()
        .map(RawKb::into_config)
        .transpose()?
        .unwrap_or_default();
    let mcp_list = {
        let raw = host.mcp_list.take();
        let defaults = McpListConfig::default();
        let query_seconds = raw
            .as_ref()
            .and_then(|raw| raw.query_seconds)
            .unwrap_or(defaults.query_seconds);
        let max_items_per_server = raw
            .as_ref()
            .and_then(|raw| raw.max_items_per_server)
            .unwrap_or(defaults.max_items_per_server);
        let max_reply_bytes = raw
            .as_ref()
            .and_then(|raw| raw.max_reply_bytes)
            .unwrap_or(defaults.max_reply_bytes);
        for (key, zero) in [
            ("query_seconds", query_seconds == 0),
            ("max_items_per_server", max_items_per_server == 0),
            ("max_reply_bytes", max_reply_bytes == 0),
        ] {
            if zero {
                return Err(ConfigError::Invalid {
                    entry: None,
                    what: format!("host.mcp_list: {key} must be at least 1"),
                });
            }
        }
        McpListConfig {
            query_seconds,
            max_items_per_server,
            max_reply_bytes,
        }
    };
    let tables = core::mem::take(&mut host.services);
    let mut services = IndexMap::new();
    for (id, table) in tables {
        if !canoa::session_service::is_id(&id) {
            return Err(ConfigError::Invalid {
                entry: None,
                what: format!(
                    "[host.services.{id}] the id is 1 to 32 lower-case letters, digits and _"
                ),
            });
        }
        let text = serde_json::to_string(&Settings::new(table).to_json()).map_err(|error| {
            ConfigError::Invalid {
                entry: None,
                what: format!("[host.services.{id}] {error}"),
            }
        })?;
        services.insert(id, text);
    }
    let delegate = host
        .delegate
        .take()
        .map(RawDelegate::into_config)
        .transpose()?
        .unwrap_or_default();
    let raw_web = host.web.take();
    let control = host.control.take().map(control_of).transpose()?;
    let native = host
        .native
        .take()
        .map(native_of)
        .transpose()?
        .unwrap_or_default();
    let history = host
        .history
        .take()
        .map(|raw| history_of(raw, directory))
        .transpose()?
        .unwrap_or_default();
    let worktrees = match host.worktrees.take() {
        None => WorktreeConfig::default(),
        Some(raw) => {
            let default = WorktreeConfig::default();
            let config = WorktreeConfig {
                max_per_repository: raw.max_per_repository.unwrap_or(default.max_per_repository),
                git_seconds: raw.git_seconds.unwrap_or(default.git_seconds),
            };
            if config.max_per_repository == 0 || config.git_seconds == 0 {
                return Err(ConfigError::Invalid {
                    entry: None,
                    what: "host.worktrees: max_per_repository and git_seconds are at least 1; worktrees = false on an entry makes none".to_owned(),
                });
            }
            config
        }
    };
    let warm = host.warm.take().map_or_else(WarmConfig::default, |raw| {
        let default = WarmConfig::default();
        WarmConfig {
            ahead: raw.ahead.unwrap_or(default.ahead),
            idle: raw.idle.unwrap_or(default.idle),
            memory_floor: raw.memory_floor.unwrap_or(default.memory_floor),
            memory_check: raw.memory_check.unwrap_or(default.memory_check).max(1),
        }
    });
    let sessions = host
        .sessions
        .take()
        .map_or_else(SessionsConfig::default, |raw| {
            let default = SessionsConfig::default();
            SessionsConfig {
                keep: raw.keep.unwrap_or(default.keep),
                idle: match raw.idle_seconds {
                    Some(0) => None,
                    Some(seconds) => Some(core::time::Duration::from_secs(seconds)),
                    None => default.idle,
                },
                log_entries: raw.log_entries,
                log_bytes: raw.log_bytes,
            }
        });
    let reach = host.reach.take().map_or_else(ReachConfig::default, |raw| {
        let default = ReachConfig::default();
        ReachConfig {
            max_handles: raw.max_handles.unwrap_or(default.max_handles),
            max_buffered_bytes: raw.max_buffered_bytes.unwrap_or(default.max_buffered_bytes),
            max_listing: raw.max_listing.unwrap_or(default.max_listing),
        }
    });
    let usage = match host.usage.take() {
        None => UsageConfig {
            warn_permille,
            ..UsageConfig::default()
        },
        Some(raw) => {
            let keep_days = raw.keep_days.unwrap_or(UsageConfig::default().keep_days);
            if keep_days == 0 {
                return Err(ConfigError::Invalid {
                    entry: None,
                    what: "host.usage: keep_days is at least 1".to_owned(),
                });
            }
            UsageConfig {
                keep_days,
                warn_permille,
                limits: limits::limits_of(raw.limits.into_inner(), warn_permille)?,
                unknown_permille: raw
                    .unknown_permille
                    .unwrap_or(UsageConfig::default().unknown_permille),
            }
        }
    };
    if let Some(listen) = control.as_ref().and_then(|control| control.listen.as_ref())
        && listen.is_fixed()
        && entries.iter().any(|entry| &entry.listen == listen)
    {
        return Err(ConfigError::Invalid {
            entry: None,
            what: "host.control: another entry listens on the same address".to_owned(),
        });
    }
    let web = raw_web
        .map(|raw| web_of(raw, directory, entries))
        .transpose()?;
    Ok(Subsystems {
        store,
        content,
        kb,
        mcp_list,
        services,
        delegate,
        control,
        native,
        history,
        worktrees,
        usage,
        warm,
        sessions,
        reach,
        web,
    })
}

/// An approver asks through a notifier that exists: `desktop`, or an entry of `[notifications.notifiers]`.
fn approvers_notifiers_exist(
    permissions: Option<&raw::RawPermissions>,
    notifications: &NotificationsConfig,
) -> Result<(), ConfigError> {
    for (name, entry) in permissions
        .and_then(|each| each.approvers.as_ref())
        .into_iter()
        .flat_map(|named| named.iter())
    {
        let refuse = |what: String| ConfigError::Invalid { entry: None, what };
        match entry.notifier.as_deref() {
            Some(notifier)
                if notifier != crate::notify::events::DESKTOP
                    && !notifications.notifiers.contains_key(notifier) =>
            {
                return Err(refuse(format!(
                    "[permissions.approvers.{name}] asks through {notifier}, which is no notifier: define it in [notifications.notifiers.{notifier}]"
                )));
            }
            None if entry.provider.as_deref() == Some(crate::approve::notified::ID) => {
                return Err(refuse(format!(
                    "[permissions.approvers.{name}] is a {} approver and names no notifier",
                    crate::approve::notified::ID
                )));
            }
            _ => {}
        }
    }
    Ok(())
}

/// `[permissions.approvers.NAME]`, checked.
fn approvers_of(
    raw: Option<&IndexMap<String, raw::RawApprover>>,
) -> Result<crate::approve::Approvers, ConfigError> {
    let entries = raw
        .into_iter()
        .flatten()
        .map(|(name, entry)| {
            (
                name.clone(),
                crate::approve::config::RawEntry {
                    provider: entry.provider.clone(),
                    settings: entry
                        .settings
                        .as_ref()
                        .and_then(|table| {
                            guatiao_serde::adapt::from_value::<serde_json::Value>(&Value::from(
                                table.clone(),
                            ))
                            .ok()
                        })
                        .and_then(|value| match value {
                            serde_json::Value::Object(map) => Some(map),
                            _ => None,
                        }),
                    notifier: entry.notifier.clone(),
                    detail: entry.detail.clone(),
                    timeout_seconds: entry.timeout_seconds,
                    only_when_away: entry.only_when_away,
                },
            )
        })
        .collect();
    crate::approve::config::read(entries).map_err(|what| ConfigError::Invalid { entry: None, what })
}
