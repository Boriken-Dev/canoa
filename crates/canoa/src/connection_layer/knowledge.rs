//! What a layer that serves the knowledge of a connection's overlays reaches of its host: the seam of the knowledge base.
//!
//! The overlays a connection applies, who its caller is and the network its profile chose are the host's to know; so are the folder
//! indexes are kept in, the `[host.kb]` table and the models that embed and order passages (the host's `assist` service, whose
//! backends are accounts, servers and harness sessions the person chose). A layer reaches them through [`KnowledgeHost`], which
//! [`LayerHost::knowledge`](super::LayerHost::knowledge) returns, and names none of them.

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::time::Duration;
use std::path::PathBuf;

use coqui_aos::{Document, OverlayTree};

use crate::kb_provider::{KbDocument, KbHits, KbProviderInfo, KbReadRequest, KbSearchRequest};
use crate::sdk::{ChatReply, ChatRequest, EmbedReply, EmbedRequest, RerankReply, RerankRequest};
use batey_net::network::Network;

/// An installed overlay as one connection applies it.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct KnowledgeSource {
    /// The name canoa.cfg gives it.
    pub identity: String,
    /// The tree digest its install record names, which its files were checked against.
    pub digest: String,
    /// Its files.
    pub tree: OverlayTree,
    /// Whether its rules and context are served through the tools and not put in the context.
    pub served: bool,
    /// The values the person gave its declared options, which its templates read.
    pub options: Document,
}

impl KnowledgeSource {
    /// An overlay called `identity` whose files, checked against `digest`, are `tree`; its context is put in the session.
    #[must_use]
    pub fn new(identity: impl Into<String>, digest: impl Into<String>, tree: OverlayTree) -> Self {
        Self {
            identity: identity.into(),
            digest: digest.into(),
            tree,
            served: false,
            options: Document::new(),
        }
    }

    /// Its rules and context are served through the tools and not put in the context.
    #[must_use]
    pub fn served(mut self, served: bool) -> Self {
        self.served = served;
        self
    }

    /// The values the person gave its declared options.
    #[must_use]
    pub fn options(mut self, options: Document) -> Self {
        self.options = options;
        self
    }
}

/// Who the agent is to the templates of the knowledge it reads: what the connection's profile and loadout are, and the session's
/// own variables.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct KnowledgeCaller {
    /// The loadout the connection started with.
    pub role: Option<String>,
    /// The profile it applies.
    pub profile: Option<String>,
    /// The session's own variables and their values; a sensitive one is never given to a template.
    pub env: Vec<(String, String)>,
}

impl KnowledgeCaller {
    /// A caller with a role, a profile and variables.
    #[must_use]
    pub fn new(role: Option<String>, profile: Option<String>, env: Vec<(String, String)>) -> Self {
        Self { role, profile, env }
    }
}

/// What the host knows of one connection that the knowledge of its sessions depends on.
#[derive(Clone, Debug, Default)]
#[non_exhaustive]
pub struct Knowledge {
    /// The overlays the connection applies, which its loadout chose.
    pub sources: Vec<KnowledgeSource>,
    /// Who its templates see.
    pub caller: KnowledgeCaller,
    /// The network its profile chose for the requests made for its searches; the process's when `None`.
    pub network: Option<Arc<Network>>,
}

impl Knowledge {
    /// What a connection that applies `sources` and is `caller` has.
    #[must_use]
    pub fn new(
        sources: Vec<KnowledgeSource>,
        caller: KnowledgeCaller,
        network: Option<Arc<Network>>,
    ) -> Self {
        Self {
            sources,
            caller,
            network,
        }
    }
}

/// What a model operation is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ModelOperation {
    /// Text in, text out.
    Complete,
    /// Texts to vectors.
    Embed,
    /// A query and passages to an order.
    Rerank,
}

/// An answer and the id of the backend that served it.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Served<T> {
    /// The answer.
    pub value: T,
    /// The id of the backend that served it.
    pub backend: String,
}

impl<T> Served<T> {
    /// `value`, served by `backend`.
    #[must_use]
    pub fn new(value: T, backend: impl Into<String>) -> Self {
        Self {
            value,
            backend: backend.into(),
        }
    }
}

/// The models the person chose for the host's own work. A `choice` is a backend id or `default`, which is what the host's
/// `[assist.OPERATION]` says for the operation.
pub trait KnowledgeModels: Send + Sync {
    /// Whether `choice` has a backend that can serve `operation`.
    fn can(&self, operation: ModelOperation, choice: &str) -> bool;

    /// The id of the first backend `choice` would ask for `operation`.
    fn backend(&self, operation: ModelOperation, choice: &str) -> Option<String>;

    /// A chat completion.
    ///
    /// # Errors
    ///
    /// Why no backend served it.
    fn complete(
        &self,
        network: &Arc<Network>,
        choice: &str,
        request: ChatRequest,
        timeout: Duration,
    ) -> Result<Served<ChatReply>, String>;

    /// Vectors of texts.
    ///
    /// # Errors
    ///
    /// Why no backend served it.
    fn embed(
        &self,
        network: &Arc<Network>,
        choice: &str,
        request: EmbedRequest,
        timeout: Duration,
    ) -> Result<Served<EmbedReply>, String>;

    /// An order of passages.
    ///
    /// # Errors
    ///
    /// Why no backend served it.
    fn rerank(
        &self,
        network: &Arc<Network>,
        choice: &str,
        request: RerankRequest,
        timeout: Duration,
    ) -> Result<Served<RerankReply>, String>;
}

/// `[host.kb]`: the knowledge tools, which search the knowledge an overlay ships. With no `embedder` an index holds words only
/// (BM25); with one, passages are also embedded by the backend the person chose, which Canoa never chooses for them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct KbConfig {
    /// `tools`: whether the host offers the knowledge tools to a session whose client asks for them (default true).
    pub tools: Option<bool>,
    /// `chunk_bytes`: the most bytes of a passage, its prefix included (4 to 65536; default 1024).
    pub chunk_bytes: Option<usize>,
    /// `overlap_bytes`: the most bytes of whole lines adjacent passages share (default 0).
    pub overlap_bytes: Option<usize>,
    /// `retry_seconds`: how long a backend that failed is left alone before it is asked again (default 60).
    pub retry_seconds: Option<u64>,
    /// `query_cache`: how many query embeddings are remembered (default 256).
    pub query_cache: Option<usize>,
    /// `provider_seconds`: how long a search or a read waits for a knowledge provider before leaving it out (default 15).
    pub provider_seconds: Option<u64>,
    /// `[host.kb.embedder]`: what matches by meaning.
    pub embedder: Option<KbEmbedder>,
    /// `[host.kb.ranker]`: what puts the best passages first.
    pub ranker: Option<KbRanker>,
    /// `[host.kb.search]`: the knowledge provider, by id, that a search asks beside the overlays' own index and no other.
    pub search: Option<KbSearch>,
}

/// `[host.kb.embedder]`.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct KbEmbedder {
    /// `use`: a backend id (`openai:work`, `local`), or `default` for what `[assist.embed]` chooses.
    pub choice: String,
    /// `model`: the exact model that makes the vectors; saved with each index.
    pub model: String,
    /// `dimensions`: the vector length asked for, where the model allows it.
    pub dimensions: Option<u32>,
    /// `document_prefix`: text put before each passage when it is embedded, for models that ask for one.
    pub document_prefix: Option<String>,
    /// `query_prefix`: text put before a query when it is embedded.
    pub query_prefix: Option<String>,
}

impl KbEmbedder {
    /// An embedder that makes vectors with `model` through `choice`.
    #[must_use]
    pub fn new(choice: impl Into<String>, model: impl Into<String>) -> Self {
        Self {
            choice: choice.into(),
            model: model.into(),
            dimensions: None,
            document_prefix: None,
            query_prefix: None,
        }
    }
}

/// `[host.kb.ranker]`.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct KbRanker {
    /// `use`: a backend id, or `default` for what `[assist.rerank]` chooses (a chat model by `[assist.complete]` where no
    /// backend reranks).
    pub choice: String,
    /// `model`: the exact model that orders the passages.
    pub model: String,
    /// `candidates`: the most passages the model is shown (default 10, 1 to 100).
    pub candidates: Option<usize>,
    /// `timeout_seconds`: how long one ordering may take before the search answers without it (default 30).
    pub timeout_seconds: Option<u64>,
    /// `passage_chars`: the most characters of one passage the model is shown (default 600).
    pub passage_chars: Option<usize>,
}

impl KbRanker {
    /// A ranker that orders passages with `model` through `choice`.
    #[must_use]
    pub fn new(choice: impl Into<String>, model: impl Into<String>) -> Self {
        Self {
            choice: choice.into(),
            model: model.into(),
            candidates: None,
            timeout_seconds: None,
            passage_chars: None,
        }
    }
}

/// `[host.kb.search]`.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct KbSearch {
    /// `use`: the provider that searches.
    pub choice: String,
}

impl KbSearch {
    /// A search done by the provider `choice`.
    #[must_use]
    pub fn new(choice: impl Into<String>) -> Self {
        Self {
            choice: choice.into(),
        }
    }
}

/// A `kb_provider` the host loaded.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct LoadedProvider {
    /// What the provider says it is.
    pub info: KbProviderInfo,
    /// The entry or extension of canoa.cfg that loads it.
    pub origin: String,
}

impl LoadedProvider {
    /// A provider described by `info`, loaded by `origin`.
    #[must_use]
    pub fn new(info: KbProviderInfo, origin: impl Into<String>) -> Self {
        Self {
            info,
            origin: origin.into(),
        }
    }
}

/// The `kb_provider`s the host loaded, which a search fans out to. A call blocks until the provider answers: the layer decides how
/// long it waits.
pub trait KnowledgeProviders: Send + Sync {
    /// The providers, each once; one whose id an earlier took, or that cannot be described, is not listed.
    fn list(&self) -> Vec<LoadedProvider>;

    /// What the provider `provider` finds for `request`.
    ///
    /// # Errors
    ///
    /// Why it did not answer, in words.
    fn search(&self, provider: &str, request: KbSearchRequest) -> Result<KbHits, String>;

    /// The document the provider `provider` reads for `request`.
    ///
    /// # Errors
    ///
    /// Why it did not answer, in words.
    fn read(&self, provider: &str, request: KbReadRequest) -> Result<KbDocument, String>;
}

/// What a layer reaches of its host to serve knowledge.
pub trait KnowledgeHost: Send + Sync {
    /// The `[host.kb]` table.
    fn config(&self) -> KbConfig;

    /// The folder the indexes are kept in: with none the tools are off, since there is nowhere to keep them.
    fn state_dir(&self) -> Option<PathBuf>;

    /// The models that embed and order passages.
    fn models(&self) -> Arc<dyn KnowledgeModels>;

    /// The `kb_provider`s the host loaded.
    fn providers(&self) -> Arc<dyn KnowledgeProviders>;

    /// What the host knows of `connection` (the id its layers were opened with), once its profile is applied; `None` before, and
    /// for a connection that has no profile.
    fn connection(&self, connection: &str) -> Option<Arc<Knowledge>>;

    /// The `mcpServers` entry that gives a session the MCP server at `url` behind `token`: over HTTP, or through the host's stdio
    /// bridge when `http` is false, in the ACP version `acp_version` says.
    // typed-boundary: free-form an `mcpServers` entry is the agent's own ACP shape, which the host writes
    fn mcp_entry(
        &self,
        name: &str,
        url: &str,
        token: &str,
        http: bool,
        acp_version: u64,
    ) -> serde_json::Value;
}
