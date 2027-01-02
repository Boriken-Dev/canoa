//! What the person does themselves with a session's delegation: ask what it may delegate to, start a task of their own, and
//! narrow it. A task they start is the same A2A task an agent's `delegate_task` makes, in the same session's store, so the
//! agent's `task_status` sees it and every bound of the session applies to it alike.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "locks are std's"
)]

use std::sync::Arc;

use coqui_acp_api::jsonrpc::Carried;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::agent::DelegationAgent;
use super::context::{self, Kind};
use super::{Engine, Session, Source, lock, tools};
use crate::profile::EffectiveDelegate;

/// What the person narrowed a session's delegation to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Setup {
    /// The only sources its tasks may name; `None` leaves what the connection may use.
    pub(crate) sources: Option<Vec<String>>,
    /// The source a task with none named goes to.
    pub(crate) default: Option<String>,
    /// Tasks of the session running at once, at most; `None` leaves `max_children`.
    pub(crate) max_running: Option<usize>,
    /// What its agent may hand a task besides the task text, by its own call: nothing unless the person lets it. The person's own
    /// start never needs this, since they are shown what goes.
    pub(crate) context: Vec<Kind>,
    /// What the session's profile suggests, which the person's own setting above replaces key by key.
    pub(crate) hint: EffectiveDelegate,
}

impl Setup {
    /// The only sources its tasks may name: the person's, else the profile's suggestion.
    pub(crate) fn source_names(&self) -> Option<&Vec<String>> {
        self.sources
            .as_ref()
            .or(self.hint.sources.as_ref().map(|hint| &hint.value))
    }

    /// Tasks of the session running at once, at most: the person's, else the profile's suggestion. The host's own limits apply
    /// beside it, so a suggestion never raises one.
    pub(crate) fn running_limit(&self) -> Option<usize> {
        self.max_running.or_else(|| {
            self.hint
                .max_running
                .as_ref()
                .map(|hint| usize::try_from(hint.value).unwrap_or(usize::MAX))
        })
    }
}

/// The source a task with none named goes to: the person's, else the profile's when the connection may use it.
pub(crate) fn default_source(engine: &Engine, session: &Session) -> Option<String> {
    let setup = lock(&session.setup).clone();
    if let Some(default) = setup.default {
        return Some(default);
    }
    let hint = setup.hint.default?;
    DelegationAgent::allowed(engine, session)
        .iter()
        .any(|source| source.name == hint.value)
        .then_some(hint.value)
}

/// `_canoa/delegate/setup {sessionId, sources?, default?, maxRunning?, context?}`: each key present replaces the setting, `null` clears
/// it. It only narrows: a source the connection may not use stays out whatever the list says.
pub(crate) fn setup(session: &Session, params: &Value) -> Result<Value, String> {
    let mut held = lock(&session.setup);
    let mut next = held.clone();
    if let Some(sources) = params.get("sources") {
        next.sources = match sources {
            Value::Null => None,
            Value::Array(names) => Some(
                names
                    .iter()
                    .map(|name| {
                        name.as_str()
                            .map(str::to_owned)
                            .ok_or("sources are names, as text")
                    })
                    .collect::<Result<_, _>>()?,
            ),
            _ => return Err("sources is a list of names".to_owned()),
        };
    }
    if let Some(default) = params.get("default") {
        next.default = match default {
            Value::Null => None,
            Value::String(name) => Some(name.clone()),
            _ => return Err("default is a name, as text".to_owned()),
        };
    }
    if let Some(limit) = params.get("maxRunning") {
        next.max_running = match limit {
            Value::Null => None,
            other => Some(
                other
                    .as_u64()
                    .and_then(|limit| usize::try_from(limit).ok())
                    .ok_or("maxRunning is a number of tasks")?,
            ),
        };
    }
    if let Some(kinds) = params.get("context") {
        next.context = match kinds {
            Value::Null => Vec::new(),
            Value::Array(names) => names
                .iter()
                .map(|name| {
                    name.as_str()
                        .and_then(Kind::parse)
                        .filter(|kind| *kind != Kind::Task)
                        .ok_or("context is a list of messages and files")
                })
                .collect::<Result<_, _>>()?,
            _ => return Err("context is a list of messages and files".to_owned()),
        };
    }
    *held = next;
    Ok(Value::Object(Map::new()))
}

#[derive(Default, Deserialize)]
struct ContextParams {
    #[serde(default)]
    kind: Option<String>,
}

/// `_canoa/delegate/context {sessionId, kind}`: what handing `kind` on would give a task now, as the text it would be given and
/// what it is made of, with an `contextId` that a `start` names to be given exactly that.
pub(crate) fn context(
    engine: &Arc<Engine>,
    session: &Arc<Session>,
    params: &Value,
) -> Result<Value, String> {
    let kind = serde_json::from_value::<ContextParams>(params.clone())
        .ok()
        .and_then(|asked| asked.kind)
        .and_then(|name| Kind::parse(&name))
        .ok_or("kind is messages or files")?;
    let bundle = context::build(session, kind, engine.config.context_bytes)?;
    let id = coqui_access_kit::secret::identifier()?;
    let mut shown = bundle.describe(true);
    shown["contextId"] = Value::String(id.clone());
    let mut held = lock(&session.prepared);
    held.push((id, bundle));
    if held.len() > PREPARED {
        held.remove(0);
    }
    Ok(shown)
}

/// Previews a session keeps for a start to name.
const PREPARED: usize = 8;

#[derive(Default, Deserialize)]
struct StartedTask {
    #[serde(default, rename = "taskId")]
    task_id: Option<String>,
}

/// `_canoa/delegate/start {sessionId, source?, task, requestId?, folder?, workspace?, title?, model?, effort?, account?,
/// profile?, loadout?, context?}`: `{taskId, state}`. A request sent again with the `requestId` of one that was made finds that
/// task and makes none, so a client that lost its answer, or its link, never starts the work twice.
pub(crate) fn start(
    engine: &Arc<Engine>,
    session: &Arc<Session>,
    params: &Value,
) -> Result<Value, String> {
    let request = match params.get("requestId") {
        None | Some(Value::Null) => None,
        Some(Value::String(id)) if !id.is_empty() => Some(id.clone()),
        Some(_) => return Err("requestId is text".to_owned()),
    };
    // One start at a time: a request sent again while its first is under way waits for it and then finds its task.
    let _one = lock(&session.starting);
    if let Some(task) = request
        .as_ref()
        .and_then(|id| lock(&session.submitted).get(id).cloned())
    {
        let mut said = tools::task_of(engine, session, &task)?;
        said["repeated"] = Value::Bool(true);
        return Ok(said);
    }
    let mut args = params.clone();
    if let Some(args) = args.as_object_mut() {
        args.remove("sessionId");
        args.remove("requestId");
    }
    let args = serde_json::from_value::<Carried>(args)
        .map_err(|why| why.to_string())?
        .read::<tools::Delegate>()
        .map_err(|why| format!("the start's parameters: {why}"))?;
    let made = tools::delegate(engine, session, &args)?;
    let task = serde_json::from_value::<StartedTask>(made.clone())
        .ok()
        .and_then(|started| started.task_id);
    if let (Some(request), Some(task)) = (request, task) {
        lock(&session.submitted).insert(request, task);
    }
    Ok(made)
}

/// `_canoa/delegate/targets {sessionId, source?, account?}`: what the session may delegate to. With a `source`, the models it lists
/// too, those of the `account` named, else of the source's first.
pub(crate) fn targets(
    engine: &Arc<Engine>,
    session: &Arc<Session>,
    params: &Value,
) -> Result<Value, String> {
    let only = match params.get("source") {
        None | Some(Value::Null) => None,
        Some(Value::String(name)) => Some(name.as_str()),
        Some(_) => return Err("source is a name, as text".to_owned()),
    };
    let account = match params.get("account") {
        None | Some(Value::Null) => None,
        Some(Value::String(name)) => Some(name.as_str()),
        Some(_) => return Err("account is a name, as text".to_owned()),
    };
    listing(engine, session, (only, account))
}

#[derive(Serialize)]
struct ProfileRow {
    name: String,
    loadouts: Vec<String>,
}

#[derive(Serialize)]
#[serde(untagged)]
enum WorkspaceRow {
    Remote {
        kind: &'static str,
        #[serde(rename = "where")]
        location: &'static str,
        note: &'static str,
    },
    Folder {
        kind: &'static str,
        default: String,
        note: &'static str,
    },
}

#[derive(Default, Deserialize)]
struct ChoicesSnapshot {
    #[serde(default)]
    known: Option<Value>,
    #[serde(default)]
    models: Option<Value>,
}

#[derive(Serialize)]
#[serde(untagged)]
enum ModelsRow {
    Unknown {
        known: bool,
    },
    Listed {
        account: Option<String>,
        known: Value,
        list: Value,
    },
}

#[derive(Serialize)]
struct TargetRow {
    source: String,
    title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    harness: Option<String>,
    host: &'static str,
    remote: bool,
    accounts: Vec<String>,
    profiles: Vec<ProfileRow>,
    ready: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    missing: Vec<String>,
    workspace: WorkspaceRow,
    #[serde(skip_serializing_if = "Option::is_none")]
    models: Option<ModelsRow>,
}

#[derive(Default, Serialize)]
struct FromRow {
    #[serde(skip_serializing_if = "Option::is_none")]
    default: Option<String>,
    #[serde(rename = "maxRunning", skip_serializing_if = "Option::is_none")]
    max_running: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    sources: Option<String>,
}

#[derive(Serialize)]
struct UnusedDefaultRow {
    value: String,
    layer: String,
    why: &'static str,
}

#[derive(Serialize)]
struct OfferedRow {
    source: String,
    title: String,
    ready: bool,
}

#[derive(Serialize)]
struct TargetsReply {
    targets: Vec<TargetRow>,
    #[serde(skip_serializing_if = "Option::is_none")]
    roles: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    default: Option<String>,
    #[serde(rename = "maxRunning", skip_serializing_if = "Option::is_none")]
    max_running: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    sources: Option<Vec<String>>,
    #[serde(rename = "unusedDefault", skip_serializing_if = "Option::is_none")]
    unused_default: Option<UnusedDefaultRow>,
    from: FromRow,
    context: Vec<&'static str>,
    #[serde(rename = "contextBytes")]
    context_bytes: usize,
    offered: Vec<OfferedRow>,
}

/// What `session` may delegate to: each source with where it runs, its accounts, whether it is ready and what a workspace is
/// for it; never a credential, and no account its connection may not use. With `only`, that source's models as well.
pub(crate) fn listing(
    engine: &Arc<Engine>,
    session: &Arc<Session>,
    (only, account): (Option<&str>, Option<&str>),
) -> Result<Value, String> {
    let allowed = DelegationAgent::allowed(engine, session);
    let who = session
        .conn()
        .map(|conn| conn.principal().clone())
        .ok_or("this session is not open yet")?;
    if let Some(name) = only
        && !allowed.iter().any(|source| source.name == name)
    {
        return Err(format!("{name} is not a source this session may use"));
    }
    if let (Some(name), Some(account)) = (only, account)
        && let Some(source) = allowed.iter().find(|source| source.name == name)
        && !source.accounts.iter().any(|offered| offered == account)
    {
        return Err(format!(
            "account {account:?} is not one {name} offers{}",
            if source.accounts.is_empty() {
                String::new()
            } else {
                format!(" (it offers: {})", source.accounts.join(", "))
            }
        ));
    }
    let shown: Vec<&Source> = allowed
        .iter()
        .filter(|source| only.is_none_or(|name| source.name == name))
        .collect();
    let mut targets = Vec::new();
    for source in shown {
        let workspace = if source.remote.is_some() {
            WorkspaceRow::Remote {
                kind: "required",
                location: "the other machine",
                note: "name a folder there; this session's own folder is never sent",
            }
        } else {
            WorkspaceRow::Folder {
                kind: "folder",
                default: session.cwd.to_string_lossy().into_owned(),
                note: "this session's folder or one below it",
            }
        };
        let models = if only.is_some() && source.remote.is_none() {
            let account = account.or_else(|| source.accounts.first().map(String::as_str));
            let host = engine.host().ok_or("the host is stopping")?;
            let choices = host.choices(&source.name, &who, account);
            Some(
                choices.map_or(ModelsRow::Unknown { known: false }, |choices| {
                    let snapshot =
                        serde_json::from_value::<ChoicesSnapshot>(choices).unwrap_or_default();
                    ModelsRow::Listed {
                        account: account.map(str::to_owned),
                        known: snapshot.known.unwrap_or(Value::Bool(false)),
                        list: snapshot.models.unwrap_or_else(|| Value::Array(Vec::new())),
                    }
                }),
            )
        } else {
            None
        };
        targets.push(TargetRow {
            source: source.name.clone(),
            title: source.title.clone().unwrap_or_else(|| source.name.clone()),
            harness: source.harness.clone(),
            host: if source.remote.is_some() {
                "another machine"
            } else {
                "this host"
            },
            remote: source.remote.is_some(),
            accounts: source.accounts.clone(),
            profiles: source
                .profiles
                .iter()
                .map(|(name, loadouts)| ProfileRow {
                    name: name.clone(),
                    loadouts: loadouts.clone(),
                })
                .collect(),
            ready: source.missing.is_empty(),
            missing: source.missing.clone(),
            workspace,
            models,
        });
    }
    let setup = lock(&session.setup).clone();
    // Where each value in effect comes from: `session` for the person's own setting, else the profile layer that suggested it.
    let mut from = FromRow::default();
    let default = default_source(engine, session);
    if default.is_some() {
        let own = setup.default.is_some();
        from.default = Some(if own {
            "session".to_owned()
        } else {
            setup
                .hint
                .default
                .as_ref()
                .map_or_else(String::new, |hint| hint.layer.to_string())
        });
    }
    let max_running = setup.running_limit();
    if max_running.is_some() {
        from.max_running = Some(match (&setup.max_running, &setup.hint.max_running) {
            (None, Some(hint)) => hint.layer.to_string(),
            _ => "session".to_owned(),
        });
    }
    let sources = setup.source_names().cloned();
    if sources.is_some() {
        from.sources = Some(match (&setup.sources, &setup.hint.sources) {
            (None, Some(hint)) => hint.layer.to_string(),
            _ => "session".to_owned(),
        });
    }
    // What the profile suggested and did not take effect: a default the connection may not use.
    let unused_default = match &setup.hint.default {
        Some(hint) if setup.default.is_none() && from.default.is_none() => Some(UnusedDefaultRow {
            value: hint.value.clone(),
            layer: hint.layer.to_string(),
            why: "the connection may not use that source",
        }),
        _ => None,
    };
    let offered = DelegationAgent::offered(engine, session)
        .iter()
        .map(|source| OfferedRow {
            source: source.name.clone(),
            title: source.title.clone().unwrap_or_else(|| source.name.clone()),
            ready: source.missing.is_empty(),
        })
        .collect();
    let reply = TargetsReply {
        targets,
        roles: only
            .is_none()
            .then(|| super::role::listing(engine, session)),
        default,
        max_running,
        sources,
        unused_default,
        from,
        context: setup.context.iter().map(|kind| kind.name()).collect(),
        context_bytes: engine.config.context_bytes,
        offered,
    };
    serde_json::to_value(reply).map_err(|error| error.to_string())
}
