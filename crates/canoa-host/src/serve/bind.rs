//! Binding host entries, accounts, control services, native door, and delegation host.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;
use canoa::brand::CONFIG_FILE;
use core::net::SocketAddr;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize};
use std::ffi::OsString;
use std::sync::Mutex;

use cabuya::auth::{Identity, Method, Proof, Trust};
use canoa::{Capability, ClientId, Registry, Service, ServiceId};
use coqui_acp_api::guatiao::library::Registry as GuatiaoRegistry;
use coqui_acp_api::guatiao::{List, Map, TryAsMut, TryAsRef, Value};
use coqui_peer_webcrypto::TrustStore;
use indexmap::IndexMap;

use super::accounts::{
    entry_accounts, harness_settings, keeps_key_in_environment, other_accounts, unfit_accounts,
    with_warm,
};
use super::admission::{DelegationHost, page_grants, read_admitted};
use super::connection::unproven_limits;
use super::door::Door;
use super::kept;
use super::linked::LinkDoor;
use super::{
    ACP_CAPABILITY, Agent, Agents, Bound, Gate, Listening, Run, ServeError, ServeOptions, Served,
    Serving, Shared, entry_profiles, home_from_environment, private_starter, refresh_of,
};
use crate::accounts::Accounts;
use crate::accounts::matching::Catalogs;
use crate::client_tools;
use crate::config::{
    Config, ControlConfig, Entry, EntryKind, ImportSearch, Listen, Origin, Settings,
};
use crate::control;
use crate::delegate::{self, Delegation};
use crate::history;
use crate::kind;
use crate::pipe;
use crate::portal_link::PortalSockets;
use crate::profile::hosted;
use crate::provider::HostLine;
use crate::scope::Scope;
use crate::secrets;
use crate::sources;
use crate::store::mcp as store_mcp;
use crate::transport;
use crate::usage_splice::Launch;
use crate::worktree::Worktrees;

/// The registries of the libraries and sources canoa.cfg's entries and extensions load, which offer the usage readers beside the
/// bundled agents'.
fn readers_of_libraries(config: &Config) -> Vec<Arc<GuatiaoRegistry>> {
    crate::control::providers::libraries(config)
        .iter()
        .map(|(_, registry)| Arc::clone(registry))
        .collect()
}

/// The arguments that make `program` serve a provider entry on its standard streams. They hold paths and names only: the
/// settings go on its standard input.
pub(super) fn provider_args(
    before: &[OsString],
    entry: &Entry,
    origin: &Origin,
    provider: &str,
    directory: &std::path::Path,
    max_sessions: usize,
) -> Vec<OsString> {
    let (flag, file) = match origin {
        Origin::Library(library) => ("--library", library),
        Origin::Source { file, .. } => ("--source", file),
    };
    let mut args = before.to_vec();
    args.extend([
        OsString::from("provider"),
        OsString::from(flag),
        file.as_os_str().to_owned(),
        OsString::from("--provider"),
        OsString::from(provider),
        OsString::from("--max-sessions"),
        OsString::from(max_sessions.to_string()),
        OsString::from("--directory"),
        directory.as_os_str().to_owned(),
        OsString::from("--settings-on-stdin"),
    ]);
    if let Origin::Source { import_search, .. } = origin {
        args.push(OsString::from("--import-search"));
        args.push(OsString::from(import_search.as_str()));
    }
    for root in &entry.working_roots {
        args.push(OsString::from("--working-root"));
        args.push(root.as_os_str().to_owned());
    }
    args
}

/// The arguments that make `program` serve a tool entry: its name and the entry as JSON, which holds no setting a client
/// gave and nothing the tool's own command line does not show.
fn tool_args(before: &[OsString], name: &str, spec: &crate::tool::ToolSpec) -> Vec<OsString> {
    let mut args = before.to_vec();
    args.extend([
        OsString::from("tool"),
        OsString::from("--name"),
        OsString::from(name),
        OsString::from("--spec"),
        OsString::from(serde_json::to_string(spec).unwrap_or_default()),
    ]);
    args
}

fn portal_of(options: &ServeOptions) -> Option<&PortalSockets> {
    options.portal.as_ref()
}

/// Reports an entry's plain WebSocket at `bound`, which is beyond loopback, or refuses it when a rule of `policy` says so.
fn judge_beyond_loopback(
    name: &str,
    table: &str,
    bound: SocketAddr,
    policy: &canoa::policy::Policy,
) -> Result<(), ServeError> {
    let said = policy.judge(
        canoa::policy::Fact::PlainWebsocket,
        true,
        &format!(
            "host.{table}.{name}.listen is {bound}, default loopback: any machine that reaches it may try the proof"
        ),
    );
    match said {
        canoa::policy::Verdict::Refused(what) => {
            return Err(ServeError::Policy {
                entry: name.to_owned(),
                what,
            });
        }
        canoa::policy::Verdict::Reported(note) => tracing::info!("non-default: {note}"),
        _ => {}
    }
    Ok(())
}

/// Binds one entry's address or pipe, listing what is not the default of it in the log.
fn bind_listen(
    name: &str,
    table: &str,
    listen: &Listen,
    origins: &[String],
    shared: Option<&PortalSockets>,
    policy: &canoa::policy::Policy,
    extensions: &[crate::config::Extension],
) -> Result<(Bound, String), ServeError> {
    match listen {
        Listen::Address(address) => {
            let listener = super::plain_listener(*address, unproven_limits(), origins.to_vec())
                .map_err(|failure| ServeError::Listen {
                    entry: name.to_owned(),
                    failure,
                })?;
            let bound = listener
                .local_addr()
                .map_err(|failure| ServeError::Listen {
                    entry: name.to_owned(),
                    failure,
                })?;
            if listener.plain_beyond_loopback() {
                judge_beyond_loopback(name, table, bound, policy)?;
            }
            Ok((Bound::Socket(listener), super::connection::url_of(bound)))
        }
        Listen::Pipe(pipe_name) => {
            // Every setting is the crate's default, the access control included; a receive sets its own read timeout.
            let bound = match shared {
                Some(sockets) => sockets.bind(pipe_name),
                None => pipe::Listener::bind(pipe_name),
            };
            let listener = bound.map_err(|error| ServeError::Pipe {
                entry: name.to_owned(),
                error,
            })?;
            for setting in listener.non_defaults() {
                tracing::info!(
                    "non-default: host.{}.{}.listen has {} at {}, default {}",
                    table,
                    name,
                    setting.setting,
                    setting.value,
                    setting.default
                );
            }
            Ok((Bound::Pipe(listener), pipe_name.to_string()))
        }
        Listen::Transport(spec) => {
            let with_origins = settings_with_origins(spec, origins, name, table);
            let checked = spec
                .origin
                .as_ref()
                .map(|origin| crate::generation::Checked::configured(origin, extensions));
            let listening = transport::Listening::start(
                &spec.id,
                checked.as_ref(),
                with_origins.as_ref().or(spec.settings.as_ref()),
                &spec.endpoint,
            )
            .map_err(|what| ServeError::Transport {
                entry: name.to_owned(),
                what,
            })?;
            if let Some(origin) = &spec.origin {
                say_transport_origin(name, table, origin);
            }
            // The provider says what of its settings is not its default: a setting off its default, such as plain WebSocket beyond
            // loopback, is logged.
            for (setting, value, default) in listening.non_defaults() {
                tracing::info!(
                    "non-default: host.{table}.{name}.transport has {setting} at {value}, default {default}"
                );
            }
            let address = if listening.address().is_empty() {
                spec.endpoint.clone()
            } else {
                listening.address().to_owned()
            };
            Ok((Bound::Transport(alloc::boxed::Box::new(listening)), address))
        }
    }
}

/// The table of canoa.cfg an entry of this kind is in.
const fn table_of(kind: &EntryKind) -> &'static str {
    match kind {
        EntryKind::Agent { .. } | EntryKind::Harness { .. } => "agents",
        EntryKind::Provider { .. } => "providers",
        EntryKind::Tool { .. } => "tools",
    }
}

/// The settings of a built-in `websocket` transport with `[host] origins` as its `listen.origins`, when the host names origins and
/// the entry's settings list none.
fn settings_with_origins(
    spec: &crate::config::TransportListen,
    origins: &[String],
    name: &str,
    table: &str,
) -> Option<Settings> {
    if origins.is_empty() || spec.id != "websocket" || spec.origin.is_some() {
        return None;
    }
    let mut map = spec
        .settings
        .as_ref()
        .map(|settings| settings.as_map().clone())
        .unwrap_or_default();
    Settings::fill(&mut map, "listen", Map::new());
    let listen = map
        .get_mut("listen")
        .and_then(<Value as TryAsMut<Map>>::try_as_mut)?;
    let listed = match listen.get("origins") {
        None => false,
        Some(listed) => {
            <Value as TryAsRef<List>>::try_as_ref(listed).is_none_or(|listed| !listed.is_empty())
        }
    };
    if listed {
        return None;
    }
    listen.set(
        "origins",
        origins.iter().map(String::as_str).collect::<List>(),
    );
    tracing::info!(
        "non-default: host.{table}.{name}.transport has listen.origins from [host] origins: {}",
        origins.join(", ")
    );
    Some(Settings::new(map))
}

fn say_origin(
    entry: &Entry,
    origin: &Origin,
    policy: &canoa::policy::Policy,
) -> Result<(), ServeError> {
    let table = table_of(&entry.kind);
    say_origin_of(&entry.name, table, "", origin);
    judge_source_settings(&entry.name, table, origin, policy)
}

/// What the policy says of the settings a source file declares and the entry gives: a rule that reports is a `non-default` line of
/// the log, and one that refuses stops the entry, in the rule's words. The file is read as data, so nothing of it runs.
fn judge_source_settings(
    name: &str,
    table: &str,
    origin: &Origin,
    policy: &canoa::policy::Policy,
) -> Result<(), ServeError> {
    let Origin::Source { file, settings, .. } = origin else {
        return Ok(());
    };
    let said = crate::source_settings::judge_file(
        policy,
        &format!("host.{table}.{name}.source_settings"),
        file,
        &settings.to_json(),
    );
    if let Some(what) = crate::source_settings::refusal(&said) {
        return Err(ServeError::Policy {
            entry: name.to_owned(),
            what: what.to_owned(),
        });
    }
    for each in &said {
        tracing::info!("non-default: {}", each.text());
    }
    Ok(())
}

fn say_transport_origin(name: &str, table: &str, origin: &Origin) {
    tracing::info!(
        "host.{table}.{name}.transport_{} loads an outside transport provider into the host's process",
        if matches!(origin, Origin::Library(_)) {
            "library"
        } else {
            "source"
        }
    );
    say_origin_of(name, table, "transport_", origin);
}

fn say_origin_of(name: &str, table: &str, prefix: &str, origin: &Origin) {
    let Origin::Source {
        settings,
        import_search,
        import_search_named,
        ..
    } = origin
    else {
        return;
    };
    if cfg!(windows) && *import_search == ImportSearch::Path {
        if *import_search_named {
            tracing::info!(
                "non-default: host.{table}.{name}.{prefix}import_search is path, default library: python3.dll                  and what else the source imports itself may come from the working directory or PATH"
            );
        } else {
            // The file does not say it: import_dirs names no directory, so the host fell back.
            tracing::warn!(
                "host.{table}.{name}.{prefix}import_search is path, because import_dirs names no directory:                  python3.dll and what else the source imports itself may come from the working                  directory or PATH; set import_dirs to where it is, or {prefix}import_search = \"library\""
            );
        }
    }
    if settings.text("isolation") == Some("inherit") {
        tracing::info!(
            "non-default: host.{table}.{name}.{prefix}source_settings.isolation is inherit, default shipped"
        );
    }
}

struct BindState<'a> {
    config: &'a Config,
    options: &'a ServeOptions,
    items: &'a crate::profile::ItemSet,
    accounts: Option<&'a Arc<Accounts>>,
    usage_log: Option<Arc<crate::usage_log::UsageLog>>,
    telemetry: Arc<crate::telemetry::Telemetry>,
    agents: Arc<Mutex<Agents>>,
    library_readers: Option<Vec<Arc<GuatiaoRegistry>>>,
    registry: Registry,
    listeners: Vec<(Arc<Served>, Bound)>,
    local_only: Vec<Arc<Served>>,
    listening: Vec<Listening>,
    movers: BTreeMap<String, Arc<kind::Harness>>,
    missing_of: BTreeMap<&'a str, &'a Vec<String>>,
    /// The sessions roles serve, which each entry's connections tell when a turn ends.
    roles: Arc<crate::roles::Hub>,
    /// The session services, which each entry's connections tell when a web page is sent with a prompt.
    services: Arc<crate::services::Services>,
}

/// Where the host's canoa.cfg is read again from; none for a host given its configuration alone.
fn config_store_of(options: &ServeOptions) -> Option<Arc<dyn canoa::config_store::ConfigStore>> {
    match (&options.account_layers, &options.config_file) {
        (Some(layers), _) => Some(Arc::new(crate::config_store::LayeredStore::of(layers))),
        (None, Some(file)) => Some(Arc::new(crate::config_store::FileStore::at(file))),
        (None, None) => None,
    }
}

/// What tells the person of events: it follows canoa.cfg through the host's configuration store, or what the host started with when
/// it has none. A start that finds the last run in the same home with the same version says the host restarted, another version that
/// it was updated, and a home with no record is a first run and says nothing.
fn bind_notices(
    config: &Config,
    options: &ServeOptions,
    services: String,
    telemetry: &Arc<crate::telemetry::Telemetry>,
    generations: &Arc<crate::generation::Generations>,
    state_db: &Arc<crate::host_db::HostDb>,
) -> (Arc<crate::notify::Hub>, Option<crate::notify::run::Record>) {
    let source = match config_store_of(options) {
        Some(store) => {
            crate::notify::watching(store, options.state_dir.clone(), Arc::clone(generations))
        }
        None => crate::notify::fixed(config, options.state_dir.clone(), Arc::clone(generations)),
    };
    let hub = crate::notify::Hub::new(source, Some(services));
    hub.telling(Arc::clone(telemetry));
    let record = options.state_dir.as_ref().map(|_home| {
        let (record, start) =
            crate::notify::run::Record::begin(state_db, env!("CARGO_PKG_VERSION"));
        let event = match start {
            crate::notify::run::Start::First => None,
            crate::notify::run::Start::Restarted => Some("host_restarted"),
            crate::notify::run::Start::Updated => Some("host_updated"),
        };
        if start == crate::notify::run::Start::Updated {
            telemetry.host_updated();
        }
        if let Some(event) = event {
            drop(hub.fire(
                event,
                crate::notify::Occurrence {
                    figure: (event == "host_updated").then(|| env!("CARGO_PKG_VERSION").to_owned()),
                    ..crate::notify::Occurrence::default()
                },
            ));
        }
        record
    });
    (hub, record)
}

/// The longest what the host needs set up goes unread when nothing said it moved: a hand edit of canoa.cfg, or of a store outside
/// Canoa, says nothing.
const SETUP_FALLBACK: core::time::Duration = core::time::Duration::from_secs(30);

/// Says what is unmet (once, and again when it changes) in the log and to the person, through the `setup_changed` event.
/// When `on_first_unmet` is provided, the first unmet state is also handed to it as the JSON setup line.
pub(super) fn watch_setup(
    setup: &Arc<crate::setup::Setup>,
    notices: &Arc<crate::notify::Hub>,
    on_first_unmet: Option<Arc<dyn Fn(serde_json::Value) + Send + Sync>>,
) {
    let hub = Arc::clone(notices);
    let told = Mutex::new(BTreeSet::<String>::new());
    let reported = AtomicBool::new(false);
    setup.watch(SETUP_FALLBACK, move |state| {
        if state.phase != crate::setup::Phase::Ready
            && let Some(report) = &on_first_unmet
            && !reported.swap(true, core::sync::atomic::Ordering::SeqCst)
        {
            report(state.line());
        }
        let mut told = told
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // The windows read the state again on this, whether or not anyone is to be told.
        hub.push_to_windows(&state.push_line());
        let now: BTreeSet<String> = state.unmet().map(|row| row.id.clone()).collect();
        for row in state.unmet().filter(|row| !told.contains(&row.id)) {
            tracing::warn!("setup needed: {} (canoa setup {})", row.title, row.id);
        }
        let fresh = now.iter().any(|id| !told.contains(id));
        *told = now;
        if fresh && let Some(row) = state.unmet().next() {
            drop(hub.fire(
                "setup_changed",
                crate::notify::Occurrence {
                    figure: Some(row.title.clone()),
                    ..crate::notify::Occurrence::default()
                },
            ));
        }
    });
}

fn bind_proof(
    identity: Identity,
    store: &Arc<TrustStore>,
    options: &ServeOptions,
) -> Result<Proof, ServeError> {
    let mut builder = Proof::builder(identity).initiators(Trust::Store(TrustStore::clone(store)));
    if let Some(bytes) = options.key_limit {
        builder = builder.key_limit(bytes);
    }
    if !options.rekey {
        builder = builder.rekey(false);
    }
    let method = builder
        .build()
        .map_err(|error| ServeError::Proof(error.to_string()))?;
    for setting in method.non_defaults() {
        tracing::info!(
            "non-default: {} is {}, default {}",
            setting.setting,
            setting.value,
            setting.default
        );
    }
    Ok(method)
}

fn bind_accounts_and_boxes(
    config: &Config,
    options: &ServeOptions,
) -> Result<Option<Arc<Accounts>>, ServeError> {
    let accounts = if config.accounts.is_empty() {
        None
    } else {
        let Some(home) = options
            .state_dir
            .as_ref()
            .or(options.accounts_home.as_ref())
        else {
            return Err(ServeError::Accounts {
                what: "accounts need the host's directory to keep their state in".to_owned(),
            });
        };
        Some(
            Accounts::open(config, home).map_err(|error| ServeError::Accounts {
                what: error.to_string(),
            })?,
        )
    };
    if let (Some(accounts), Some(file)) = (&accounts, &options.config_file) {
        accounts.config_from(alloc::sync::Arc::new(crate::config_store::FileStore::at(
            file,
        )));
    }
    if let Some(accounts) = &accounts {
        accounts.helper_program(crate::cli::Program::new(
            options.provider_program.clone(),
            options.program_args.clone(),
        ));
    }
    Ok(accounts)
}

#[allow(clippy::too_many_arguments)]
fn bind_harness_entry(
    state: &mut BindState<'_>,
    entry: &Entry,
    harness: &str,
    origin: Option<&Origin>,
    executable: Option<&OsString>,
    asks: &crate::config::HarnessOptions,
    settings: Option<&Settings>,
    account_settings: Option<&Settings>,
    profiles: &[String],
    offered: &[String],
    local_profile: Option<&crate::config::HostProfile>,
) -> Result<(&'static str, Run), ServeError> {
    if let Some(origin) = origin {
        say_origin(entry, origin, &state.config.policy)?;
    }
    let refused = |what: String| ServeError::Harness {
        entry: entry.name.clone(),
        what,
    };
    // Each entry has a registry of its own: an id resolves from that entry's file, never another's.
    let checked = state.config.checked_origin(origin);
    let registry = kind::registry(checked.as_ref()).map_err(|error| refused(error.to_string()))?;
    let configured = with_warm(
        &registry,
        harness,
        state.config.warm,
        harness_settings(&registry, entry, harness, executable, asks, settings),
    );
    let roots: Vec<String> = entry
        .working_roots
        .iter()
        .map(|root| root.to_string_lossy().into_owned())
        .collect();
    // The entry names the program's file itself (as a key or in its own settings), as opposed to the one found for it.
    let pinned =
        executable.is_some() || settings.is_some_and(|own| own.as_map().contains_key("executable"));
    let build = |settings: &Settings| {
        kind::Harness::new(
            &registry,
            harness,
            (settings, &account_settings.cloned().unwrap_or_default()),
            // An agent whose tools a session may serve from an environment takes the host's plugin of the hook that turns them there.
            !profiles.is_empty()
                || local_profile.is_some()
                || (!state.config.environments.is_empty()
                    && crate::bundled::does_own_tool_work(harness)),
            roots.clone(),
            crate::makers::Makers::of(state.config),
        )
        .map(|built| {
            built
                .with_lifetime(asks.cache_lifetime)
                .with_entry(&entry.name)
                .with_pinned_executable(pinned)
        })
        .map_err(|error| refused(error.to_string()))
    };
    let mut provider = build(&configured)?;
    let listed = match state.accounts {
        Some(_) => entry_accounts(state.config, harness, offered, &provider).map_err(refused)?,
        None => None,
    };
    if let Some(listed) = &listed
        && kind::declares_setting(&registry, harness, "setting_sources")
        && keeps_key_in_environment(
            &crate::makers::Makers::of(state.config),
            listed,
            (harness, provider.catalog()),
        )
    {
        let named = asks.setting_sources.is_some()
            || settings.is_some_and(|own| own.as_map().contains_key("setting_sources"));
        if named {
            tracing::warn!(
                "host.agents.{}.setting_sources is set and the entry offers an account whose key is in the environment: a repository's settings can change the address the key is sent to",
                entry.name
            );
        } else {
            let mut map = configured.as_map().clone();
            map.set("setting_sources", List::new());
            provider = build(&Settings::new(map))?;
        }
    }
    for (setting, value, default) in provider.non_defaults() {
        if matches!(
            setting.as_str(),
            "allow_bypass" | "allow_client_access" | "modes" | "access"
        ) && !settings.is_some_and(|own| own.as_map().contains_key(setting.as_str()))
        {
            continue;
        }
        tracing::info!(
            "non-default: host.agents.{}: {setting} is {value}, default {default}",
            entry.name
        );
    }
    provider = provider
        .in_login_dir(&registry, (asks.login_dir.as_deref(), asks.usual_login))
        .map_err(&refused)?;
    if let Some(host) = state.accounts {
        let listed = listed.unwrap_or_default();
        let others = other_accounts(state.config, harness, &listed, &provider);
        if !listed.is_empty() || !others.is_empty() {
            let unfit = unfit_accounts(state.config, harness, &provider);
            let pools = match provider.catalog() {
                Some(_) => crate::pools::for_entry(
                    state.config,
                    &Catalogs::with(state.config, harness, &provider),
                    harness,
                    offered,
                )
                .map_err(refused)?,
                None => Vec::new(),
            };
            let default_pool = offered
                .first()
                .filter(|first| crate::pools::is_pool(state.config, first))
                .cloned();
            provider = provider
                .offering(host, listed, others)
                .with_unfit(unfit)
                .with_pools(pools, default_pool)
                .with_config(Arc::new(state.config.clone()));
        }
    }
    if let Some(setting) = entry.shell.as_deref().or(state.config.shell.as_deref()) {
        match crate::shells::agent_applied(setting, harness, &crate::shells::Lookup::here()) {
            Ok((shell, applied)) => {
                if let Some(words) = &applied.notice {
                    tracing::info!(
                        "host.agents.{}: shell {} is not passed: {words}",
                        entry.name,
                        shell.id
                    );
                }
                provider = provider.with_shell_env(applied.env);
            }
            Err(why) if entry.shell.is_some() => return Err(refused(why)),
            Err(why) => {
                tracing::warn!("host.agents.{}: [host] shell: {why}", entry.name)
            }
        }
    }
    let provider = Arc::new(provider);
    state
        .movers
        .insert(entry.name.clone(), Arc::clone(&provider));
    Ok((
        "agent",
        Run::Agent {
            agent: Agent::Harness(provider),
            scope: Scope::new(entry.working_roots.clone())
                .account(entry.name.clone())
                .entry(entry.name.clone())
                .limit_phrases(state.config.limit_phrases.clone())
                .policy(Arc::clone(&state.config.policy))
                .telemetry(Arc::clone(&state.telemetry))
                .usage_log(state.usage_log.clone(), harness)
                .watching(state.roles.clone())
                .exposing(Arc::clone(&state.services)),
            offer: hosted::offer(
                profiles,
                &state.config.profiles,
                local_profile,
                state.options.provider_program.as_os_str().to_owned(),
                state.options.program_args.clone(),
            ),
            refresh: refresh_of(entry, profiles, state.config, state.options, state.items)
                .map(Box::new),
            worktrees: Worktrees::new(entry.working_roots.clone(), entry.worktrees)
                .with_limits(state.config.worktrees),
        },
    ))
}

fn bind_entry(state: &mut BindState<'_>, entry: &Entry) -> Result<(), ServeError> {
    let (listener, url) = if entry.local {
        (None, format!("local://{}", entry.name))
    } else {
        let (bound, url) = bind_listen(
            &entry.name,
            table_of(&entry.kind),
            &entry.listen,
            &state.config.origins,
            portal_of(state.options),
            &state.config.policy,
            &state.config.extensions,
        )?;
        (Some(bound), url)
    };
    let local_profile = entry_profiles(entry)
        .is_empty()
        .then(|| state.config.local_profiles.for_agent(&entry.name))
        .flatten()
        .map(|mut each| {
            each.items = state.items.clone();
            each
        });
    let (kind, run) = match &entry.kind {
        EntryKind::Agent {
            program,
            args,
            profiles,
            usage,
            usage_settings,
        } => {
            let harness = std::path::Path::new(program)
                .file_stem()
                .map_or_else(String::new, |stem| stem.to_string_lossy().into_owned());
            let named = (!program.to_string_lossy().contains(['/', '\\'])).then(|| program.clone());
            let program = &crate::sources::resolve_agent_program(None, None, Some(program))
                .unwrap_or_else(|| program.clone());
            let scope = Scope::new(entry.working_roots.clone())
                .account(entry.name.clone())
                .entry(entry.name.clone())
                .limit_phrases(state.config.limit_phrases.clone())
                .policy(Arc::clone(&state.config.policy))
                .telemetry(Arc::clone(&state.telemetry))
                .usage_log(state.usage_log.clone(), &harness)
                .watching(state.roles.clone())
                .exposing(Arc::clone(&state.services));
            let scope = match usage.as_deref() {
                Some(id) => {
                    let config = state.config;
                    let reader = crate::usage_splice::Reader::named(id)
                        .or_else(|| {
                            crate::usage_splice::Reader::offered_by(
                                id,
                                state
                                    .library_readers
                                    .get_or_insert_with(|| readers_of_libraries(config)),
                            )
                        })
                        .ok_or_else(|| ServeError::Usage {
                            entry: entry.name.clone(),
                            what: format!(
                                "no usage reader {id} is offered by a bundled agent or by a library or source of {CONFIG_FILE}"
                            ),
                        })?;
                    scope.quota(Launch {
                        reader,
                        settings: usage_settings
                            .as_ref()
                            .map(Settings::to_json)
                            .unwrap_or_default(),
                        program: program.clone(),
                        args: args.clone(),
                        state_dir: state.options.state_dir.clone(),
                        private: profiles.is_empty() && local_profile.is_none(),
                        per_connection: !profiles.is_empty() || local_profile.is_some(),
                        starter: Some(private_starter(
                            &state.agents,
                            state.config.max_message_bytes,
                        )),
                    })
                }
                None => scope,
            };
            (
                "agent",
                Run::Agent {
                    agent: Agent::Program {
                        program: program.clone(),
                        args: args.clone(),
                        named,
                    },
                    scope,
                    offer: hosted::offer(
                        profiles,
                        &state.config.profiles,
                        local_profile.as_ref(),
                        state.options.provider_program.as_os_str().to_owned(),
                        state.options.program_args.clone(),
                    ),
                    refresh: refresh_of(entry, profiles, state.config, state.options, state.items)
                        .map(Box::new),
                    worktrees: Worktrees::new(entry.working_roots.clone(), entry.worktrees)
                        .with_limits(state.config.worktrees),
                },
            )
        }
        EntryKind::Provider {
            origin,
            provider,
            settings,
            directory,
            max_sessions,
        } => {
            let mut line = HostLine::default();
            line.settings.clone_from(settings);
            say_origin(entry, origin, &state.config.policy)?;
            let checked = crate::generation::Checked::configured(origin, &state.config.extensions);
            line.extension = checked.installed().and_then(|extension| {
                Some(crate::provider::ExtensionProof {
                    name: extension.name.clone(),
                    check: extension.check.clone()?,
                })
            });
            if let Origin::Source { settings, .. } = origin {
                line.source_settings = Some(settings.clone());
            }
            (
                "provider",
                Run::Provider {
                    program: state.options.provider_program.as_os_str().to_owned(),
                    args: provider_args(
                        &state.options.program_args,
                        entry,
                        checked.origin(),
                        provider,
                        directory,
                        *max_sessions,
                    ),
                    line,
                },
            )
        }
        EntryKind::Harness {
            harness,
            origin,
            executable,
            options: asks,
            settings,
            account_settings,
            profiles,
            accounts: offered,
        } => bind_harness_entry(
            state,
            entry,
            harness,
            origin.as_ref(),
            executable.as_ref(),
            asks,
            settings.as_ref(),
            account_settings.as_ref(),
            profiles,
            offered,
            local_profile.as_ref(),
        )?,
        EntryKind::Tool { spec } => (
            "tool",
            Run::Agent {
                agent: Agent::Program {
                    program: state.options.provider_program.as_os_str().to_owned(),
                    args: tool_args(&state.options.program_args, &entry.name, spec),
                    named: None,
                },
                scope: Scope::new(entry.working_roots.clone())
                    .account(entry.name.clone())
                    .limit_phrases(state.config.limit_phrases.clone())
                    .policy(Arc::clone(&state.config.policy)),
                offer: None,
                refresh: None,
                worktrees: Worktrees::new(entry.working_roots.clone(), entry.worktrees)
                    .with_limits(state.config.worktrees),
            },
        ),
    };
    let id = ServiceId::new(entry.name.clone());
    state
        .registry
        .register(Service::new(id.clone(), entry.name.clone(), "acp", url.clone()).verified());
    for peer in entry.peers.iter().flatten() {
        state.registry.grant(
            ClientId::new(peer.to_string()),
            id.clone(),
            Capability::new(ACP_CAPABILITY),
        );
    }
    let missing = state
        .missing_of
        .get(entry.name.as_str())
        .map(|missing| (*missing).clone())
        .unwrap_or_else(|| match (&entry.kind, &run) {
            (
                EntryKind::Harness { harness, .. },
                Run::Agent {
                    agent: Agent::Harness(provider),
                    ..
                },
            ) if provider.program_missing() => {
                let name = sources::preset_of_harness(harness)
                    .map_or(harness.as_str(), |preset| preset.program);
                vec![name.to_owned()]
            }
            (
                EntryKind::Agent { .. },
                Run::Agent {
                    agent: Agent::Program { program, .. },
                    ..
                },
            ) => {
                let path = std::path::Path::new(program);
                // A relative path can resolve against the session's working folder.
                let can_check = path.is_absolute() || path.components().count() == 1;
                if can_check && sources::find(&program.to_string_lossy(), &[]).is_none() {
                    path.file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .into_iter()
                        .collect()
                } else {
                    Vec::new()
                }
            }
            _ => Vec::new(),
        });
    state.listening.push(Listening {
        name: entry.name.clone(),
        kind,
        url,
        harness: match &entry.kind {
            EntryKind::Harness { harness, .. } => Some(harness.clone()),
            _ => None,
        },
        transport: match &entry.listen {
            Listen::Transport(spec) => Some(spec.id.clone()),
            _ => None,
        },
        title: entry.title.clone(),
        local: entry.local,
        missing,
    });
    let served = Arc::new(Served {
        name: entry.name.clone(),
        restricted: entry.peers.is_some(),
        delegable: kind == "agent",
        run,
        running: Gate::new(entry.max_peers),
        keep: entry.shared.then_some(super::sessions::Keep {
            idle: entry.shared_idle,
            permission_window: entry.shared_permission_window,
            keep_log: entry.shared_keep_log,
            log_entries: entry.shared_log_entries,
            log_bytes: entry.shared_log_bytes,
        }),
        environment: entry.environment.clone(),
    });
    match listener {
        Some(listener) => state.listeners.push((served, listener)),
        None => state.local_only.push(served),
    }
    Ok(())
}

/// `config` with the control channel on a loopback address when the host serves the web app and `[host.control]` names none, so
/// the page of a key the person marked as their own reaches it with no setting. The channel is restricted: a key that is not
/// the person's own device and holds no grant under `[host.control]` is turned away as on any other address.
pub(crate) fn with_page_control(config: &Config) -> Option<Config> {
    if config
        .control
        .as_ref()
        .is_some_and(|control| control.listen.is_some())
    {
        return None;
    }
    let mut config = config.clone();
    let mut control = config.control.take().unwrap_or(ControlConfig {
        listen: None,
        grants: indexmap::IndexMap::new(),
        max_records: control::DEFAULT_MAX_RECORDS,
        max_record_bytes: control::DEFAULT_MAX_RECORD_BYTES,
        max_upload_bytes: control::DEFAULT_MAX_UPLOAD_BYTES,
        max_upload_total_bytes: control::DEFAULT_MAX_UPLOAD_TOTAL,
        max_uploads: control::DEFAULT_MAX_UPLOADS,
        max_overlay_plans: control::DEFAULT_MAX_OVERLAY_PLANS,
        overlay_plan_seconds: control::DEFAULT_OVERLAY_PLAN_SECONDS,
    });
    control.listen = Some(Listen::Address(SocketAddr::from(([127, 0, 0, 1], 0))));
    config.control = Some(control);
    Some(config)
}

fn bind_control_entry(state: &mut BindState<'_>) -> Result<(), ServeError> {
    let Some(settings) = &state.config.control else {
        return Ok(());
    };
    let Some(listen) = &settings.listen else {
        return Ok(());
    };
    let (bound, url) = bind_listen(
        control::NAME,
        "control",
        listen,
        &state.config.origins,
        portal_of(state.options),
        &state.config.policy,
        &state.config.extensions,
    )?;
    let id = ServiceId::new(control::NAME.to_owned());
    state.registry.register(
        Service::new(id.clone(), control::NAME.to_owned(), "control", url.clone()).verified(),
    );
    for peer in settings.grants.keys() {
        state.registry.grant(
            ClientId::new(peer.to_string()),
            id.clone(),
            Capability::new(ACP_CAPABILITY),
        );
    }
    state.listening.push(Listening {
        name: control::NAME.to_owned(),
        kind: "control",
        url,
        harness: None,
        transport: None,
        title: None,
        local: false,
        missing: Vec::new(),
    });
    state.listeners.push((
        Arc::new(Served {
            name: control::NAME.to_owned(),
            restricted: portal_of(state.options).is_none(),
            delegable: false,
            run: Run::Control {
                grants: settings.grants.clone(),
                everyone: portal_of(state.options).is_some().then(|| {
                    control::Grant::all()
                        .into_iter()
                        .filter(|grant| *grant != control::Grant::Discover)
                        .collect()
                }),
                own_keys: true,
            },
            running: Gate::new(crate::config::DEFAULT_MAX_PEERS),
            keep: None,
            environment: None,
        }),
        bound,
    ));
    Ok(())
}

/// What the Store keeps, with the times `[host.store]` names.
fn store_caches(
    config: &Config,
    state_dir: Option<&std::path::Path>,
) -> crate::store::caches::StoreCaches {
    use crate::store::caches::{
        DEFAULT_CATALOG_TTL, DEFAULT_CONNECT_TIMEOUT, DEFAULT_LATEST_TTL, DEFAULT_LOOKUP_TIMEOUT,
        DEFAULT_MODELS_TTL, DEFAULT_REFRESH_EVERY,
    };
    let seconds =
        |given: Option<u64>, default| given.map_or(default, core::time::Duration::from_secs);
    crate::store::caches::StoreCaches::new(
        state_dir.map(|dir| dir.join("cache").join("store")),
        seconds(config.store.latest_ttl, DEFAULT_LATEST_TTL),
        seconds(config.store.models_ttl, DEFAULT_MODELS_TTL),
        seconds(config.store.catalog_ttl, DEFAULT_CATALOG_TTL),
        seconds(config.store.refresh_every, DEFAULT_REFRESH_EVERY),
    )
    .with_lookups(
        seconds(config.store.connect_timeout, DEFAULT_CONNECT_TIMEOUT),
        seconds(config.store.lookup_timeout, DEFAULT_LOOKUP_TIMEOUT),
    )
    .with_source_ttl(seconds(
        config.content.ttl,
        crate::store::catalog_run::DEFAULT_SOURCE_TTL,
    ))
    .with_content_limits(config.content.document_bytes, config.content.cache_bytes)
}

#[allow(clippy::too_many_arguments)]
/// What a page may do with this computer's files, shared by the control channel and the layers that write canoa.cfg.
fn make_files(config: &Config, options: &ServeOptions) -> Arc<control::Files> {
    let files = control::Files::new(
        options.home_dir.clone().or_else(home_from_environment),
        config
            .entries
            .iter()
            .filter(|entry| !entry.working_roots.is_empty())
            .map(|entry| control::EntryRoots {
                peers: entry
                    .peers
                    .as_ref()
                    .map(|peers| peers.iter().map(ToString::to_string).collect()),
                roots: entry.working_roots.clone(),
            })
            .collect(),
        options.config_file.clone(),
        options
            .state_dir
            .as_ref()
            .map(|dir| dir.join("control").join("uploads")),
        control::UploadLimits {
            file_bytes: config
                .control
                .as_ref()
                .map_or(control::DEFAULT_MAX_UPLOAD_BYTES, |c| c.max_upload_bytes),
            total_bytes: config
                .control
                .as_ref()
                .map_or(control::DEFAULT_MAX_UPLOAD_TOTAL, |c| {
                    c.max_upload_total_bytes
                }),
            files: config
                .control
                .as_ref()
                .map_or(control::DEFAULT_MAX_UPLOADS, |c| c.max_uploads),
        },
    )
    .with_openers(config.openers.clone())
    .with_protected(config.protected_paths.clone());
    // The configuration's layers are canoa.cfg's files and what the libraries contribute, as `canoa control` reads them; the one
    // file alone would leave the extensions' defaults, enforced values and daemons' layers out of `config/layers`.
    Arc::new(match &options.account_layers {
        Some(layers) => files.with_store(Arc::new(crate::config_store::LayeredStore::of(layers))),
        None => files,
    })
}

/// The seats a serving counts its runs and its person's sessions in: the ones the caller opened (a runner's), else those of the
/// home's runs when the serving has a home. A database that cannot be opened leaves the serving counting nothing across
/// processes, as before the seats were shared, which the log says once.
fn seats_of(options: &ServeOptions) -> Option<Arc<crate::run::seats::SeatBook>> {
    if let Some(seats) = &options.seats {
        return Some(Arc::clone(seats));
    }
    let home = options.state_dir.as_deref()?;
    match crate::run::seats::SeatBook::open(&crate::run::dir(home), "host", None) {
        Ok(seats) => Some(seats),
        Err(error) => {
            tracing::warn!(
                "the runs' database cannot be opened, so a role's max_concurrent counts only this host's own runs: {error}"
            );
            None
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn build_control_hub(
    config: &Config,
    options: &ServeOptions,
    stopped: &Arc<AtomicBool>,
    trust: &Arc<TrustStore>,
    hosted: &Arc<super::sessions::Hosted>,
    pairing_identity: &Arc<Identity>,
    usage_log: Option<&Arc<crate::usage_log::UsageLog>>,
    telemetry: &Arc<crate::telemetry::Telemetry>,
    secrets: Arc<secrets::Hub>,
    (files, layers): (&Arc<control::Files>, &Arc<crate::layers::Layers>),
    generations: &Arc<crate::generation::Generations>,
    recorded: Arc<history::Store>,
    movers: BTreeMap<String, Arc<kind::Harness>>,
    services: Arc<crate::services::Services>,
    environments: &Arc<crate::environments::Environments>,
    (assist, roles): (Arc<crate::assist::Assist>, &Arc<crate::roles::Hub>),
    state_db: &Arc<crate::host_db::HostDb>,
) -> Result<control::Control, ServeError> {
    // What `[host.disabled]` leaves off is read once, as the rest of `[host]` is; what it names that no library offers is only said.
    crate::disabled::install(config.disabled.clone());
    if !config.disabled.is_empty() {
        config
            .disabled
            .warn_unknown(&crate::control::providers::pairs(config));
    }
    let kept = control::Control::open(
        options
            .state_dir
            .as_ref()
            .map(|dir| dir.join("control"))
            .as_deref(),
        config
            .control
            .as_ref()
            .map_or(control::DEFAULT_MAX_RECORDS, |c| c.max_records),
        config
            .control
            .as_ref()
            .map_or(control::DEFAULT_MAX_RECORD_BYTES, |c| c.max_record_bytes),
        config
            .entries
            .iter()
            .filter(|entry| entry.worktrees && !entry.working_roots.is_empty())
            .map(|entry| control::EntryRoots {
                peers: entry
                    .peers
                    .as_ref()
                    .map(|peers| peers.iter().map(ToString::to_string).collect()),
                roots: entry.working_roots.clone(),
            })
            .collect(),
    )
    .map_err(ServeError::Control)?;
    let caches = Arc::new(store_caches(config, options.state_dir.as_deref()));
    let kept = kept.with_caches(Arc::clone(&caches));
    let kept = if options.supervised {
        kept.with_stop(Arc::clone(stopped))
    } else {
        kept
    };
    let kept = kept
        .with_index(crate::store::index::StoreIndex::new(
            options
                .state_dir
                .as_ref()
                .map(|dir| dir.join("cache").join("store")),
            config.store.index_ttl.map_or(
                crate::store::index::DEFAULT_TTL,
                core::time::Duration::from_secs,
            ),
            config
                .store
                .index_cache_bytes
                .unwrap_or(crate::store::index::DEFAULT_CACHE_BYTES),
        ))
        .with_registry(control::Registry::new(
            options
                .state_dir
                .as_ref()
                .map(|dir| dir.join("cache").join("contents")),
        ))
        .with_overlays(
            control::Overlays::new(
                options
                    .config_file
                    .as_ref()
                    .and_then(|file| file.parent())
                    .map(|dir| dir.join("overlays")),
                control::OverlayLimits {
                    max_plans: config
                        .control
                        .as_ref()
                        .map_or(control::DEFAULT_MAX_OVERLAY_PLANS, |c| c.max_overlay_plans),
                    plan_time: core::time::Duration::from_secs(
                        config
                            .control
                            .as_ref()
                            .map_or(control::DEFAULT_OVERLAY_PLAN_SECONDS, |c| {
                                c.overlay_plan_seconds
                            }),
                    ),
                    ..control::OverlayLimits::default()
                },
            )
            .with_skill_folders(config.store.skill_folders.clone()),
        )
        .with_extensions(control::ExtensionInstall::new(
            options.state_dir.as_ref().map(|dir| dir.join("extensions")),
        ))
        .with_assist(assist)
        .with_terminals(
            crate::terminal::Terminals::new(
                config.shell.clone(),
                options.home_dir.clone().or_else(home_from_environment),
            )
            .in_environments(Arc::clone(environments)),
        )
        .with_shells(crate::shells::Plan::new(
            config.shell.clone(),
            config
                .entries
                .iter()
                .filter_map(|entry| match &entry.kind {
                    EntryKind::Harness { harness, .. } => Some(crate::shells::AgentShell {
                        entry: entry.name.clone(),
                        harness: harness.clone(),
                        own: entry.shell.clone(),
                    }),
                    _ => None,
                })
                .collect(),
        ))
        .with_files(Arc::clone(files));
    let kept = kept
        .with_worktree_limits(config.worktrees)
        .with_trust(Arc::clone(trust))
        .with_sessions(control::RunningSessions(Arc::clone(hosted) as _));
    let kept = match &options.state_dir {
        Some(home) => kept.with_pairing(control::hosting::Pairing {
            identity: Arc::clone(pairing_identity),
            home: home.clone(),
        }),
        None => kept,
    };
    let kept = match usage_log {
        Some(log) => kept.with_usage(Arc::clone(log)),
        None => kept,
    };
    let kept = kept
        .with_telemetry(Arc::clone(telemetry))
        .with_sealer(control::Sealer::new(Arc::clone(&secrets), options.ask_wait))
        .with_roles(Arc::clone(roles))
        .with_history(control::Moves {
            store: Arc::clone(&recorded),
            targets: movers.clone(),
            homes: control::Homes::of_this_computer(),
        });
    if let (Some(layers), Some(home)) = (&options.account_layers, &options.state_dir) {
        roles.attach(Arc::new(crate::roles::hub::HostBacking {
            moves: Arc::new(control::Moves {
                store: recorded,
                targets: movers,
                homes: control::Homes::of_this_computer(),
            }),
            layers: layers.clone(),
            home: home.clone(),
            usage: usage_log.cloned(),
        }));
    }
    let kept = match (&options.account_layers, &options.state_dir) {
        (Some(layers), Some(home)) => kept.with_accounts(control::accounts::Accounts::new(
            layers.clone(),
            home.clone(),
            secrets,
            options.ask_wait,
            portal_of(options).is_some(),
        )),
        // A run's serving keeps no state of its own: its accounts are the home's, and its accounts and roles the configuration it
        // serves, which it never writes, so it is given no file.
        (_, None) => match &options.accounts_home {
            Some(home) => kept.with_accounts(
                control::accounts::Accounts::new(
                    crate::config::Layers::from_files(Vec::new()),
                    home.clone(),
                    secrets,
                    options.ask_wait,
                    false,
                )
                .with_config(config.clone()),
            ),
            None => kept,
        },
        _ => kept,
    };
    let kept = match &options.account_layers {
        Some(layers) => kept.with_schedules(crate::schedules::Schedules::new(
            layers.clone(),
            Arc::clone(state_db),
        )),
        None => kept,
    };
    let kept = kept.with_assistant(Arc::new(crate::assistant::Assistant::new(Arc::clone(
        state_db,
    ))));
    // The stores are given or built without extensions: the ones of the generation in force are added to them as it changes.
    let kept = kept
        .with_services(services)
        .with_layers(Arc::clone(layers))
        .with_generations(Arc::clone(generations));
    Ok(match &options.programs {
        Some((programs, providers)) => kept.with_stores(
            control::Stores::new(Arc::clone(programs), providers.clone()).with_caches(caches),
        ),
        None => kept,
    })
}

impl Serving {
    /// Binds every entry of `config` on its loopback address, proving peers with `identity`, by its method, against `store`.
    /// Nothing is accepted until [`Serving::run`].
    ///
    /// # Errors
    ///
    /// [`ServeError::NothingToServe`] for a configuration with no entry, unless the options allow it;
    /// [`ServeError::Listen`] for an address that cannot be bound.
    pub fn bind(
        config: &Config,
        identity: Identity,
        store: TrustStore,
        options: &ServeOptions,
    ) -> Result<Self, ServeError> {
        let started = std::time::Instant::now();
        canoa::policy::install(Arc::clone(&config.policy));
        // What the host serves of its libraries is one numbered generation, which an installed extension makes the next of.
        let generations = crate::generation::Generations::new(config);
        tracing::debug!(
            elapsed_ms = started.elapsed().as_millis(),
            "startup libraries collected"
        );
        // A run's serving has no state of its own: what its services keep (the asks its agent leaves) is the home's.
        let lent = options
            .state_dir
            .is_none()
            .then(|| options.accounts_home.clone())
            .flatten();
        let of_run = lent.is_some();
        let host_services = Arc::new(
            crate::services::HostServices::following(
                config,
                options.account_layers.clone(),
                options.state_dir.clone(),
                Arc::clone(&generations),
            )
            .keeping_files_in(lent),
        );
        // The secrets extensions and settings name by id are the ones this host's store holds. A route may name one, so the store
        // is named before the host's route is opened.
        crate::stored_secrets::install(host_services.clone());
        crate::network::install(config, &generations, config_store_of(options)).map_err(
            |error| ServeError::Network {
                what: error.to_string(),
            },
        )?;
        crate::reach::install_secret_access(config);
        // The agents the harness starts in this process are found on this process's PATH and in the Store's runtimes.
        crate::sources::set_verify_copies(config.store.verify_copies.unwrap_or(false));
        coqui_acp_harness::set_program_dirs(crate::sources::program_dirs);
        let adapted;
        let config = match &options.portal {
            Some(sockets) => {
                adapted = crate::portal_link::adapt(config, sockets)?;
                &adapted
            }
            None => match config.web.as_ref().and_then(|_| with_page_control(config)) {
                Some(served) => {
                    adapted = served;
                    &adapted
                }
                None => config,
            },
        };
        if let Some(home) = &options.state_dir {
            crate::scripts::use_home(home);
        }
        let items = crate::profile::ItemSet::following(Arc::clone(&generations));
        let mut sources = if options.local_sources {
            sources::entries(config)
        } else {
            Vec::new()
        };
        if let Some(sockets) = portal_of(options) {
            for source in &mut sources {
                source.entry.local = false;
                source.entry.listen = Listen::Pipe(sockets.entry(&source.entry.name)?);
            }
        }
        let controlled = config
            .control
            .as_ref()
            .is_some_and(|control| control.listen.is_some());
        // The browser's door is something to serve by itself: with no agent yet, a person pairs and drives through it.
        let door_only = config.entries.is_empty()
            && sources.is_empty()
            && !controlled
            && !options.nothing_to_serve;
        let has_door =
            config.native.enabled && options.state_dir.is_some() && options.portal.is_none();
        if door_only && !has_door {
            return Err(ServeError::NothingToServe);
        }
        let store = Arc::new(store);
        let dialer = identity.clone();
        let pairing_identity = Arc::new(identity.clone());
        let secrets = secrets::Hub::new(&identity, &store);
        secrets.vault().configure_following(
            secrets::catalog::Catalog::following(
                Arc::clone(&generations),
                options.state_dir.as_deref(),
            ),
            secrets::settings::source_of(options.config_file.clone()),
        );
        if let Some(home) = &options.state_dir {
            secrets.vault().set_home(home);
        }
        let files = make_files(config, options);
        let layers = Arc::new(crate::layers::Layers::new(
            crate::layers::HostLayers::following(
                Arc::clone(&secrets),
                secrets::seam::Seam::new(Arc::clone(secrets.vault()), Arc::clone(&files)),
                delegate::BridgeCommand::new(&options.provider_program, &options.program_args),
                Arc::clone(&generations),
            ),
        ));
        let method = bind_proof(identity, &store, options)?;
        let accounts = bind_accounts_and_boxes(config, options)?;
        // The daemons the loaded libraries declare start now that they are loaded.
        let ground = crate::setup::HostGround::new(
            host_services.clone(),
            Some(Arc::clone(secrets.vault())),
            accounts.clone(),
        );
        // A standalone run's serving starts none: the host that holds the home keeps them.
        let daemons = if options.without_daemons {
            crate::daemons::Supervisor::idle(host_services.clone(), ground.clone())
        } else {
            crate::daemons::Supervisor::of_host(host_services.clone(), ground.clone())
        };
        ground.watching(&daemons);
        let setup = crate::setup::Setup::new(ground);
        // The host's own state: in the home, or in memory for a run that keeps none or a file that cannot be used.
        let state_db = crate::host_db::HostDb::kept(options.state_dir.as_deref());
        let services = Arc::new(crate::services::Services::following(
            host_services.clone(),
            Arc::clone(&generations),
            Arc::clone(&state_db),
        ));
        let usage_log = options.state_dir.as_ref().map(|home| {
            Arc::new(crate::usage_log::UsageLog::open_in(
                crate::usage_log::dir_of(home),
                config.usage.keep_days,
                crate::usage_splice::unix_now(),
                Arc::clone(&state_db),
            ))
        });
        if let (Some(log), Some(_)) = (&usage_log, &options.state_dir) {
            // The limits follow canoa.cfg as it changes, so a limit made in Settings reaches the next turn.
            let layers = options.account_layers.clone();
            crate::limits::Limits::open(
                log,
                Some(Arc::clone(&state_db)),
                crate::limits::Table::of(config),
                Box::new(move || {
                    let config = crate::config::Config::load_layers(layers.as_ref()?).ok()?;
                    Some(crate::limits::Table::of(&config))
                }),
            );
        }
        let telemetry = Arc::new(crate::telemetry::Telemetry::start(
            config,
            options.state_dir.as_deref(),
        ));
        let agents = Arc::new(Mutex::new(Agents::default()));
        let missing_of: BTreeMap<&str, &Vec<String>> = sources
            .iter()
            .map(|source| (source.entry.name.as_str(), &source.missing))
            .collect();
        let mut state = BindState {
            config,
            options,
            items: &items,
            accounts: accounts.as_ref(),
            usage_log: usage_log.clone(),
            telemetry: Arc::clone(&telemetry),
            agents: Arc::clone(&agents),
            library_readers: None,
            registry: Registry::new(),
            listeners: Vec::new(),
            local_only: Vec::new(),
            listening: Vec::new(),
            movers: BTreeMap::new(),
            missing_of,
            roles: crate::roles::Hub::new(),
            services: Arc::clone(&services),
        };
        // Said here, for `serve` and for a run's runner alike, since a session only reports it to its client.
        for problem in super::profile_problems(config) {
            tracing::warn!(
                entry = problem.entry,
                profile = problem.profile,
                "{}",
                problem.why
            );
        }
        for entry in config
            .entries
            .iter()
            .chain(sources.iter().map(|source| &source.entry))
        {
            bind_entry(&mut state, entry)?;
        }
        bind_control_entry(&mut state)?;
        let delegation = Delegation::start(
            &config.delegate,
            delegate::BridgeCommand::new(&options.provider_program, &options.program_args),
        );
        let recorded = Arc::new(history::Store::following(
            options.state_dir.clone(),
            config.history.clone(),
            Arc::clone(&generations),
        ));
        if config.keep_awake {
            tracing::info!("non-default: settings.power.keep_awake is true");
        }
        if config.max_message_bytes != crate::config::DEFAULT_MAX_MESSAGE_BYTES {
            tracing::info!(
                "non-default: host.max_message_bytes is {}, default {}",
                config.max_message_bytes,
                crate::config::DEFAULT_MAX_MESSAGE_BYTES
            );
        }
        let stopped = Arc::new(AtomicBool::new(false));
        let trust = Arc::clone(&store);
        let kept = options
            .state_dir
            .as_ref()
            .map(|dir| Arc::new(kept::Kept::new(dir.join("shared_sessions"))));
        let lasting = Arc::new(kept::Lasting::default());
        if let Some((entry, session)) = crate::assistant::kept_session(&state_db) {
            lasting.hold(&entry, &session);
        }
        if let Some(kept) = &kept {
            kept.sweep(
                &config
                    .entries
                    .iter()
                    .chain(sources.iter().map(|source| &source.entry))
                    .filter(|entry| entry.shared && entry.shared_keep_log)
                    .map(|entry| (entry.name.clone(), entry.shared_idle))
                    .collect(),
                &lasting,
            );
        }
        let hosted = Arc::new(
            super::sessions::Hosted::new(method.peer_id(), kept).with_lasting(Arc::clone(&lasting)),
        );
        let office_dir = options.state_dir.as_ref().map(|dir| dir.join("office"));
        let assist_started = std::time::Instant::now();
        let assist = crate::assist::Assist::of(
            config,
            options
                .account_layers
                .as_ref()
                .zip(options.state_dir.as_deref()),
        );
        tracing::debug!(
            elapsed_ms = assist_started.elapsed().as_millis(),
            "startup assist built"
        );
        let knowledge = crate::layers::HostKnowledge::new(
            &config.kb,
            options.state_dir.clone(),
            delegate::BridgeCommand::new(&options.provider_program, &options.program_args),
            Arc::clone(&assist),
            crate::kb_providers::FollowingProviders::new(Arc::clone(&generations)),
        );
        layers.host().serve_knowledge(Arc::clone(&knowledge));
        let environments =
            crate::environments::Environments::following(config, Arc::clone(&generations));
        crate::reach::install(Arc::clone(&environments), config.reach);
        let (notices, run_record) = bind_notices(
            config,
            options,
            services.handle(),
            &telemetry,
            &generations,
            &state_db,
        );
        // A run's agent tells nobody of what it leaves: the home's host, when one serves, finds it there and does.
        if !of_run {
            host_services.tell(Arc::clone(&notices));
        }
        if let Some(rules) = usage_log.as_ref().and_then(|log| log.rules()) {
            rules.announce_to(Arc::new(crate::limits::Notices(Arc::clone(&notices))));
        }
        let seats = seats_of(options);
        let moves = Arc::new(control::Moves {
            store: Arc::clone(&recorded),
            targets: state.movers.clone(),
            homes: control::Homes::of_this_computer(),
        });
        let control = build_control_hub(
            config,
            options,
            &stopped,
            &trust,
            &hosted,
            &pairing_identity,
            usage_log.as_ref(),
            &telemetry,
            Arc::clone(&secrets),
            (&files, &layers),
            &generations,
            recorded.clone(),
            state.movers,
            Arc::clone(&services),
            &environments,
            (Arc::clone(&assist), &state.roles),
            &state_db,
        )?
        .with_notices(Arc::clone(&notices))
        .with_setup(Arc::clone(&setup))
        .with_seats(seats.clone());
        let mut serving = Self {
            shared: Arc::new(Shared {
                daemons,
                setup,
                setup_watched: AtomicBool::new(false),
                daemon_wait: core::time::Duration::from_secs(config.daemon_wait_seconds),
                roles: Arc::clone(&state.roles),
                way_in: Default::default(),
                services: Arc::clone(&services),
                telemetry,
                history: recorded,
                moves,
                secrets,
                layers,
                store_tools: store_mcp::Hub::new(
                    config.store.tools.unwrap_or(true),
                    delegate::BridgeCommand::new(&options.provider_program, &options.program_args),
                ),
                assist,
                env_tools: crate::environments::hub::Hub::new(
                    Arc::clone(&environments),
                    delegate::BridgeCommand::new(&options.provider_program, &options.program_args),
                    config.protected_paths.as_deref(),
                ),
                client_tools: client_tools::Hub::new(delegate::BridgeCommand::new(
                    &options.provider_program,
                    &options.program_args,
                )),
                hosted,
                of_run,
                max_line: config.max_message_bytes,
                mcp_list: config.mcp_list,
                keep_awake: crate::awake::KeepAwake::new(config.keep_awake),
                notices,
                run_record,
                seats,
                activity: Arc::clone(crate::activity::ledger()),
                _awake: config
                    .keep_awake
                    .then(|| crate::activity::ledger().hold_own(crate::activity::kind::AWAKE)),
                control_grants: config
                    .control
                    .as_ref()
                    .map(|settings| settings.grants.clone())
                    .unwrap_or_default(),
                control_everyone: portal_of(options).is_some().then(|| {
                    control::Grant::all()
                        .into_iter()
                        .filter(|grant| {
                            !matches!(
                                grant,
                                control::Grant::Discover
                                    | control::Grant::Services
                                    | control::Grant::ServicesSetup
                                    | control::Grant::Asks
                            )
                        })
                        .collect()
                }),
                admitted: Arc::new(Mutex::new(match (&office_dir, &config.web) {
                    (Some(_), Some(web)) if web.office && web.office_local => {
                        read_admitted(&state_db, web.office_secret, &store)
                    }
                    _ => BTreeSet::new(),
                })),
                page_grants: page_grants(config, &services),
                own_keys: options
                    .state_dir
                    .as_ref()
                    .map(|_| crate::own::OwnKeys::of(Arc::clone(&state_db))),
                office_dir,
                state_db: Arc::clone(&state_db),
                method,
                store,
                registry: state.registry,
                unproven: Gate::new(super::MAX_UNPROVEN),
                linking: AtomicUsize::new(0),
                linked: AtomicU32::new(1),
                agents,
                ending: Mutex::new(()),
                warm: state.config.warm,
                memory_short: AtomicBool::new(false),
                stopped,
                program_args: options.program_args.clone(),
                launcher: options.provider_program.as_os_str().to_owned(),
                portal_uid: options.portal.as_ref().map(|sockets| sockets.uid),
                control: Arc::new(control),
                delegation,
            }),
            listeners: state.listeners,
            local_only: state.local_only,
            listening: state.listening,
            unused_limit: None,
            door: None,
            link: None,
            portal_link: None,
            threads: Vec::new(),
        };
        serving
            .shared
            .store_tools
            .serve_with(Arc::new(control::ToolsBackend(Arc::clone(
                &serving.shared.control,
            ))));
        // A service a library brings later is offered to the connections opened after it.
        let followed = Arc::clone(&services);
        serving
            .shared
            .store_tools
            .serve_extras_from(Arc::new(move || followed.extras()));
        // It ends by itself when the host drops its control.
        serving.threads.extend(serving.shared.control.keep_fresh());
        // A book given to this serving is its giver's to renew.
        if options.seats.is_none()
            && let Some(seats) = &serving.shared.seats
        {
            let renewing = seats.renew_in_background(Arc::clone(&serving.shared.stopped));
            serving.threads.extend(renewing);
        }
        serving.shared.control.look_at_overlays();
        serving.door = serving.open_door(config, options);
        if door_only && serving.door.is_none() {
            return Err(ServeError::NothingToServe);
        }
        // What a service hands a session, and opens one, goes through the host's own way in.
        host_services.hold_sessions(Arc::new(super::sessions::Port {
            local: serving.way_in(),
            usage: usage_log.as_ref().map(Arc::downgrade),
        }));
        serving.link = serving.open_link(options);
        serving.attach_delegation(config, dialer, usage_log);
        // Only the host that keeps the home's state has services that act on their own.
        if options.state_dir.is_some() {
            services.serving();
        }

        if let Some(sockets) = &options.portal {
            let peer = serving.shared.method.peer_id().to_string();
            let method_name = serving.method().name();
            let index = crate::portal_link::index_of(&peer, method_name, &serving.listening);
            let introduction = Arc::new(crate::portal_link::introduction::Introduction::new(
                Arc::clone(&serving.shared.store),
                serving.shared.own_keys.clone(),
                index,
                Arc::clone(&serving.shared.activity),
            ));
            crate::portal_link::serve_socket(
                sockets,
                config.max_message_bytes,
                &introduction,
                Arc::clone(&serving.shared.stopped),
            )?;
            serving.portal_link = crate::portal_link::serve_link(
                sockets,
                config.max_message_bytes,
                &introduction,
                Arc::clone(&serving.shared.stopped),
            )?;
        }
        Ok(serving)
    }

    /// Binds the pipe `canoa link` reaches this host on, in the home, when it has one and is no portal's. A pipe that cannot
    /// be bound is logged and left out: the host serves without it.
    fn open_link(&self, options: &ServeOptions) -> Option<LinkDoor> {
        let home = options.state_dir.as_ref()?;
        if options.portal.is_some() {
            return None;
        }
        LinkDoor::bind(home, self.local())
            .inspect_err(|why| tracing::warn!("canoa link cannot reach this host: {why}"))
            .ok()
    }

    /// What the native door proves by when the listeners' method is not Noise, the only one the browser extension pairs
    /// with: the home's Noise key, which the secret prompts of a connection through the door are then bound with too.
    fn door_proof(
        &self,
        home: &std::path::Path,
        options: &ServeOptions,
    ) -> Result<Option<Proof>, String> {
        if self.method() == Method::Noise {
            return Ok(None);
        }
        let identity = crate::home::Home::at(home)
            .noise_identity()
            .map_err(|error| error.to_string())?;
        self.shared.secrets.also_prove_with(&identity);
        bind_proof(identity, &self.shared.store, options)
            .map(Some)
            .map_err(|error| error.to_string())
    }

    /// Binds the native door in the home, when the configuration and the options leave one. A door that cannot be bound is
    /// logged and left out: the host serves its entries without it.
    fn open_door(&self, config: &Config, options: &ServeOptions) -> Option<Door> {
        let home = options.state_dir.as_ref()?;
        if !config.native.enabled || options.portal.is_some() {
            return None;
        }
        let name = match crate::native::door_name(home) {
            Ok(name) => name,
            Err(error) => {
                tracing::warn!(
                    "the native door has no name, so a browser cannot reach this host: {error}"
                );
                crate::native::note_door(
                    &self.shared.state_db,
                    Some(&format!("the door for browsers has no name: {error}")),
                );
                return None;
            }
        };
        let listener = match pipe::Listener::bind(&name) {
            Ok(listener) => listener,
            Err(error) => {
                tracing::warn!(
                    "the native door could not be opened, so a browser cannot reach this host: {error}"
                );
                crate::native::note_door(
                    &self.shared.state_db,
                    Some(&format!(
                        "the door for browsers could not be opened: {error}"
                    )),
                );
                return None;
            }
        };
        let proof = match self.door_proof(home, options) {
            Ok(proof) => proof,
            Err(error) => {
                tracing::warn!(
                    "the native door has no key, so a browser cannot reach this host: {error}"
                );
                crate::native::note_door(
                    &self.shared.state_db,
                    Some(&format!("the door for browsers has no key: {error}")),
                );
                return None;
            }
        };
        crate::native::note_door(&self.shared.state_db, None);
        let served = self.local().served;
        let entries: Vec<super::door::HelloEntry<'_>> = self
            .listening
            .iter()
            .filter(|listening| listening.kind != "control")
            .map(|listening| super::door::HelloEntry {
                name: &listening.name,
                label: listening.title.as_deref().unwrap_or(&listening.name),
                kind: listening.kind,
                local: listening.local,
                keeps_own_mcp: served
                    .iter()
                    .find(|served| served.name == listening.name)
                    .is_none_or(|served| served.keeps_own_mcp()),
            })
            .collect();
        let mut hello = serde_json::json!({
            "name": "Canoa",
            "version": env!("CARGO_PKG_VERSION"),
            "peer": proof.as_ref().map_or_else(|| self.peer(), Proof::peer_id).to_string(),
            "method": proof.as_ref().map_or_else(|| self.method(), Proof::method).name(),
            "entries": entries,
            "control": true,
        });
        if let (Some(claim), Some(web)) = (
            hello.as_object_mut(),
            config.web.as_ref().and_then(super::door::web_origin),
        ) {
            claim.insert("web".to_owned(), web.into());
        }
        if let (Some(claim), Some(names)) = (
            hello.as_object_mut(),
            crate::native::this_computer().as_object(),
        ) {
            claim.extend(
                names
                    .iter()
                    .map(|(key, value)| (key.clone(), value.clone())),
            );
        }
        let control = Arc::new(Served {
            name: control::NAME.to_owned(),
            restricted: false,
            delegable: false,
            run: Run::Control {
                grants: IndexMap::new(),
                everyone: Some(config.native.control.clone()),
                own_keys: false,
            },
            running: Gate::new(crate::config::DEFAULT_MAX_PEERS),
            keep: None,
            environment: None,
        });
        let tools = Arc::new(Served {
            name: client_tools::NAME.to_owned(),
            restricted: false,
            delegable: false,
            run: Run::Tools {
                grants: config.native.control.clone(),
            },
            running: Gate::new(crate::config::DEFAULT_MAX_PEERS),
            keep: None,
            environment: None,
        });
        Some(Door::new(
            listener,
            proof.map(Arc::new),
            hello,
            self.local().served,
            (control, tools),
            config
                .web
                .as_ref()
                .is_some_and(|web| web.office && web.office_local),
        ))
    }

    /// Gives the delegation the agents this host serves and the way to open one for a task.
    /// The host's way in as what outlives a caller holds it: weakly, so that it ends with the host. Taken once every entry is
    /// bound.
    fn way_in(&self) -> alloc::sync::Weak<super::Local> {
        Arc::downgrade(self.shared.way_in.get_or_init(|| Arc::new(self.local())))
    }

    fn attach_delegation(
        &self,
        config: &Config,
        identity: Identity,
        usage: Option<Arc<crate::usage_log::UsageLog>>,
    ) {
        let served = self.local().served;
        let mut agents: Vec<delegate::Source> = self
            .listening
            .iter()
            .filter(|listening| listening.kind == "agent")
            .map(|listening| delegate::Source {
                name: listening.name.clone(),
                title: listening.title.clone(),
                harness: listening.harness.clone(),
                roots: served
                    .iter()
                    .find(|served| served.name == listening.name)
                    .and_then(|served| match &served.run {
                        Run::Agent { scope, .. } => Some(scope.roots().to_vec()),
                        _ => None,
                    })
                    .unwrap_or_default(),
                accounts: match config.entry(&listening.name).map(|entry| &entry.kind) {
                    Some(EntryKind::Harness { accounts, .. }) => accounts.clone(),
                    _ => Vec::new(),
                },
                profiles: match config.entry(&listening.name).map(|entry| &entry.kind) {
                    Some(
                        EntryKind::Agent { profiles, .. } | EntryKind::Harness { profiles, .. },
                    ) => profiles
                        .iter()
                        .map(|name| {
                            let loadouts = config
                                .profiles
                                .get(name)
                                .map(|profile| profile.loadouts.keys().cloned().collect())
                                .unwrap_or_default();
                            (name.clone(), loadouts)
                        })
                        .collect(),
                    _ => Vec::new(),
                },
                missing: listening.missing.clone(),
                remote: None,
            })
            .collect();
        agents.extend(config.remote_agents.iter().map(|agent| delegate::Source {
            name: agent.name.clone(),
            title: agent.title.clone(),
            harness: None,
            roots: Vec::new(),
            accounts: Vec::new(),
            profiles: Vec::new(),
            missing: Vec::new(),
            remote: Some(delegate::Remote {
                url: agent.url.clone(),
                peer: agent.peer,
                source: agent.source.clone(),
            }),
        }));
        let host = Arc::new(DelegationHost {
            shared: Arc::downgrade(&self.shared),
            way_in: self.way_in(),
            agents,
            identity,
            usage,
        });
        // The harness backends of the assist service open agents the way a task does, whether or not tasks are on.
        self.shared.assist.attach_host(host.clone());
        self.shared.roles.opener(host.clone());
        if let Some(delegation) = &self.shared.delegation {
            delegation.attach(host);
        }
    }
}

#[cfg(test)]
mod store_caches_tests {
    use core::time::Duration;

    use super::*;

    fn times(text: &str) -> [Duration; 6] {
        let config = Config::from_str_in(text, std::path::Path::new(".")).expect("parses");
        store_caches(&config, None).times()
    }

    #[test]
    fn the_times_are_canoa_cfgs_and_the_defaults_are_an_hour_and_five_minutes() {
        let minutes = |each: u64| Duration::from_secs(each * 60);
        assert_eq!(
            times(""),
            [
                minutes(60),
                minutes(5),
                minutes(5),
                minutes(5),
                Duration::from_secs(10),
                Duration::from_secs(15)
            ]
        );
        assert_eq!(
            times(
                "[host.store]\nlatest_ttl = 7200\nmodels_ttl = 10\ncatalog_ttl = 20\nrefresh_every = 0\nconnect_timeout = 3\nlookup_timeout = 4\n"
            ),
            [
                Duration::from_secs(7200),
                Duration::from_secs(10),
                Duration::from_secs(20),
                Duration::ZERO,
                Duration::from_secs(3),
                Duration::from_secs(4)
            ]
        );
    }
}

#[cfg(test)]
mod policy_tests {
    use super::*;
    use canoa::policy::{Fact, Policy};

    /// Judged at an address kept for documentation, with no listener.
    fn everywhere(policy: &Policy) -> Result<(), ServeError> {
        let bound = "192.0.2.1:7801".parse().expect("address");
        judge_beyond_loopback("wide", "agents", bound, policy)
    }

    #[test]
    #[cfg_attr(
        windows,
        ignore = "listens beyond loopback, which makes Windows Firewall ask on the screen"
    )]
    fn an_entry_bound_beyond_loopback_is_judged() {
        let refusing = Policy::shipped().with(
            Fact::PlainWebsocket,
            coqui_builder::Rule::new(coqui_builder::Expect::Equal("false".into())).refusing(),
        );
        let listen = Listen::Address("0.0.0.0:0".parse().expect("address"));
        let bound = bind_listen("wide", "agents", &listen, &[], None, &refusing, &[]).map(|_| ());
        assert!(matches!(bound, Err(ServeError::Policy { .. })), "{bound:?}");
    }

    #[test]
    fn a_listener_beyond_loopback_is_reported_by_the_shipped_policy_and_stopped_by_a_rule_that_refuses()
     {
        everywhere(&Policy::shipped()).expect("the shipped policy only reports it");
        let refusing = Policy::shipped().with(
            Fact::PlainWebsocket,
            coqui_builder::Rule::new(coqui_builder::Expect::Equal("false".into())).refusing(),
        );
        let Err(ServeError::Policy { entry, what }) = everywhere(&refusing) else {
            panic!("the rule refuses a listener beyond loopback");
        };
        assert_eq!(entry, "wide");
        for part in [
            "policy default",
            "network.plain_websocket",
            "host.agents.wide.listen",
        ] {
            assert!(what.contains(part), "{what}");
        }
        everywhere(&Policy::shipped().without(Fact::PlainWebsocket)).expect("no expectation");
    }

    #[test]
    fn a_listener_on_loopback_meets_every_rule() {
        let refusing = Policy::shipped().with(
            Fact::PlainWebsocket,
            coqui_builder::Rule::new(coqui_builder::Expect::Equal("false".into())).refusing(),
        );
        let listen = Listen::Address("127.0.0.1:0".parse().expect("address"));
        bind_listen("near", "agents", &listen, &[], None, &refusing, &[]).expect("loopback");
    }
}
