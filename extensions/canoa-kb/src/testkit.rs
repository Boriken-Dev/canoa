//! Stand-ins of what the host gives the layer: its `[host.kb]` table, a state folder, the models and what each connection applied. No
//! host, no account, no server, no network.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

use alloc::sync::Arc;
use core::time::Duration;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

use batey_net::network::Network;
use canoa::connection_layer::knowledge::{
    KbConfig, Knowledge, KnowledgeHost, KnowledgeModels, KnowledgeProviders, LoadedProvider,
    ModelOperation, Served,
};
use canoa::kb_provider::{KbDocument, KbHits, KbProviderInfo, KbReadRequest, KbSearchRequest};
use canoa::sdk::{
    ChatReply, ChatRequest, EmbedReply, EmbedRequest, Ranked, RerankReply, RerankRequest,
};
use serde_json::{Value, json};

/// The topics the stand-in's vectors are made of: a text that mentions one of a group's words is of that topic, so two texts that
/// share no word are close when they share a topic, which is what a model that matches by meaning does.
const TOPICS: [&[&str]; 4] = [
    &["water", "boat", "canoe", "river", "paddle"],
    &["food", "bread", "soup", "kitchen", "cook"],
    &["code", "rust", "compiler", "function", "bug"],
    &["music", "song", "guitar", "drum", "chord"],
];

/// The vector of `text` by topic: how much it says of each.
pub(crate) fn topic_vector(text: &str) -> Vec<f32> {
    let lower = text.to_lowercase();
    TOPICS
        .iter()
        .map(|words| {
            #[allow(clippy::cast_precision_loss)]
            let count = words.iter().filter(|word| lower.contains(*word)).count() as f32;
            count
        })
        .collect()
}

/// The vector of `text` by hashed word counts: eight slots, for the tests that need an embedding with no topics.
pub(crate) fn hashed_vector(text: &str) -> Vec<f32> {
    let mut vector = vec![0.0_f32; 8];
    for word in text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
    {
        let slot = word
            .to_lowercase()
            .bytes()
            .fold(7_usize, |hash, byte| hash * 31 + usize::from(byte))
            % 8;
        vector[slot] += 1.0;
    }
    if vector.iter().all(|value| *value == 0.0) {
        vector[0] = 1.0;
    }
    vector
}

/// What an embedding is made by.
pub(crate) type EmbedBy = Box<dyn Fn(&[String]) -> Result<Vec<Vec<f32>>, String> + Send + Sync>;
/// What a chat is answered by: the request and how long the model has.
pub(crate) type ChatBy =
    Box<dyn Fn(&ChatRequest, Duration) -> Result<String, String> + Send + Sync>;
/// What an ordering is answered by: the request and how long the model has; the passages' numbers with a score each.
pub(crate) type RerankBy =
    Box<dyn Fn(&RerankRequest, Duration) -> Result<Vec<(u32, f64)>, String> + Send + Sync>;

/// The models of a test: each operation is served by a closure, or not served at all.
pub(crate) struct Models {
    /// The id the backend says it is.
    pub(crate) backend: String,
    pub(crate) embed: Option<EmbedBy>,
    pub(crate) complete: Option<ChatBy>,
    pub(crate) rerank: Option<RerankBy>,
    /// Texts embedded.
    pub(crate) embedded: AtomicUsize,
    /// The network each request carried, in order.
    pub(crate) networks: Mutex<Vec<Arc<Network>>>,
    /// The timeouts each request carried, in order.
    pub(crate) timeouts: Mutex<Vec<Duration>>,
}

impl Models {
    /// Models that serve nothing.
    pub(crate) fn none() -> Self {
        Self {
            backend: "stand".to_owned(),
            embed: None,
            complete: None,
            rerank: None,
            embedded: AtomicUsize::new(0),
            networks: Mutex::new(Vec::new()),
            timeouts: Mutex::new(Vec::new()),
        }
    }

    /// Embeds with `by`.
    pub(crate) fn embedding(mut self, by: EmbedBy) -> Self {
        self.embed = Some(by);
        self
    }

    /// Answers a chat with `by`.
    pub(crate) fn chatting(mut self, by: ChatBy) -> Self {
        self.complete = Some(by);
        self
    }

    /// Orders passages with `by`.
    pub(crate) fn reranking(mut self, by: RerankBy) -> Self {
        self.rerank = Some(by);
        self
    }

    /// Models that do everything by topic: vectors by the topics' words, an order by how much a passage shares the query's topics.
    pub(crate) fn by_topic() -> Self {
        Self::none()
            .embedding(Box::new(|inputs| {
                Ok(inputs.iter().map(|text| topic_vector(text)).collect())
            }))
            .chatting(Box::new(|_, _| Ok(String::new())))
            .reranking(Box::new(|request, _| {
                let query = topic_vector(&request.query);
                let mut ranked: Vec<(u32, f64)> = request
                    .passages
                    .iter()
                    .enumerate()
                    .map(|(at, text)| {
                        let score: f32 = topic_vector(text)
                            .iter()
                            .zip(&query)
                            .map(|(a, b)| a * b)
                            .sum();
                        (u32::try_from(at).unwrap_or(u32::MAX), f64::from(score))
                    })
                    .collect();
                ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
                Ok(ranked)
            }))
    }

    fn serves(&self, operation: ModelOperation) -> bool {
        match operation {
            ModelOperation::Embed => self.embed.is_some(),
            ModelOperation::Complete => self.complete.is_some(),
            ModelOperation::Rerank => self.rerank.is_some(),
            _ => false,
        }
    }

    fn note(&self, network: &Arc<Network>, timeout: Duration) {
        self.networks
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(Arc::clone(network));
        self.timeouts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(timeout);
    }
}

impl KnowledgeModels for Models {
    fn can(&self, operation: ModelOperation, _choice: &str) -> bool {
        self.serves(operation)
    }

    fn backend(&self, operation: ModelOperation, _choice: &str) -> Option<String> {
        self.serves(operation).then(|| self.backend.clone())
    }

    fn complete(
        &self,
        network: &Arc<Network>,
        _choice: &str,
        request: ChatRequest,
        timeout: Duration,
    ) -> Result<Served<ChatReply>, String> {
        self.note(network, timeout);
        let by = self.complete.as_ref().ok_or("no chat model")?;
        by(&request, timeout).map(|said| Served::new(ChatReply::new(said), &self.backend))
    }

    fn embed(
        &self,
        network: &Arc<Network>,
        _choice: &str,
        request: EmbedRequest,
        timeout: Duration,
    ) -> Result<Served<EmbedReply>, String> {
        self.note(network, timeout);
        let by = self.embed.as_ref().ok_or("no embedding model")?;
        let vectors = by(&request.inputs)?;
        self.embedded
            .fetch_add(request.inputs.len(), Ordering::SeqCst);
        Ok(Served::new(EmbedReply::new(vectors), &self.backend))
    }

    fn rerank(
        &self,
        network: &Arc<Network>,
        _choice: &str,
        request: RerankRequest,
        timeout: Duration,
    ) -> Result<Served<RerankReply>, String> {
        self.note(network, timeout);
        let by = self.rerank.as_ref().ok_or("no rerank model")?;
        let ranked = by(&request, timeout)?
            .into_iter()
            .map(|(at, score)| Ranked::new(at, score))
            .collect();
        Ok(Served::new(RerankReply::new(ranked), &self.backend))
    }
}

/// What a stand-in provider answers a search with.
pub(crate) type SearchBy = Box<dyn Fn(&KbSearchRequest) -> Result<KbHits, String> + Send + Sync>;

/// One provider of a test: what it says it is, how it searches, and the documents it reads.
pub(crate) struct Stand {
    pub(crate) info: KbProviderInfo,
    pub(crate) search: SearchBy,
    /// How long a search takes before it answers.
    pub(crate) delay: Duration,
    /// The documents by reference.
    pub(crate) documents: Vec<(String, KbDocument)>,
    /// The searches it was asked, in order.
    pub(crate) asked: Mutex<Vec<KbSearchRequest>>,
}

impl Stand {
    /// A provider described by `info` that finds nothing.
    pub(crate) fn new(info: KbProviderInfo) -> Self {
        Self {
            info,
            search: Box::new(|_| Ok(KbHits::new(Vec::new()))),
            delay: Duration::ZERO,
            documents: Vec::new(),
            asked: Mutex::new(Vec::new()),
        }
    }

    /// Searches with `by`.
    pub(crate) fn searching(mut self, by: SearchBy) -> Self {
        self.search = by;
        self
    }

    /// Takes `delay` to answer a search.
    pub(crate) fn slowly(mut self, delay: Duration) -> Self {
        self.delay = delay;
        self
    }

    /// Reads `document` for `reference`.
    pub(crate) fn reading(mut self, reference: &str, document: KbDocument) -> Self {
        self.info.reads = true;
        self.documents.push((reference.to_owned(), document));
        self
    }
}

/// The providers of a test.
#[derive(Default)]
pub(crate) struct Providers(pub(crate) Vec<Stand>);

impl Providers {
    fn find(&self, id: &str) -> Result<&Stand, String> {
        self.0
            .iter()
            .find(|stand| stand.info.id == id)
            .ok_or_else(|| format!("no knowledge provider {id}"))
    }

    /// The searches the provider `id` was asked.
    pub(crate) fn asked(&self, id: &str) -> Vec<KbSearchRequest> {
        self.find(id)
            .map(|stand| {
                stand
                    .asked
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .clone()
            })
            .unwrap_or_default()
    }
}

impl KnowledgeProviders for Providers {
    fn list(&self) -> Vec<LoadedProvider> {
        self.0
            .iter()
            .map(|stand| LoadedProvider::new(stand.info.clone(), "stand"))
            .collect()
    }

    fn search(&self, provider: &str, request: KbSearchRequest) -> Result<KbHits, String> {
        let stand = self.find(provider)?;
        stand
            .asked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(request.clone());
        std::thread::sleep(stand.delay);
        (stand.search)(&request)
    }

    fn read(&self, provider: &str, request: KbReadRequest) -> Result<KbDocument, String> {
        let stand = self.find(provider)?;
        stand
            .documents
            .iter()
            .find(|(reference, _)| *reference == request.reference)
            .map(|(_, document)| document.clone())
            .ok_or_else(|| format!("no document {}", request.reference))
    }
}

/// The host of a test.
pub(crate) struct Host {
    config: KbConfig,
    state: Option<PathBuf>,
    models: Arc<Models>,
    providers: Arc<Providers>,
    connections: Mutex<HashMap<String, Arc<Knowledge>>>,
}

impl Host {
    /// A host with `config`, keeping indexes under `state`, whose models are `models`.
    pub(crate) fn new(config: KbConfig, state: Option<PathBuf>, models: Arc<Models>) -> Arc<Self> {
        Arc::new(Self {
            config,
            state,
            models,
            providers: Arc::new(Providers::default()),
            connections: Mutex::new(HashMap::new()),
        })
    }

    /// A host that has loaded the knowledge providers `providers`.
    pub(crate) fn with_providers(
        config: KbConfig,
        state: Option<PathBuf>,
        models: Arc<Models>,
        providers: Arc<Providers>,
    ) -> Arc<Self> {
        Arc::new(Self {
            config,
            state,
            models,
            providers,
            connections: Mutex::new(HashMap::new()),
        })
    }

    /// What `connection`'s profile applied.
    pub(crate) fn offer(&self, connection: &str, knowledge: Knowledge) {
        self.connections
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(connection.to_owned(), Arc::new(knowledge));
    }
}

/// The name of the variable the bridge is told the address in.
pub(crate) const URL_VAR: &str = "STAND_MCP_URL";
/// The name of the variable the bridge is told the bearer in.
pub(crate) const TOKEN_VAR: &str = "STAND_MCP_TOKEN";

impl KnowledgeHost for Host {
    fn config(&self) -> KbConfig {
        self.config.clone()
    }

    fn state_dir(&self) -> Option<PathBuf> {
        self.state.clone()
    }

    fn models(&self) -> Arc<dyn KnowledgeModels> {
        Arc::clone(&self.models) as Arc<dyn KnowledgeModels>
    }

    fn providers(&self) -> Arc<dyn KnowledgeProviders> {
        Arc::clone(&self.providers) as Arc<dyn KnowledgeProviders>
    }

    fn connection(&self, connection: &str) -> Option<Arc<Knowledge>> {
        self.connections
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(connection)
            .cloned()
    }

    fn mcp_entry(&self, name: &str, url: &str, token: &str, http: bool, acp_version: u64) -> Value {
        if http {
            return json!({
                "type": "http",
                "name": name,
                "url": url,
                "headers": [{"name": "Authorization", "value": format!("Bearer {token}")}],
            });
        }
        let mut entry = json!({
            "name": name,
            "command": "canoa",
            "args": ["mcp-bridge"],
            "env": [
                {"name": URL_VAR, "value": url},
                {"name": TOKEN_VAR, "value": token},
            ],
        });
        if acp_version >= 2 {
            entry["type"] = json!("stdio");
        }
        entry
    }
}
