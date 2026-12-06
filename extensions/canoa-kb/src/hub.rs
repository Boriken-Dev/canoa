//! The knowledge tools' hub: what the layer holds for every connection of a host (whether the tools are on, how indexes are made, the
//! server and its bearers) and the link of one connection that adds the server to its session requests.
//!
//! It is offered the way `canoa-store` is. A client asks for it in `initialize` (`_meta["dev.boriken.canoa/kb"]` true), the layer
//! adds one server to each session request over loopback HTTP behind a bearer minted for that session or, for an agent that takes
//! only stdio, through the host's bridge with the bearer in its environment, and the bearer ends with the connection. A session sees
//! the overlays its connection applies, which its loadout chose, and nothing else. The tools only read. `[host.kb] tools = false`
//! turns it off, and the host needs a state directory to keep its indexes in.
use alloc::sync::Arc;
use core::time::Duration;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use canoa::connection_layer::knowledge::{
    Knowledge, KnowledgeCaller, KnowledgeHost, KnowledgeSource as Source,
};
use canoa::network::Network;
use coqui_aos::index::Settings;
use coqui_aos::{CallerFacts, KnowledgeOverlay, KnowledgeSettings};
use serde_json::{Value, json};

use crate::library::{Builder, Library, Slot, overlay_of};
use crate::rank::Ranker;
use crate::{embedder, server};

/// The `_meta` key of `initialize` that asks for the knowledge tools.
pub const META: &str = "dev.boriken.canoa/kb";
/// The name of the MCP server the host adds to a session.
pub const SERVER_NAME: &str = canoa::brand::KB_SERVER;
/// The built-in skill that says when to use the tools, delivered with a session that has them.
pub const SKILL_NAME: &str = canoa::brand::KB_SERVER;
const SKILL: &str = include_str!("canoa-kb.md");
/// The most passages the model of the `llm` mode is shown, when `[host.kb]` does not say.
const DEFAULT_CANDIDATES: usize = 10;
/// The most characters of a passage the model of the `llm` mode is shown, when `[host.kb]` does not say.
const DEFAULT_PASSAGE_CHARS: usize = 600;
/// The query embeddings remembered, when `[host.kb]` does not say.
const DEFAULT_QUERY_CACHE: usize = 256;
/// How long the model of the `llm` mode has to order them, when `[host.kb]` does not say.
const DEFAULT_LLM_SECS: u64 = 30;
/// Requests the host remembers an answer for.
const MAX_PENDING: usize = 64;
/// Sessions of one connection that hold a bearer.
const MAX_SESSIONS: usize = 256;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The built-in skill with the build's names put in.
fn skill() -> String {
    SKILL
        .replace("@SERVER@", canoa::brand::KB_SERVER)
        .replace("@NAME@", canoa::brand::NAME)
}

/// The files of the built-in skill, by path, for a session's skills.
pub fn skill_files() -> std::collections::BTreeMap<String, Vec<u8>> {
    [("SKILL.md".to_owned(), skill().into_bytes())].into()
}

/// The method of a message, which is all `is_initialize` reads of it.
#[derive(serde::Deserialize)]
struct Named {
    method: Option<String>,
}

/// Whether `message` is the client's `initialize`.
pub(crate) fn is_initialize(message: &[u8]) -> bool {
    contains(message, b"initialize")
        && serde_json::from_slice::<Named>(message)
            .is_ok_and(|named| named.method.as_deref() == Some("initialize"))
}

/// Whether an `initialize` asks for the knowledge tools.
pub fn asked_in(message: &[u8]) -> bool {
    if !contains(message, b"initialize") || !contains(message, META.as_bytes()) {
        return false;
    }
    let Ok(value) = serde_json::from_slice::<Value>(message) else {
        return false;
    };
    value.get("method") == Some(&json!("initialize"))
        && value
            .pointer("/params/_meta")
            .and_then(|meta| meta.get(META))
            == Some(&json!(true))
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

/// Who the agent is to the templates of the knowledge it reads, as coqui-aos takes it.
fn facts_of(caller: &KnowledgeCaller) -> CallerFacts {
    let mut facts = CallerFacts::new();
    if let Some(role) = &caller.role {
        facts = facts.role(role);
    }
    if let Some(profile) = &caller.profile {
        facts = facts.profile(profile);
    }
    for (name, value) in &caller.env {
        facts = facts.env(name, value).allow(name);
    }
    facts
}

/// What one bearer may do: read the knowledge of the overlays its connection applies.
pub(crate) struct Access {
    pub(crate) sources: Vec<Source>,
    /// The sources as the knowledge tools take them, in the same order.
    pub(crate) overlays: Vec<KnowledgeOverlay>,
    pub(crate) caller: CallerFacts,
    pub(crate) builder: Arc<Builder>,
    pub(crate) library: Arc<Library>,
    /// The network the connection's profile chose, which the requests made for its searches go through: its query's embedding and
    /// the model that orders passages. An index is made once for every connection that applies the overlay, so the documents'
    /// embeddings are asked through the process's network.
    pub(crate) network: Arc<Network>,
    pub(crate) calls: AtomicUsize,
}

impl Access {
    /// The index of `source`'s version, started the first time anyone asks.
    pub(crate) fn slot(&self, source: &Source) -> Arc<Slot> {
        self.library.slot(&self.builder, source)
    }
}

/// The bearers in force, by the digest of the token: the token itself is never kept.
pub(crate) type Tokens = BearerTable<Access>;

/// Bearers in force for the loopback server, keyed by the SHA-256 digest of the token.
pub(crate) struct BearerTable<A>(Mutex<HashMap<[u8; 32], Arc<A>>>);

impl<A> Default for BearerTable<A> {
    fn default() -> Self {
        Self(Mutex::new(HashMap::new()))
    }
}

impl<A> BearerTable<A> {
    pub(crate) fn add(&self, digest: [u8; 32], access: Arc<A>) {
        lock(&self.0).insert(digest, access);
    }

    pub(crate) fn find(&self, digest: &[u8; 32]) -> Option<Arc<A>> {
        lock(&self.0).get(digest).cloned()
    }

    pub(crate) fn remove(&self, digest: &[u8; 32]) {
        lock(&self.0).remove(digest);
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        lock(&self.0).len()
    }
}

/// Mints a random 32-byte bearer token as lowercase hex together with its SHA-256 digest.
fn mint_bearer() -> Option<(String, [u8; 32])> {
    let mut secret = [0_u8; 32];
    getrandom::fill(&mut secret).ok()?;
    let token = data_encoding::HEXLOWER.encode(&secret);
    let digest = canoa::loopback::digest(&token);
    Some((token, digest))
}

/// What the host holds for every connection: whether the tools are on, how indexes are made, and the server.
pub(crate) struct Hub {
    enabled: bool,
    builder: Option<Arc<Builder>>,
    library: Arc<Library>,
    /// What the host gives sessions their server entry through, and the models.
    host: Arc<dyn KnowledgeHost>,
    pub(crate) tokens: Arc<Tokens>,
    server: Mutex<Option<canoa::loopback::Listener>>,
}

impl Hub {
    /// The hub for `host`'s `[host.kb]` table. Indexes are kept under the host's state folder; with none the tools are off, since
    /// there is nowhere to keep them.
    pub(crate) fn new(host: Arc<dyn KnowledgeHost>) -> Arc<Self> {
        let config = &host.config();
        let state: Option<PathBuf> = host.state_dir();
        let models = host.models();
        let mut settings = Settings::default();
        // The knowledge of a served overlay is every file the tools serve, whatever its name.
        settings.include = vec!["**/*".to_owned()];
        if let Some(bytes) = config.chunk_bytes {
            settings.chunk_bytes = bytes;
        }
        if let Some(bytes) = config.overlap_bytes {
            settings.overlap_bytes = bytes;
        }
        settings.document_prefix = config
            .embedder
            .as_ref()
            .and_then(|embedder| embedder.document_prefix.clone())
            .unwrap_or_default();
        settings.query_prefix = config
            .embedder
            .as_ref()
            .and_then(|embedder| embedder.query_prefix.clone())
            .unwrap_or_default();
        let cache = Arc::new(embedder::QueryCache::new(
            config.query_cache.unwrap_or(DEFAULT_QUERY_CACHE),
        ));
        let embedder = config.embedder.as_ref().map(|each| {
            embedder::AssistEmbedder::new(
                Arc::clone(&models),
                &each.choice,
                &each.model,
                each.dimensions,
                Arc::clone(&cache),
            )
        });
        let ranker = config.ranker.as_ref().map(|each| {
            Ranker::new(
                Arc::clone(&models),
                &each.choice,
                &each.model,
                each.candidates.unwrap_or(DEFAULT_CANDIDATES),
                Duration::from_secs(each.timeout_seconds.unwrap_or(DEFAULT_LLM_SECS)),
                each.passage_chars.unwrap_or(DEFAULT_PASSAGE_CHARS),
            )
        });
        let providers = host.providers();
        let loaded = providers.list();
        let search_choice = config.search.as_ref().map(|each| each.choice.clone());
        let search_note = config
            .search
            .as_ref()
            .filter(|each| !loaded.iter().any(|provider| provider.info.id == each.choice))
            .map(|each| {
                format!(
                    "[host.kb.search] names {}, and no knowledge provider has that id: searched by the host's own index and every provider",
                    each.choice
                )
            });
        if let Some(note) = &search_note {
            tracing::warn!("{note}");
        }
        let builder = state.map(|state| {
            Arc::new(Builder {
                state,
                settings,
                embedder,
                knowledge: KnowledgeSettings::default(),
                ranker,
                search_note,
                search_choice,
                providers,
                provider_wait: config
                    .provider_seconds
                    .map_or(crate::providers::WAIT, Duration::from_secs),
            })
        });
        Arc::new(Self {
            enabled: config.tools.unwrap_or(true),
            builder,
            library: Arc::new(Library::default()),
            host,
            tokens: Arc::new(Tokens::default()),
            server: Mutex::new(None),
        })
    }

    /// Whether the tools are offered at all: they are on and there is a state folder to keep indexes in.
    pub(crate) fn is_on(&self) -> bool {
        self.enabled && self.builder.is_some()
    }

    /// The server's address, started the first time it is wanted.
    fn url(self: &Arc<Self>) -> Option<String> {
        let mut server = lock(&self.server);
        if server.is_none() {
            *server = server::start(self).ok();
        }
        server
            .as_ref()
            .map(|listener| format!("http://{}/mcp", listener.addr()))
    }

    /// The knowledge tools of one connection that applies what `knowledge` says, or `None` when they are off, there is no state to
    /// keep indexes in, or no overlay has knowledge. `asked` is whether the client's `initialize` asked for them. The requests made
    /// for its searches go through the network its profile chose, the process's when it chose none.
    pub(crate) fn for_connection(
        self: &Arc<Self>,
        knowledge: &Knowledge,
        asked: bool,
    ) -> Option<Arc<Link>> {
        let builder = self.builder.as_ref().filter(|_| self.enabled && asked)?;
        if knowledge.sources.is_empty() {
            return None;
        }
        Some(Arc::new(Link {
            hub: Arc::clone(self),
            access: Arc::new(Access {
                overlays: knowledge.sources.iter().map(overlay_of).collect(),
                sources: knowledge.sources.clone(),
                caller: facts_of(&knowledge.caller),
                builder: Arc::clone(builder),
                library: Arc::clone(&self.library),
                network: knowledge.network.clone().unwrap_or_else(Network::current),
                calls: AtomicUsize::new(0),
            }),
            state: Mutex::new(State::default()),
            closed: AtomicBool::new(false),
        }))
    }
}

/// A request of the client's the host remembers until the agent answers it.
enum Pending {
    Initialize,
    Open { digest: [u8; 32] },
}

#[derive(Default)]
struct State {
    /// The agent takes MCP servers over HTTP.
    http: bool,
    /// The ACP version the agent answered `initialize` in when it takes stdio servers, else 0.
    stdio: u64,
    pending: HashMap<String, Pending>,
    digests: Vec<[u8; 32]>,
}

/// One client connection that is given the knowledge tools.
pub(crate) struct Link {
    hub: Arc<Hub>,
    access: Arc<Access>,
    state: Mutex<State>,
    closed: AtomicBool,
}

impl Link {
    fn is_closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }

    /// Ends every bearer of the connection.
    pub(crate) fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
        let mut state = lock(&self.state);
        for digest in state.digests.drain(..) {
            self.hub.tokens.remove(&digest);
        }
    }

    fn remember(&self, id: String, pending: Pending) {
        let mut state = lock(&self.state);
        if state.pending.len() < MAX_PENDING {
            state.pending.insert(id, pending);
        }
    }

    /// A message from the client after the scope has checked it. A session request gets the host's entry added.
    #[allow(
        clippy::collapsible_match,
        reason = "the request id moves into the call, which a guard cannot do"
    )]
    pub(crate) fn client_said(self: &Arc<Self>, message: Vec<u8>) -> Vec<u8> {
        // JSON may escape any character, so a message with a backslash is read whatever its bytes say.
        if !(contains(&message, b"session/")
            || contains(&message, b"initialize")
            || message.contains(&b'\\'))
        {
            return message;
        }
        let Ok(mut value) = serde_json::from_slice::<Value>(&message) else {
            return message;
        };
        let (Some(method), Some(id)) = (
            value
                .get("method")
                .and_then(Value::as_str)
                .map(str::to_owned),
            value.get("id").map(Value::to_string),
        ) else {
            return message;
        };
        match method.as_str() {
            "initialize" => self.remember(id, Pending::Initialize),
            "session/new" | "session/load" | "session/resume" => {
                if self.open(&mut value, id) {
                    return serde_json::to_vec(&value).unwrap_or(message);
                }
            }
            _ => {}
        }
        message
    }

    /// Adds the host's MCP server, with a bearer of its own, to a session request. Whether the request was changed.
    // typed-boundary: free-form a session request is the client's own message, to which the server's entry is added
    fn open(self: &Arc<Self>, value: &mut Value, id: String) -> bool {
        let (http, stdio, count) = {
            let state = lock(&self.state);
            (state.http, state.stdio, state.digests.len())
        };
        if self.is_closed() || count >= MAX_SESSIONS || !(http || stdio > 0) {
            return false;
        }
        let Some(url) = self.hub.url() else {
            return false;
        };
        let Some((token, digest)) = mint_bearer() else {
            return false;
        };
        let entry = self
            .hub
            .host
            .mcp_entry(SERVER_NAME, &url, &token, http, stdio);
        let Some(servers) = value
            .get_mut("params")
            .and_then(Value::as_object_mut)
            .map(|params| params.entry("mcpServers").or_insert_with(|| json!([])))
            .and_then(Value::as_array_mut)
        else {
            return false;
        };
        servers.retain(|server| server.get("name").and_then(Value::as_str) != Some(SERVER_NAME));
        servers.push(entry);
        self.hub.tokens.add(digest, Arc::clone(&self.access));
        lock(&self.state).digests.push(digest);
        self.remember(id, Pending::Open { digest });
        tracing::debug!("a session was given the knowledge tools");
        true
    }

    /// A message from the agent, before it goes to the client.
    pub(crate) fn agent_said(&self, message: &[u8]) {
        if lock(&self.state).pending.is_empty() {
            return;
        }
        let Ok(value) = serde_json::from_slice::<Value>(message) else {
            return;
        };
        if value.get("method").is_some() {
            return;
        }
        let Some(id) = value.get("id").map(Value::to_string) else {
            return;
        };
        let pending = lock(&self.state).pending.remove(&id);
        let ok = value.get("result").filter(|_| value.get("error").is_none());
        match (pending, ok) {
            (Some(Pending::Initialize), Some(result)) => {
                let takes = |capability: Option<&Value>| {
                    capability.is_some_and(|said| said == &json!(true) || said.is_object())
                };
                let version = result
                    .get("protocolVersion")
                    .and_then(Value::as_u64)
                    .unwrap_or(1);
                let mut state = lock(&self.state);
                state.http = takes(
                    result
                        .pointer("/agentCapabilities/mcpCapabilities/http")
                        .or_else(|| result.pointer("/capabilities/session/mcp/http")),
                );
                // Version 1 has stdio in its baseline; version 2 says it.
                let stdio = version < 2 || takes(result.pointer("/capabilities/session/mcp/stdio"));
                state.stdio = if stdio { version } else { 0 };
            }
            // A session the agent did not open has no use for its bearer.
            (Some(Pending::Open { digest }), None) => {
                self.hub.tokens.remove(&digest);
                lock(&self.state).digests.retain(|held| *held != digest);
            }
            _ => {}
        }
    }
}
