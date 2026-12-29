//! Environments: the places an agent works, as the providers of the `environment` kind offer them. Nothing here names a kind of
//! environment: the host's own machine (`here`) is a provider of this kind that the host carries, and every other is a provider a
//! bundled library or an extension adds, configured by a table of canoa.cfg (`[host.environments.NAME]`: `kind`, the provider's id,
//! and the settings it takes).
//!
//! A session uses an environment in three ways, which can be combined and which a client asks for in `initialize`'s `_meta`
//! ([`META`]): the agent **runs** in it (its program is started through the environment's spawner), its standard file and terminal
//! tools are **served** from it (the host answers the ACP client methods `fs/*` and `terminal/*` itself), or it is **offered as
//! tools** (one MCP server per environment). What an environment may do is what it declares and what it grants; the host adds no
//! limit of its own. The ways themselves, and the take-over of an agent's own tools, are `coqui-acp-env`'s: what is here is the
//! catalog the configuration names, the policy that decides each call, and how the tool servers are reached.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "the catalog is the host's"
)]

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use coqui_acp_api::guatiao::library::Registry;
use coqui_acp_api::guatiao::{Alloc, FromValue};
use coqui_acp_env::{Env, Limits, ProcessVariables};
use indexmap::IndexMap;
use serde_json::{Map, Value};

use crate::config::{Config, EnvironmentConfig};
use crate::generation::Generations;

pub(crate) mod agent;
pub(crate) mod contribute;
pub(crate) mod folder;
pub(crate) mod hub;
pub(crate) mod lookup;
pub(crate) mod observe;
mod person;
mod places;
pub(crate) mod policy;

pub(crate) use hub::{Envs, attach};

/// The name of the automatic environment: this computer, where the host runs.
pub(crate) const HERE: &str = "here";

/// The id of the provider of this computer: `agentic-host-bohio`'s `local`, which the host carries.
const LOCAL_KIND: &str = "local";

/// The `_meta` key of `initialize` that says how the connection's sessions use environments:
/// `{"run": NAME, "serve": NAME, "tools": [NAME, ...]}`, each part optional.
pub(crate) const META: &str = "dev.boriken.canoa/environments";

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The origin of the providers the host carries.
pub(crate) const BUILT_IN: &str = "built-in";

/// One provider of the `environment` kind a registry offers.
struct Offered {
    registry: Arc<Registry>,
    origin: String,
    key: String,
    id: String,
}

/// One kind of environment a library offers, as a page lists it to add one.
pub(crate) struct Kind {
    /// The provider's id, which a table's `kind` names.
    pub(crate) id: String,
    /// Where it comes from: `built-in`, or the name of the table whose library offers it.
    pub(crate) origin: String,
    /// A name for people, when the provider gives one.
    pub(crate) title: Option<String>,
    /// The JSON Schema of its settings and the form that shows them, as the provider describes them.
    pub(crate) schema: Option<crate::forms::Doc>,
    pub(crate) form: Option<crate::forms::Form>,
}

fn to_guatiao(settings: &Map<String, Value>) -> Result<coqui_acp_api::guatiao::Value, String> {
    guatiao_serde::adapt::to_value_in(&Value::Object(settings.clone()), Alloc::rust())
        .map_err(|_| "the settings cannot be read".to_owned())
}

/// The environments of a host: `here`, and the ones canoa.cfg names, each made by the provider its `kind` names the first time it
/// is wanted and kept, so that what an instance holds (a link, a proof) is held once.
pub(crate) struct Environments {
    configured: IndexMap<String, EnvironmentConfig>,
    extensions: Vec<crate::config::Extension>,
    /// Where the providers come from. Libraries are loaded when the first environment that needs one is made: loading a library
    /// costs, so a host that names no environment never does.
    base: Base,
    /// The generation `offered` was found in (none for a fixed set), once it was found.
    found_in: Mutex<Option<Option<u64>>>,
    /// The registry of the provider the host carries, made once.
    built_in: Mutex<Option<Arc<Registry>>>,
    offered: Mutex<Vec<Offered>>,
    live: Mutex<BTreeMap<String, Arc<Env>>>,
    /// `[host] max_message_bytes`: a file read is answered in one message, so it is the longest file the host reads.
    message_bytes: usize,
}

/// Where the providers are found.
enum Base {
    /// The libraries of this configuration's entries and extensions, and the bundled ones.
    Config(Box<Config>),
    /// The libraries of the generation in force when the providers are asked for.
    Following(Arc<Generations>),
    /// Registries already loaded.
    #[cfg(test)]
    Registries(Vec<(String, Arc<Registry>)>),
}

impl core::fmt::Debug for Environments {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_list().entries(self.names()).finish()
    }
}

impl Environments {
    /// The environments of `config`, from the providers of the bundled libraries and of the libraries its entries and extensions load.
    pub(crate) fn of(config: &Config) -> Arc<Self> {
        Self::over(config, Base::Config(Box::new(config.clone())))
    }

    /// The environments of `config`, from the providers of the libraries of the generation in force: a kind an extension installed
    /// into the running host adds is offered from the next lookup, and an environment already made keeps the provider it was made by.
    pub(crate) fn following(config: &Config, generations: Arc<Generations>) -> Arc<Self> {
        Self::over(config, Base::Following(generations))
    }

    fn over(config: &Config, base: Base) -> Arc<Self> {
        Arc::new(Self {
            configured: config.environments.clone(),
            extensions: config.extensions.clone(),
            base,
            found_in: Mutex::new(None),
            built_in: Mutex::new(None),
            offered: Mutex::new(Vec::new()),
            live: Mutex::new(BTreeMap::new()),
            message_bytes: config.max_message_bytes,
        })
    }

    /// The environments `configured` names, made by the built-in provider and by those `registries` offer, each registry as its
    /// origin names it. A provider whose id an earlier one took is left out and logged.
    #[cfg(test)]
    pub(crate) fn from_registries(
        configured: IndexMap<String, EnvironmentConfig>,
        registries: Vec<(String, Registry)>,
        message_bytes: usize,
    ) -> Arc<Self> {
        Arc::new(Self {
            configured,
            extensions: Vec::new(),
            base: Base::Registries(
                registries
                    .into_iter()
                    .map(|(name, registry)| (name, Arc::new(registry)))
                    .collect(),
            ),
            found_in: Mutex::new(None),
            built_in: Mutex::new(None),
            offered: Mutex::new(Vec::new()),
            live: Mutex::new(BTreeMap::new()),
            message_bytes,
        })
    }

    /// The registry of the provider the host carries, made the first time.
    fn built_in(&self) -> Option<Arc<Registry>> {
        let mut held = lock(&self.built_in);
        if held.is_none() {
            let mut registry = Registry::new(canoa::brand::PROGRAM, env!("CARGO_PKG_VERSION"));
            let accepted = registry
                .register_local(
                    "agentic-host-bohio-local",
                    agentic_host_bohio::local::library,
                )
                .is_ok_and(|loading| loading.loaded().is_some());
            if accepted {
                *held = Some(Arc::new(registry));
            } else {
                tracing::warn!("the built-in environments are not offered");
            }
        }
        held.clone()
    }

    /// The libraries the tables of canoa.cfg name for themselves, after the host's.
    fn add_own(&self, registries: &mut Vec<(String, Arc<Registry>)>) {
        for (name, environment) in &self.configured {
            let Some(origin) = &environment.origin else {
                continue;
            };
            let checked = crate::generation::Checked::configured(origin, &self.extensions);
            match crate::generation::open(&checked) {
                Ok(registry) => registries.push((name.clone(), registry)),
                Err(why) => {
                    tracing::warn!(environment = name, "its provider is not loaded: {why}");
                }
            }
        }
    }

    /// Finds the providers: once for a fixed set of libraries, and again the first time after the generation in force changed for
    /// a host that follows them.
    fn load(&self) {
        let epoch = match &self.base {
            Base::Following(generations) => Some(generations.current().epoch()),
            _ => None,
        };
        let mut found_in = lock(&self.found_in);
        if found_in.is_some_and(|seen| seen >= epoch) {
            return;
        }
        let registries = match &self.base {
            Base::Config(config) => {
                let mut registries = crate::control::providers::loaded(config).to_vec();
                self.add_own(&mut registries);
                registries
            }
            Base::Following(generations) => {
                let mut registries = generations.current().libraries().to_vec();
                self.add_own(&mut registries);
                registries
            }
            #[cfg(test)]
            Base::Registries(registries) => registries.clone(),
        };
        let mut found: Vec<(String, Arc<Registry>)> = Vec::new();
        if let Some(built_in) = self.built_in() {
            found.push((BUILT_IN.to_owned(), built_in));
        }
        found.extend(registries);
        let mut offered: Vec<Offered> = Vec::new();
        for (origin, registry) in found {
            let keys: Vec<String> = registry
                .offers::<dyn agentic_host::Environment>()
                .filter_map(|offer| offer.key().map(str::to_owned))
                .collect();
            for key in keys {
                let Some(Ok(offer)) = registry.offer::<dyn agentic_host::Environment>(&key) else {
                    continue;
                };
                let id = offer.id().to_owned();
                if offered.iter().any(|each| each.id == id) {
                    tracing::warn!(
                        origin,
                        provider = id,
                        "the environment provider {id} is already offered"
                    );
                    continue;
                }
                offered.push(Offered {
                    registry: Arc::clone(&registry),
                    origin: origin.clone(),
                    key,
                    id,
                });
            }
        }
        *lock(&self.offered) = offered;
        *found_in = Some(epoch);
    }

    /// The longest message, `[host] max_message_bytes`.
    pub(crate) fn message_bytes(&self) -> usize {
        self.message_bytes
    }

    /// `here` and then the names canoa.cfg gives, in its order.
    pub(crate) fn names(&self) -> Vec<String> {
        core::iter::once(HERE.to_owned())
            .chain(self.configured.keys().cloned())
            .collect()
    }

    /// The kinds of environment the libraries offer, each with its settings' schema and form.
    pub(crate) fn kinds(&self) -> Vec<Kind> {
        self.load();
        lock(&self.offered)
            .iter()
            .filter_map(|offered| {
                let offer = offered
                    .registry
                    .offer::<dyn agentic_host::Environment>(&offered.key)?
                    .ok()?;
                let meta = offer.meta();
                Some(Kind {
                    id: offered.id.clone(),
                    origin: offered.origin.clone(),
                    title: meta
                        .and_then(|meta| meta.get("title"))
                        .and_then(|title| <String as FromValue>::from_value(title).ok()),
                    schema: offer
                        .config_schema()
                        .map(|schema| crate::forms::Doc::new(schema.clone())),
                    form: meta
                        .and_then(|meta| meta.get("form"))
                        .map(|form| crate::forms::Form::new(form.clone())),
                })
            })
            .collect()
    }

    /// Whether `kind` is one a library offers.
    pub(crate) fn offers_kind(&self, kind: &str) -> bool {
        self.load();
        lock(&self.offered).iter().any(|offered| offered.id == kind)
    }

    /// Checks that the provider `kind` makes an environment of `settings`, as it does the first time one is wanted: it judges the
    /// settings and reaches nothing.
    ///
    /// # Errors
    ///
    /// The provider's words.
    pub(crate) fn check(&self, kind: &str, settings: &Map<String, Value>) -> Result<(), String> {
        self.make(kind, settings).map(|_| ())
    }

    /// The environment `name`, made on first use.
    ///
    /// # Errors
    ///
    /// In words for the client: no such environment, or its provider is not offered or refused its settings.
    pub(crate) fn get(&self, name: &str) -> Result<Arc<Env>, String> {
        let mut live = lock(&self.live);
        if let Some(found) = live.get(name) {
            return Ok(Arc::clone(found));
        }
        let table = self.configured.get(name);
        let provider = if name == HERE {
            self.make(LOCAL_KIND, &Map::new())
                .map_err(|why| format!("environment {name}: {why}"))?
        } else {
            let config = table.ok_or_else(|| format!("this host has no environment {name}"))?;
            self.make(&config.kind, &config.settings.to_json())
                .map_err(|why| format!("environment {name}: {why}"))?
        };
        let env = Arc::new(made(name, provider, limits_of(table, self.message_bytes)));
        live.insert(name.to_owned(), Arc::clone(&env));
        Ok(env)
    }

    fn make(
        &self,
        kind: &str,
        settings: &Map<String, Value>,
    ) -> Result<Arc<dyn agentic_host::Environment>, String> {
        self.load();
        let offered = lock(&self.offered);
        let offered = offered
            .iter()
            .find(|offered| offered.id == kind)
            .ok_or_else(|| format!("this host offers no environment kind {kind}"))?;
        let offer = offered
            .registry
            .offer::<dyn agentic_host::Environment>(&offered.key)
            .ok_or_else(|| format!("the provider {kind} is gone"))?
            .map_err(|_| format!("{kind} is not an environment"))?;
        if offer.builds_instances() {
            let value = to_guatiao(settings)?;
            let built = offer
                .instantiate(&value)
                .map_err(|error| error.to_string())?;
            Ok(Arc::new(built))
        } else if settings.is_empty() {
            offer
                .shared()
                .ok_or_else(|| format!("{kind} needs settings"))
        } else {
            Err(format!("{kind} takes no settings"))
        }
    }
}

/// The environment `name` over `provider`: its limits, and the variables the extensions contribute and `[host.env]` sets, which
/// every process the tools start in it is given (below the variables the call names). They are read at each start, so a secret is
/// the store's current value and a list another part of the host changes is current.
fn made(name: &str, provider: Arc<dyn agentic_host::Environment>, limits: Limits) -> Env {
    let place = provider.clone();
    let named = name.to_owned();
    Env::new(name, provider)
        .with_limits(limits)
        .with_variables_from(move || {
            use contribute::{Place, Start, current_variables};
            let info = place.describe().ok();
            let place = Place {
                name: &named,
                local: info.as_ref().is_some_and(|info| info.local),
                windows: info.as_ref().is_some_and(|info| info.paths == "windows"),
            };
            current_variables(place, Start::Program).into_iter().fold(
                ProcessVariables::new(),
                |set, (name, value)| match value {
                    Some(value) => set.set(name, value),
                    None => set.remove(name),
                },
            )
        })
}

/// A limit as a table sets it: `0` is none.
fn limit_of(set: Option<u64>, default: u64) -> usize {
    match set.unwrap_or(default) {
        0 => usize::MAX,
        n => usize::try_from(n).unwrap_or(usize::MAX),
    }
}

/// What an environment's tools are held to, from its table (or the defaults for one canoa.cfg does not name).
fn limits_of(table: Option<&EnvironmentConfig>, message_bytes: usize) -> Limits {
    let set = |pick: fn(&EnvironmentConfig) -> Option<u64>, default: u64| {
        table.and_then(pick).unwrap_or(default)
    };
    Limits::default()
        .exec_seconds(set(|c| c.exec_seconds, crate::config::DEFAULT_EXEC_SECONDS))
        .message_bytes(message_bytes)
        .output_bytes(limit_of(
            table.and_then(|config| config.output_bytes),
            crate::config::DEFAULT_OUTPUT_BYTES,
        ))
        .scrollback_bytes(limit_of(
            table.and_then(|config| config.scrollback_bytes),
            crate::config::DEFAULT_SCROLLBACK_BYTES,
        ))
        .max_tool_sessions(limit_of(
            table.and_then(|config| config.max_tool_sessions),
            crate::config::DEFAULT_MAX_TOOL_SESSIONS,
        ))
        .hook_seconds(set(|c| c.hook_seconds, crate::config::DEFAULT_HOOK_SECONDS))
        .hook_handlers(set(
            |c| c.hook_handlers,
            crate::config::DEFAULT_HOOK_HANDLERS,
        ))
        .hook_read_ms(set(|c| c.hook_read_ms, crate::config::DEFAULT_HOOK_READ_MS))
        .prepared_seconds(set(
            |c| c.prepared_seconds,
            crate::config::DEFAULT_PREPARED_SECONDS,
        ))
        .max_prepared(set(|c| c.max_prepared, crate::config::DEFAULT_MAX_PREPARED))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_changed_library_of_an_environment_table_is_not_opened() {
        for good in [true, false] {
            let (root, config) = crate::generation::tests::sample_entry(
                "checked_environment",
                good,
                "[host.environments.box]\nkind = \"sample\"\nlibrary = LIBRARY\n",
            );
            let environments = Environments::over(&config, Base::Registries(Vec::new()));
            let mut found = Vec::new();
            environments.add_own(&mut found);
            assert_eq!(found.len(), usize::from(good), "recorded as it is: {good}");
            let _ = std::fs::remove_dir_all(root);
        }
    }

    #[test]
    fn here_is_this_computer_as_the_built_in_local_provider_and_a_name_nobody_gave_is_refused() {
        let environments = Environments::from_registries(IndexMap::new(), Vec::new(), 1 << 20);
        assert_eq!(environments.names(), [HERE]);
        let here = environments.get(HERE).expect("this computer");
        let info = here.info();
        assert!(info.local);
        assert_eq!(info.os, std::env::consts::OS);
        assert_eq!(here.limits().message_bytes, 1 << 20);
        assert!(Arc::ptr_eq(&here, &environments.get(HERE).expect("kept")));
        let refused = environments
            .get("nowhere")
            .expect_err("no such environment");
        assert!(refused.contains("no environment nowhere"), "{refused}");
    }

    /// What `printenv NAME` printed in a process the served `terminal/create` started in `env`, with `own` the call's own variables.
    fn printed(env: &Arc<Env>, name: &str, own: Option<(&str, &str)>) -> String {
        let served = coqui_acp_env::Served::new(Arc::clone(env));
        let mut params =
            serde_json::json!({"command": "sh", "args": ["-c", format!("printenv {name}")]});
        if let Some((variable, value)) = own {
            params["env"] = serde_json::json!([{"name": variable, "value": value}]);
        }
        let created = served.answer("terminal/create", &params).expect("created");
        let by = serde_json::json!({"terminalId": created["terminalId"]});
        served
            .answer("terminal/wait_for_exit", &by)
            .expect("exited");
        let output = served.answer("terminal/output", &by).expect("output");
        output["output"].as_str().unwrap_or_default().to_owned()
    }

    #[test]
    fn a_process_the_tools_start_in_an_environment_gets_what_the_extensions_contribute_and_the_callers_own_wins()
     {
        let _named = crate::contributions::naming(Arc::new(
            crate::contributions::tests::collected(&IndexMap::new(), &IndexMap::new()),
        ));
        let env = Arc::new(made(
            "box",
            Arc::new(coqui_acp_env::testing::MemoryEnvironment::new()),
            Limits::default(),
        ));
        assert_eq!(
            printed(&env, "ALPHA_EVERYWHERE", None),
            "alpha
"
        );
        assert_eq!(
            printed(
                &env,
                "ALPHA_EVERYWHERE",
                Some(("ALPHA_EVERYWHERE", "caller"))
            ),
            "caller
"
        );
        assert_eq!(
            printed(&env, "ALPHA_VAR", None),
            "",
            "a variable whose places do not name this environment stays off it"
        );
        let access = coqui_acp_env::mcp::Access::new(env);
        let result = access.call(
            "exec",
            &coqui_acp_env::mcp::ExecArgs {
                program: "printenv".to_owned(),
                args: vec!["ALPHA_EVERYWHERE".to_owned()],
                cwd: None,
            },
        );
        assert!(
            !result.is_error
                && result
                    .first_text()
                    .is_some_and(|text| text.contains("alpha")),
            "{result:?}"
        );
    }

    #[test]
    fn a_table_sets_the_limits_and_zero_is_none_where_the_limit_says_so() {
        let limits = limits_of(None, 4096);
        assert_eq!(limits.exec_seconds, crate::config::DEFAULT_EXEC_SECONDS);
        assert_eq!(limits.message_bytes, 4096);
        assert_eq!(limit_of(Some(0), 7), usize::MAX);
        assert_eq!(limit_of(Some(9), 7), 9);
        assert_eq!(limit_of(None, 7), 7);
    }

    /// The environments the carried libraries offer (a Bohío node, a machine over the secure shell), made from a table of
    /// canoa.cfg.
    fn carried(table: &str) -> Arc<Environments> {
        let config =
            Config::from_str_in(table, std::path::Path::new("")).expect("the table parses");
        let mut registry = Registry::new("canoa", env!("CARGO_PKG_VERSION"));
        crate::bundled::register_included(&mut registry).expect("the carried libraries register");
        Environments::from_registries(
            config.environments,
            vec![("carried".to_owned(), registry)],
            crate::config::DEFAULT_MAX_MESSAGE_BYTES,
        )
    }

    fn ssh_table(host: &str, user: &str, client: &str) -> String {
        format!(
            "[host.environments.box]\nkind = \"ssh\"\nhost = {host:?}\nuser = {user:?}\nclient = {client:?}\n"
        )
    }

    #[test]
    fn a_host_or_user_the_secure_shell_would_read_as_an_option_is_refused_for_both_clients() {
        for client in ["russh", "openssh"] {
            for (host, user) in [
                ("-oProxyCommand=touch x", "someone"),
                ("-h", "someone"),
                ("host.invalid", "-oProxyCommand=x"),
                ("host.invalid", " -x"),
            ] {
                let refused = carried(&ssh_table(host, user, client))
                    .get("box")
                    .expect_err(
                        "an option-shaped host or user is refused when the environment is made",
                    );
                assert!(
                    refused.starts_with("environment box:"),
                    "{client} {host:?} {user:?}: {refused}"
                );
            }
        }
    }

    #[test]
    fn an_ordinary_host_and_user_make_a_secure_shell_environment_without_reaching_the_network() {
        for client in ["russh", "openssh"] {
            carried(&ssh_table("host.invalid", "someone", client))
                .get("box")
                .unwrap_or_else(|why| panic!("{client}: {why}"));
        }
    }

    #[test]
    fn an_environment_kind_an_extension_brings_is_offered_once_it_is_installed_into_the_running_host()
     {
        let config = Config::from_str_in(
            &ssh_table("host.invalid", "someone", "russh"),
            std::path::Path::new(""),
        )
        .expect("the table parses");
        let generations = Generations::over(vec![Arc::new(Registry::new(
            "canoa",
            env!("CARGO_PKG_VERSION"),
        ))]);
        let environments = Environments::following(&config, Arc::clone(&generations));
        // What a host that found its providers when it started would hold.
        let fixed = Environments::from_registries(
            config.environments.clone(),
            Vec::new(),
            crate::config::DEFAULT_MAX_MESSAGE_BYTES,
        );
        assert!(!environments.offers_kind("ssh"));
        let refused = environments
            .get("box")
            .expect_err("no library offers the kind yet");
        assert!(refused.contains("no environment kind ssh"), "{refused}");
        assert!(
            environments.get(HERE).is_ok(),
            "this computer is the host's own"
        );

        let mut carried = Registry::new("canoa", env!("CARGO_PKG_VERSION"));
        crate::bundled::register_included(&mut carried).expect("the carried libraries register");
        assert_eq!(generations.replace(vec![Arc::new(carried)]), 2);
        assert!(environments.offers_kind("ssh"));
        assert!(environments.kinds().iter().any(|kind| kind.id == "ssh"));
        environments
            .get("box")
            .expect("the kind the extension brought makes the environment");
        assert!(!fixed.offers_kind("ssh"));
    }
}
