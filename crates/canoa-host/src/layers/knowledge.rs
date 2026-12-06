//! What the host reaches the knowledge base through (`canoa::connection_layer::knowledge`): the `[host.kb]` table, the state folder,
//! the `assist` service as the models that embed and order passages, and what each connection's profile applied.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "locks are std's"
)]

use alloc::sync::Arc;
use core::time::Duration;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use canoa::connection_layer::knowledge::{
    KbConfig, Knowledge, KnowledgeHost, KnowledgeModels, KnowledgeProviders, ModelOperation, Served,
};
use canoa::network::Network;
use canoa::sdk::{ChatReply, ChatRequest, EmbedReply, EmbedRequest, RerankReply, RerankRequest};
use serde_json::Value;

use crate::assist::{Assist, Operation};
use crate::delegate::BridgeCommand;
use crate::kb_providers::ProviderCatalog;

fn operation(operation: ModelOperation) -> Operation {
    match operation {
        ModelOperation::Complete => Operation::Complete,
        ModelOperation::Embed => Operation::Embed,
        ModelOperation::Rerank => Operation::Rerank,
        _ => Operation::Complete,
    }
}

/// The host's `assist` service as the models a layer asks.
pub(crate) struct AssistModels(pub(crate) Arc<Assist>);

impl KnowledgeModels for AssistModels {
    fn can(&self, wanted: ModelOperation, choice: &str) -> bool {
        self.0.can(operation(wanted), choice)
    }

    fn backend(&self, wanted: ModelOperation, choice: &str) -> Option<String> {
        self.0.first(operation(wanted), choice)
    }

    fn complete(
        &self,
        network: &Arc<Network>,
        choice: &str,
        request: ChatRequest,
        timeout: Duration,
    ) -> Result<Served<ChatReply>, String> {
        self.0
            .complete(network, choice, request, timeout)
            .map(|done| Served::new(done.value, done.backend))
    }

    fn embed(
        &self,
        network: &Arc<Network>,
        choice: &str,
        request: EmbedRequest,
        timeout: Duration,
    ) -> Result<Served<EmbedReply>, String> {
        self.0
            .embed(network, choice, request, timeout)
            .map(|done| Served::new(done.value, done.backend))
    }

    fn rerank(
        &self,
        network: &Arc<Network>,
        choice: &str,
        request: RerankRequest,
        timeout: Duration,
    ) -> Result<Served<RerankReply>, String> {
        self.0
            .rerank(network, choice, request, timeout)
            .map(|done| Served::new(done.value, done.backend))
    }
}

/// What the host holds for the knowledge base.
pub(crate) struct HostKnowledge {
    config: KbConfig,
    state: Option<PathBuf>,
    bridge: BridgeCommand,
    models: Arc<AssistModels>,
    /// The knowledge providers the host loaded.
    providers: Arc<ProviderCatalog>,
    /// What each connection's profile applied, by the id its layers were opened with, until it ends.
    connections: Mutex<HashMap<String, Arc<Knowledge>>>,
}

impl HostKnowledge {
    pub(crate) fn new(
        config: &KbConfig,
        state: Option<PathBuf>,
        bridge: BridgeCommand,
        assist: Arc<Assist>,
        providers: Arc<ProviderCatalog>,
    ) -> Arc<Self> {
        Arc::new(Self {
            config: config.clone(),
            state,
            bridge,
            models: Arc::new(AssistModels(assist)),
            providers,
            connections: Mutex::new(HashMap::new()),
        })
    }

    /// What `connection`'s profile applied, which its layers read from now on.
    pub(crate) fn offer(&self, connection: &str, knowledge: Knowledge) {
        self.connections
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(connection.to_owned(), Arc::new(knowledge));
    }

    /// The connection ended.
    pub(crate) fn forget(&self, connection: &str) {
        self.connections
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(connection);
    }
}

impl KnowledgeHost for HostKnowledge {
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
        crate::loopback::server_entry(
            name,
            url,
            token,
            (!http).then_some(&self.bridge),
            acp_version,
        )
    }
}

#[cfg(test)]
mod tests {
    use canoa::connection_layer::knowledge::{KnowledgeCaller, KnowledgeSource};
    use coqui_aos::OverlayTree;

    use super::*;
    use crate::assist::testing::StandIn;

    fn bridge() -> BridgeCommand {
        BridgeCommand {
            program: "canoa".to_owned(),
            args: vec!["mcp-bridge".to_owned()],
        }
    }

    fn host(assist: Arc<Assist>) -> Arc<HostKnowledge> {
        let mut config = KbConfig::default();
        config.chunk_bytes = Some(512);
        HostKnowledge::new(
            &config,
            Some(PathBuf::from("state")),
            bridge(),
            assist,
            ProviderCatalog::none(),
        )
    }

    #[test]
    fn the_host_hands_over_its_table_its_state_and_what_a_connection_applied() {
        let host = host(Assist::none());
        assert_eq!(host.config().chunk_bytes, Some(512));
        assert_eq!(host.state_dir(), Some(PathBuf::from("state")));
        assert!(host.connection("c1").is_none());
        let source = KnowledgeSource::new(
            "team",
            "sha256:aa",
            OverlayTree::from_texts([("a.md", "x")]),
        );
        host.offer(
            "c1",
            Knowledge::new(
                vec![source],
                KnowledgeCaller::new(Some("role".into()), Some("profile".into()), Vec::new()),
                None,
            ),
        );
        let held = host.connection("c1").expect("what the profile applied");
        assert_eq!(held.sources[0].identity, "team");
        assert_eq!(held.caller.role.as_deref(), Some("role"));
        assert!(host.connection("c2").is_none());
        host.forget("c1");
        assert!(host.connection("c1").is_none());
    }

    #[test]
    fn a_session_entry_is_over_http_or_the_stdio_bridge() {
        let host = host(Assist::none());
        let http = host.mcp_entry("canoa-kb", "http://127.0.0.1:9/mcp", "tok", true, 1);
        assert_eq!(http["type"], "http");
        assert_eq!(http["headers"][0]["value"], "Bearer tok");
        let stdio = host.mcp_entry("canoa-kb", "http://127.0.0.1:9/mcp", "tok", false, 2);
        assert_eq!(stdio["command"], "canoa");
        assert_eq!(stdio["type"], "stdio");
    }

    #[test]
    fn the_models_are_the_assist_service_and_its_choice_of_backend() {
        let stand = StandIn::new("stand", &[Operation::Embed]);
        let assist = Assist::new(
            vec![Arc::clone(&stand) as Arc<dyn crate::assist::Backend>],
            indexmap::IndexMap::new(),
            crate::assist::DEFAULT_RETRY,
        );
        let models = host(assist).models();
        assert!(models.can(ModelOperation::Embed, "default"));
        assert!(!models.can(ModelOperation::Rerank, "default"));
        assert_eq!(
            models.backend(ModelOperation::Embed, "default").as_deref(),
            Some("stand")
        );
        let network = Network::current();
        let served = models
            .embed(
                &network,
                "default",
                EmbedRequest::new("m", vec!["one".to_owned()]),
                Duration::from_secs(5),
            )
            .expect("served");
        assert_eq!(served.backend, "stand");
        assert_eq!(served.value.vectors.len(), 1);
        assert!(
            models
                .rerank(
                    &network,
                    "default",
                    RerankRequest::new("m", "q", vec!["a".to_owned()]),
                    Duration::from_secs(5)
                )
                .is_err()
        );
    }
}
