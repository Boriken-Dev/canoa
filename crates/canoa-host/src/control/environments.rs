//! `environments/list`, `environments/offers`, `environments/set` and `environments/remove`: the places an agent works. An
//! environment is a provider of the `environment` kind and its settings, written as `[host.environments.NAME]`; `here`, the
//! computer the host runs on, is every host's and needs no table. The host names no kind: what can be added is what the libraries it
//! loaded offer.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "the listing waits on threads"
)]

use std::collections::BTreeMap;
use std::sync::Arc;

use agentic_host::environment::State;
use canoa::config_store::{Changes, ConfigStore, Op, value_of};
use coqui_acp_api::guatiao::{FromValue, Value as Given};
use coqui_acp_env::Part;
use serde::Serialize;
use serde_json::Value;

use super::params::{Refusal, read, reply};
use super::typed_wire::Settings;
use super::{BAD_PARAMS, NOT_FOUND, REFUSED};
use crate::config::{Config, EnvironmentConfig};
use crate::environments::{Environments, HERE};

/// What `environments/set` takes.
#[derive(FromValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct SetParams {
    /// The environment to make or change.
    name: String,
    /// The provider of the `environment` kind that makes it.
    kind: String,
    /// The provider's own settings, which it judges before anything is written.
    settings: Option<BTreeMap<String, Given>>,
}

/// What `environments/remove` takes.
#[derive(FromValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct NameParams {
    /// The environment.
    name: String,
}

/// One environment of `environments/list`.
#[derive(Debug, Serialize)]
struct Row {
    name: String,
    /// The provider that makes it.
    kind: String,
    /// What it calls itself.
    title: String,
    /// `ready`, `waiting` (it has not approved this host: `detail` says how) or `down` (`detail` says why).
    state: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    detail: Option<String>,
    /// This computer, which every host has and nobody writes a table for.
    here: bool,
    /// It shares this host's files and paths.
    local: bool,
    os: String,
    arch: String,
    /// What it offers of `exec`, `terminal`, `fs.read`, `fs.write` and `fs.list`, then the names of its own capabilities.
    offers: Vec<String>,
    /// Its table's keys other than `kind`, as written; none for `here`.
    #[serde(skip_serializing_if = "Option::is_none")]
    settings: Option<Settings>,
    /// The agent entries that run in it.
    agents: Vec<String>,
    /// The host that answers serves it now; one written since waits for the host to start again.
    active: bool,
    /// For `waiting` when the environment knows how to ask: what whoever runs it does there to approve this host.
    #[serde(skip_serializing_if = "Option::is_none")]
    approval: Option<ApprovalRow>,
}

/// What approves this host in a waiting environment, as the environment states it.
#[derive(Debug, Serialize)]
struct ApprovalRow {
    /// The id the environment knows this host by.
    client: String,
    /// What the host needs the environment to allow it, by the environment's own names.
    allow: Vec<String>,
    /// The command whoever runs the environment types there.
    command: String,
}

/// `environments/list`.
#[derive(Debug, Serialize)]
struct Listed {
    environments: Vec<Row>,
}

/// One kind of environment of `environments/offers`.
#[derive(Debug, Serialize)]
struct OfferRow {
    kind: String,
    origin: String,
    title: Option<String>,
    /// The settings' JSON Schema and its form: the provider's own description of them, which a page draws.
    schema: Option<crate::forms::Doc>,
    form: Option<crate::forms::Form>,
}

/// `environments/offers`.
#[derive(Debug, Serialize)]
struct Offers {
    offers: Vec<OfferRow>,
}

/// `environments/set`.
#[derive(Debug, Serialize)]
struct SetAnswer {
    name: String,
    kind: String,
    restart: bool,
}

/// `environments/remove`.
#[derive(Debug, Serialize)]
struct Removed {
    removed: bool,
    restart: bool,
}

/// The agent entries of `config` that run in `name`.
fn agents_in(config: &Config, name: &str) -> Vec<String> {
    config
        .entries
        .iter()
        .filter(|entry| entry.environment.as_deref() == Some(name))
        .map(|entry| entry.name.clone())
        .collect()
}

fn row_of(
    environments: &Environments,
    config: &Config,
    name: String,
    table: Option<&EnvironmentConfig>,
    active: bool,
) -> Row {
    let here = name == HERE;
    let kind = table
        .map_or("local", |table| table.kind.as_str())
        .to_owned();
    let (info, agents) = match environments.get(&name) {
        Ok(env) => (Ok(env.info()), agents_in(config, &name)),
        Err(why) => (Err(why), agents_in(config, &name)),
    };
    let settings = table.map(|table| table.settings.clone());
    match info {
        Ok(info) => {
            let mut offers: Vec<String> = [
                Part::Exec,
                Part::Terminal,
                Part::Read,
                Part::Write,
                Part::List,
            ]
            .into_iter()
            .filter(|part| part.declared(&info))
            .map(|part| part.word().to_owned())
            .collect();
            offers.extend(info.capabilities.iter().map(|each| each.name.clone()));
            Row {
                kind,
                title: info.title.clone(),
                state: match info.state {
                    State::Ready => "ready",
                    State::Waiting => "waiting",
                    _ => "down",
                },
                detail: info.detail.clone(),
                here,
                local: info.local,
                os: info.os.clone(),
                arch: info.arch.clone(),
                offers,
                settings: settings.map(|settings| Settings(settings.to_json())),
                agents,
                active,
                approval: info
                    .approval
                    .as_ref()
                    .filter(|_| matches!(info.state, State::Waiting))
                    .map(|approval| ApprovalRow {
                        client: approval.client.clone(),
                        allow: approval.allow.clone(),
                        command: approval.command.clone(),
                    }),
                name,
            }
        }
        Err(why) => Row {
            kind,
            title: name.clone(),
            state: "down",
            detail: Some(why),
            here,
            local: false,
            os: String::new(),
            arch: String::new(),
            offers: Vec::new(),
            settings: settings.map(|settings| Settings(settings.to_json())),
            agents,
            active,
            approval: None,
            name,
        },
    }
}

/// `environments/list` `{}`: `here` and the environments canoa.cfg names now, each as it describes itself: whether it answers, is
/// waiting for its operator to approve this host or is down, what it offers, and the agents that run in it. `serving` is the
/// environments the running host was started with, which says which of them it serves. Each is asked at once, so a slow one does not
/// hold up the others.
// typed-boundary: free-form the control channel's reply, written from a derived struct by `reply`; the params are read through `read`
pub(super) fn list(
    environments: &Arc<Environments>,
    serving: Option<&Environments>,
    config: &Config,
) -> Value {
    let names = environments.names();
    let serving = serving.map(Environments::names);
    let rows = std::thread::scope(|scope| {
        let asked: Vec<_> = names
            .into_iter()
            .map(|name| {
                let table = config.environments.get(&name);
                let active = serving
                    .as_ref()
                    .is_none_or(|serving| serving.contains(&name));
                scope.spawn(move || row_of(environments, config, name, table, active))
            })
            .collect();
        asked
            .into_iter()
            .filter_map(|each| each.join().ok())
            .collect()
    });
    reply(&Listed { environments: rows })
}

/// `environments/offers` `{}`: the kinds of environment the loaded libraries offer, each with its settings' schema and form.
// typed-boundary: free-form the control channel's reply, written from a derived struct by `reply`; the params are read through `read`
pub(super) fn offers(environments: &Environments) -> Value {
    reply(&Offers {
        offers: environments
            .kinds()
            .into_iter()
            .map(|kind| OfferRow {
                kind: kind.id,
                origin: kind.origin,
                title: kind.title,
                schema: kind.schema,
                form: kind.form,
            })
            .collect(),
    })
}

fn write(store: &dyn ConfigStore, ops: Vec<Op>) -> Result<(), Refusal> {
    store
        .change(Changes::of(ops), &crate::reach::host())
        .map(|_| ())
        .map_err(|error| (REFUSED, error.to_string()))
}

/// Whether `params` of `environments/set` would change an environment that names a saved secret.
// typed-boundary: free-form the environment's settings are its provider's
pub(super) fn check_named(config: &Config, params: &Value) -> Result<(), Refusal> {
    let held = params["name"]
        .as_str()
        .and_then(|name| config.environments.get(name));
    let before = held.map_or(Value::Null, |environment| {
        serde_json::json!({"kind": environment.kind, "settings": environment.settings.to_json()})
    });
    let after = serde_json::json!({"kind": params["kind"], "settings": params["settings"]});
    canoa::destination::check_named(&before, &after).map_err(|why| (REFUSED, why.wire()))
}

/// `environments/set` `{"name", "kind", "settings"?}`: makes the environment `name`, or changes it: its `kind` and settings are
/// replaced, and the keys that are not its provider's (the limits its tools are held to, where its library is) stay. The provider
/// judges the settings first, without reaching the environment, and one it finds wrong is refused with its words. The host reads its
/// environments when it starts.
// typed-boundary: free-form the control channel's reply, written from a derived struct by `reply`; the params are read through `read`
pub(super) fn set(
    environments: &Environments,
    store: &dyn ConfigStore,
    config: &Config,
    params: &Value,
) -> Result<Value, Refusal> {
    let SetParams {
        name,
        kind,
        settings,
    } = read("environments/set", params)?;
    if let Some(why) = canoa::config_store::id_problem(&name) {
        return Err((BAD_PARAMS, why));
    }
    if name == HERE {
        return Err((
            REFUSED,
            "here is the computer this host runs on: every host has it, and its name is not given to another".to_owned(),
        ));
    }
    let settings = Settings::given(settings.as_ref())?.0;
    let existing = config.environments.get(&name);
    // A table that names its own library is judged when the host starts: that library is not loaded here.
    if existing.is_none_or(|table| table.origin.is_none()) {
        if !environments.offers_kind(&kind) {
            return Err((
                NOT_FOUND,
                format!("this host offers no environment kind {kind}"),
            ));
        }
        environments
            .check(&kind, &settings)
            .map_err(|why| (REFUSED, why))?;
    }
    let at = |key: &str| ["host", "environments", name.as_str(), key].map(str::to_owned);
    let mut ops: Vec<Op> = Vec::new();
    if let Some(existing) = existing {
        ops.extend(
            existing
                .settings
                .as_map()
                .keys()
                .filter(|key| !settings.contains_key(*key))
                .map(|key| Op::remove(at(key))),
        );
    }
    ops.push(Op::set(at("kind"), value_of(&Value::String(kind.clone()))));
    ops.extend(
        settings
            .iter()
            .map(|(key, value)| Op::set(at(key), value_of(value))),
    );
    write(store, ops)?;
    Ok(reply(&SetAnswer {
        name,
        kind,
        restart: true,
    }))
}

/// `environments/remove` `{"name"}`: refused while an agent entry runs in it, saying which.
// typed-boundary: free-form the control channel's reply, written from a derived struct by `reply`; the params are read through `read`
pub(super) fn remove(
    store: &dyn ConfigStore,
    config: &Config,
    params: &Value,
) -> Result<Value, Refusal> {
    let NameParams { name } = read("environments/remove", params)?;
    if name == HERE {
        return Err((
            REFUSED,
            "here is the computer this host runs on: every host has it".to_owned(),
        ));
    }
    if !config.environments.contains_key(&name) {
        return Err((NOT_FOUND, format!("no environment called {name}")));
    }
    if let Some(agent) = agents_in(config, &name).first() {
        return Err((REFUSED, format!("the agent {agent} runs in {name}")));
    }
    write(
        store,
        vec![Op::remove(["host", "environments", name.as_str()])],
    )?;
    Ok(reply(&Removed {
        removed: true,
        restart: true,
    }))
}
