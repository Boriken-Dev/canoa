//! The assistant's session: the one lasting conversation of the person (`[host.assistant]`). The host keeps its id in
//! `assistant_session` table of its state database, finds that session again when it is running or its log was kept (`shared_keep_log`), and makes a
//! new one on the entry (or the member a role gives) when it is neither.
//!
//! A session is made as the person's own link makes one: `initialize` naming the preset, the member's account and profile, then
//! `session/new` in the assistant's folder. The connection is held to `mcp_only` (no built-in tool, only the MCP servers' tools):
//! an entry that cannot hold it turns the connection away, so the session is never made without it, and only this connection is
//! asked for it, so the entry's other sessions keep their tools. The entry is `shared`, so the session stays in the host when this link closes, and
//! every client attaches to it as to any shared session.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "threads, locks, files and the clock are std's"
)]

use alloc::sync::Arc;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::config::{AssistantConfig, AssistantSource};
use crate::host_db::{HostDb, only};
use crate::local::{Link, LinkError};
use crate::serve::Local;

/// How long the agent has to answer `initialize` and `session/new`.
const SETUP: Duration = Duration::from_secs(120);
/// How long a read of the agent waits before looking at the clock again.
const POLL: Duration = Duration::from_millis(200);
/// JSON-RPC's "method not found".
const NO_METHOD: i64 = -32601;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

// What the host's state database keeps of the session: the session, the entry that runs it and the name `[host.assistant]` gave
// its source when it was made, so a configuration that now names another source makes a new session.
use crate::host_db::AssistantSession as Record;

/// What `assistant/open` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Opened {
    pub(crate) session_id: String,
    pub(crate) created: bool,
    pub(crate) source: String,
    pub(crate) preset: Option<String>,
    /// The session's working folder: the assistant's folder as resolved.
    pub(crate) cwd: String,
}

/// What `assistant/info` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Info {
    pub(crate) configured: bool,
    pub(crate) source: Option<String>,
    pub(crate) preset: Option<String>,
}

impl Info {
    pub(crate) fn of(config: Option<&AssistantConfig>) -> Self {
        Self {
            configured: config.is_some(),
            source: config.map(|config| config.source.name().to_owned()),
            preset: config.and_then(|config| config.preset.clone()),
        }
    }
}

/// Why `assistant/open` made no session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Failure {
    /// canoa.cfg has no `[host.assistant]`.
    NotConfigured,
    /// The host could not give the session, in words for the person.
    Refused(String),
}

/// Where a new session of a role runs: the member's entry, account and profile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Seat {
    pub(crate) entry: String,
    pub(crate) account: Option<String>,
    pub(crate) profile: Option<String>,
    /// The model and effort a role's member asks for.
    pub(crate) model: Option<String>,
    pub(crate) effort: Option<String>,
}

/// The session the database `db` holds, if it holds one it can read.
fn stored(db: &HostDb) -> Option<Record> {
    db.store()
        .read(|tx| tx.get(&db.tables().assistant_session, &only()))
        .map_err(|error| tracing::warn!("the assistant's session could not be read: {error}"))
        .ok()
        .flatten()
        .map(|stored| stored.row)
}

/// The entry and session the database `db` keeps, which the host never lets go idle.
pub(crate) fn kept_session(db: &HostDb) -> Option<(String, String)> {
    stored(db).map(|record| (record.entry, record.session))
}

/// The assistant's session of a host.
pub(crate) struct Assistant {
    db: Arc<HostDb>,
    /// Held for a whole `open`, so two requests never make two sessions.
    opening: Mutex<()>,
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    record: Option<Record>,
    /// The way into the host's entries, once it is serving.
    ready: Option<Local>,
}

impl core::fmt::Debug for Assistant {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Assistant").finish_non_exhaustive()
    }
}

impl Assistant {
    /// The assistant of a host whose state is `db`, with the session it kept there; a database in memory remembers it while the
    /// host runs.
    pub(crate) fn new(db: Arc<HostDb>) -> Self {
        let record = stored(&db);
        Self {
            db,
            opening: Mutex::new(()),
            inner: Mutex::new(Inner {
                record,
                ready: None,
            }),
        }
    }

    /// Gives the host's way into its entries, from when it is serving.
    pub(crate) fn start(&self, local: Local) {
        lock(&self.inner).ready = Some(local);
    }

    /// The assistant's session: the one kept when it is running or its log is kept, else a new one. `pick` says where a new
    /// session of a role runs; it is asked only when one is made.
    pub(crate) fn open(
        &self,
        config: Option<&AssistantConfig>,
        pick: &dyn Fn(&str) -> Result<Seat, String>,
    ) -> Result<Opened, Failure> {
        self.open_or_make(config, pick, true)
    }

    /// Brings back the session the host kept when it is not running (loaded again from its log, held to `mcp_only` as
    /// [`Self::open`] holds it), so that a client that loads it by its id finds it running and held; makes none.
    pub(crate) fn resume(&self, config: Option<&AssistantConfig>) -> Result<Opened, Failure> {
        self.open_or_make(
            config,
            &|_| Err("only the session the host kept is brought back".to_owned()),
            false,
        )
    }

    fn open_or_make(
        &self,
        config: Option<&AssistantConfig>,
        pick: &dyn Fn(&str) -> Result<Seat, String>,
        make_new: bool,
    ) -> Result<Opened, Failure> {
        let config = config.ok_or(Failure::NotConfigured)?;
        let _only_one = lock(&self.opening);
        let local = lock(&self.inner)
            .ready
            .clone()
            .ok_or_else(|| Failure::Refused("this host is not serving yet".to_owned()))?;
        let folder = folder_in(&config.folder, crate::site::system_documents())?;
        let source = config.source.name().to_owned();
        let opened = |session: String, created: bool| Opened {
            session_id: session,
            created,
            source: source.clone(),
            preset: config.preset.clone(),
            cwd: folder.to_string_lossy().into_owned(),
        };
        let kept = lock(&self.inner).record.clone();
        if let Some(record) = kept
            && record.source == source
        {
            // The session never goes idle; one the host stopped on, or whose agent ended, is loaded again from its kept log.
            local.hold(&record.entry, &record.session);
            if local.running(&record.entry, &record.session) {
                return Ok(opened(record.session, false));
            }
            if local.logged(&record.entry, &record.session) {
                match load(&local, &record, config.preset.as_deref(), &folder) {
                    Ok(()) => return Ok(opened(record.session, false)),
                    Err(why) => tracing::warn!(
                        "the assistant's session could not be loaded again, so a new one is made: {why}"
                    ),
                }
            }
        }
        if !make_new {
            return Err(Failure::Refused(
                "no kept session of the assistant is there to bring back".to_owned(),
            ));
        }
        let seat = match &config.source {
            AssistantSource::Entry(name) => Seat {
                entry: name.clone(),
                account: None,
                profile: None,
                model: None,
                effort: None,
            },
            AssistantSource::Role(name) => pick(name).map_err(Failure::Refused)?,
        };
        if local.keeps(&seat.entry) != Some(true) {
            return Err(Failure::Refused(format!(
                "the entry {} is not a shared entry this host serves, so the assistant's session cannot outlive the connection that makes it",
                seat.entry
            )));
        }
        // The assistant's agent has no built-in tool; a source that cannot be held to that is never started without it.
        local
            .can_hold(&seat.entry, &held_to())
            .map_err(|why| {
                Failure::Refused(format!(
                    "the assistant's source {source} cannot run without built-in tools, which the assistant needs, so no session was made: {why}"
                ))
            })?;
        let session = make(&local, &seat, config.preset.as_deref(), &folder)?;
        local.hold(&seat.entry, &session);
        self.keep(Record {
            session: session.clone(),
            entry: seat.entry,
            source: source.clone(),
        });
        Ok(opened(session, true))
    }

    /// Remembers the session in memory and in the state database.
    fn keep(&self, record: Record) {
        let mut inner = lock(&self.inner);
        let written = self.db.store().write(|tx| {
            tx.put_at(&self.db.tables().assistant_session, &only(), &record)?;
            Ok::<_, coqui_db::Error>(())
        });
        if let Err(error) = written {
            tracing::warn!("the assistant's session was not kept: {error}");
        }
        inner.record = Some(record);
    }
}

/// The folder the assistant works in, made when it is missing: a relative one is under `<documents>/<product folder>/`.
fn folder_in(folder: &Path, documents: Option<PathBuf>) -> Result<PathBuf, Failure> {
    let path = if folder.is_absolute() {
        folder.to_owned()
    } else {
        documents
            .ok_or_else(|| {
                Failure::Refused(
                    "this computer names no Documents folder for the assistant's folder: give an absolute folder in [host.assistant]"
                        .to_owned(),
                )
            })?
            .join(canoa::brand::FOLDER)
            .join(folder)
    };
    std::fs::create_dir_all(&path).map_err(|error| {
        Failure::Refused(format!(
            "the assistant's folder {} could not be made: {error}",
            path.display()
        ))
    })?;
    Ok(path)
}

/// `initialize`'s parameters: the protocol version, no client capabilities and what the entry's host reads of the connection.
#[derive(Serialize)]
struct Initialize {
    #[serde(rename = "protocolVersion")]
    protocol_version: u32,
    #[serde(rename = "clientCapabilities")]
    client_capabilities: Nothing,
    #[serde(rename = "clientInfo")]
    client_info: ClientInfo,
    #[serde(rename = "_meta")]
    meta: BTreeMap<&'static str, serde_json::Value>,
}

/// An empty JSON object.
#[derive(Serialize)]
struct Nothing {}

#[derive(Serialize)]
struct ClientInfo {
    name: String,
    version: &'static str,
}

/// `session/new`'s parameters.
#[derive(Serialize)]
struct NewSession<'a> {
    cwd: &'a str,
    #[serde(rename = "mcpServers")]
    mcp_servers: [Nothing; 0],
}

/// What `session/new` answers that this reads.
#[derive(Deserialize)]
struct NewAnswer {
    #[serde(rename = "sessionId")]
    session_id: String,
    /// The rest of the answer, where the agent lists the models and efforts it offers.
    #[serde(flatten)]
    rest: serde_json::Map<String, serde_json::Value>,
}

/// `session/set_config_option`'s parameters.
#[derive(Serialize)]
struct SetOption<'a> {
    #[serde(rename = "sessionId")]
    session_id: &'a str,
    #[serde(rename = "configId")]
    config_id: &'a str,
    value: &'a str,
}

/// `session/load`'s parameters.
#[derive(Serialize)]
struct LoadSession<'a> {
    #[serde(rename = "sessionId")]
    session_id: &'a str,
    cwd: &'a str,
    #[serde(rename = "mcpServers")]
    mcp_servers: [Nothing; 0],
}

/// `session/close`'s parameters.
#[derive(Serialize)]
struct CloseSession<'a> {
    #[serde(rename = "sessionId")]
    session_id: &'a str,
}

/// A JSON-RPC request id: a number or a string.
#[derive(Deserialize, Serialize)]
#[serde(untagged)]
enum RequestId {
    Number(i64),
    Text(String),
}

/// A request to the agent.
#[derive(Serialize)]
struct Request<'a, P> {
    jsonrpc: &'static str,
    id: i64,
    method: &'a str,
    params: P,
}

/// Anything the agent sends: an answer to a request, a request of its own, or a notice.
#[derive(Deserialize)]
struct Incoming<R> {
    id: Option<RequestId>,
    method: Option<String>,
    result: Option<R>,
    error: Option<Refusal>,
}

#[derive(Deserialize)]
struct Refusal {
    message: Option<String>,
}

/// The answer to a request of the agent's, which a client with nothing to give refuses.
#[derive(Serialize)]
struct Declined<'a> {
    jsonrpc: &'static str,
    id: &'a RequestId,
    error: DeclinedError,
}

#[derive(Serialize)]
struct DeclinedError {
    code: i64,
    message: &'static str,
}

/// One connection to an entry, as a client of the agent's.
struct Client {
    link: Link,
    next: i64,
}

impl Client {
    /// Sends a request and reads until its answer, refusing what the agent asks meanwhile.
    fn call<P: Serialize, R: DeserializeOwned>(
        &mut self,
        method: &str,
        params: P,
    ) -> Result<Option<R>, String> {
        self.next += 1;
        let id = self.next;
        let request = Request {
            jsonrpc: "2.0",
            id,
            method,
            params,
        };
        let bytes = serde_json::to_vec(&request).map_err(|error| error.to_string())?;
        self.link
            .send(&bytes)
            .map_err(|_| "the agent's connection ended".to_owned())?;
        let until = Instant::now() + SETUP;
        loop {
            let wait = until.saturating_duration_since(Instant::now());
            if wait.is_zero() {
                return Err(format!(
                    "{method} took longer than {} seconds",
                    SETUP.as_secs()
                ));
            }
            match self.link.receive(Some(wait.min(POLL))) {
                Ok(Some(bytes)) => {
                    let Ok(message) = serde_json::from_slice::<Incoming<R>>(&bytes) else {
                        continue;
                    };
                    match (message.id, message.method) {
                        (Some(RequestId::Number(answered)), None) if answered == id => {
                            return match (message.error, message.result) {
                                (Some(refusal), _) => Err(format!(
                                    "{method} failed: {}",
                                    refusal.message.as_deref().unwrap_or("an error")
                                )),
                                (None, result) => Ok(result),
                            };
                        }
                        (Some(asked), Some(_)) => self.decline(&asked),
                        _ => {}
                    }
                }
                Ok(None) | Err(LinkError::Ended | LinkError::TooLong { .. }) => {
                    return Err("the agent's connection ended".to_owned());
                }
                Err(LinkError::Timeout) => {}
            }
        }
    }

    fn decline(&self, id: &RequestId) {
        let declined = Declined {
            jsonrpc: "2.0",
            id,
            error: DeclinedError {
                code: NO_METHOD,
                message: "the assistant's session is made with no files, terminal or other request of its own",
            },
        };
        if let Ok(bytes) = serde_json::to_vec(&declined) {
            let _ = self.link.send(&bytes);
        }
    }
}

/// What every connection of the assistant is held to: the agent calls only the tools of the MCP servers the host gives it.
fn held_to() -> Vec<coqui_acp_api::Requirement> {
    vec![coqui_acp_api::Requirement::new(coqui_acp_api::MCP_ONLY)]
}

/// `initialize`'s parameters for a connection to `seat`'s entry choosing `preset`, held to [`held_to`]: the entry starts its
/// agent with no built-in tool or turns the connection away, and no other connection to the entry is asked for it.
fn initialize(account: Option<&str>, profile: Option<&str>, preset: Option<&str>) -> Initialize {
    let mut meta = BTreeMap::new();
    for (key, value) in [
        (crate::ACCOUNT_META, account),
        (crate::profile::hosted::PROFILE_META, profile),
        (crate::profile::hosted::PRESET_META, preset),
    ] {
        if let Some(value) = value {
            meta.insert(key, serde_json::Value::from(value));
        }
    }
    meta.insert(
        crate::REQUIRE_META,
        held_to()
            .iter()
            .map(|requirement| requirement.name.clone())
            .collect(),
    );
    Initialize {
        protocol_version: 1,
        client_capabilities: Nothing {},
        client_info: ClientInfo {
            name: format!("{}-assistant", canoa::brand::PROGRAM),
            version: env!("CARGO_PKG_VERSION"),
        },
        meta,
    }
}

/// Loads the session `record` names again from the log the host kept, which starts its agent.
fn load(local: &Local, record: &Record, preset: Option<&str>, folder: &Path) -> Result<(), String> {
    let link = local
        .open(&record.entry)
        .map_err(|error| format!("{} could not be opened: {error}", record.entry))?;
    let mut client = Client { link, next: 0 };
    let cwd = folder.to_string_lossy();
    let loaded = client
        .call::<_, serde::de::IgnoredAny>("initialize", initialize(None, None, preset))
        .and_then(|_| {
            client.call::<_, serde::de::IgnoredAny>(
                "session/load",
                LoadSession {
                    session_id: &record.session,
                    cwd: &cwd,
                    mcp_servers: [],
                },
            )
        });
    client.link.close();
    loaded.map(|_| ())
}

/// Makes the session: the entry's agent started with what `seat` and `preset` choose, a session opened in `folder`, and the
/// model and effort a role's member asks for set on it.
fn make(
    local: &Local,
    seat: &Seat,
    preset: Option<&str>,
    folder: &Path,
) -> Result<String, Failure> {
    let refused = |why: String| Failure::Refused(format!("{}: {why}", seat.entry));
    let link = local
        .open(&seat.entry)
        .map_err(|error| refused(format!("it could not be opened: {error}")))?;
    let mut client = Client { link, next: 0 };
    let made = start(&mut client, seat, preset, folder);
    // The entry is shared: the session stays with the host when this connection closes.
    client.link.close();
    made.map_err(refused)
}

fn start(
    client: &mut Client,
    seat: &Seat,
    preset: Option<&str>,
    folder: &Path,
) -> Result<String, String> {
    client.call::<_, serde::de::IgnoredAny>(
        "initialize",
        initialize(seat.account.as_deref(), seat.profile.as_deref(), preset),
    )?;
    let cwd = folder.to_string_lossy();
    let opened = client
        .call::<_, NewAnswer>(
            "session/new",
            NewSession {
                cwd: &cwd,
                mcp_servers: [],
            },
        )?
        .ok_or_else(|| "session/new was answered with nothing".to_owned())?;
    let session = opened.session_id.clone();
    let listed = serde_json::Value::Object(opened.rest);
    for (category, what, wanted) in [
        ("model", "model", seat.model.as_deref()),
        ("thought_level", "effort", seat.effort.as_deref()),
    ] {
        let Some(wanted) = wanted else { continue };
        if let Err(why) = choose(client, &listed, &session, (category, what), wanted) {
            // A session that cannot have what the role asks for is not left behind.
            let _ = client.call::<_, serde::de::IgnoredAny>(
                "session/close",
                CloseSession {
                    session_id: &session,
                },
            );
            return Err(why);
        }
    }
    Ok(session)
}

/// Sets the model or effort a role's member asks for, when the agent's session lists it; it is never replaced by another.
fn choose(
    client: &mut Client,
    listed: &serde_json::Value,
    session: &str,
    (category, what): (&str, &str),
    wanted: &str,
) -> Result<(), String> {
    let Some((option, choices)) = crate::delegate::privilege::option_of(listed, category) else {
        return Err(format!(
            "the agent lists no {what} to choose, so {what} {wanted:?} was not set"
        ));
    };
    let values = crate::delegate::privilege::option_values(choices);
    if !values.iter().any(|value| value == wanted) {
        return Err(format!(
            "{what} {wanted:?} is not one the agent offers (it offers: {})",
            values.join(", ")
        ));
    }
    client
        .call::<_, serde::de::IgnoredAny>(
            "session/set_config_option",
            SetOption {
                session_id: session,
                config_id: option,
                value: wanted,
            },
        )
        .map(|_| ())
}

#[cfg(test)]
mod tests;
