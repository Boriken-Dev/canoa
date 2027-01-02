//! The parameters and the rows of `kb/offers` and `kb/test`.

use coqui_acp_api::ModelInfo;
use coqui_acp_api::guatiao::FromValue;
use serde::{Deserialize, Serialize};

/// What `kb/offers` takes.
#[derive(FromValue, Debug, Clone, Default, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(super) struct OffersParams {
    /// The offer whose models are asked for.
    pub offer: Option<String>,
}

/// What `kb/test` takes.
#[derive(FromValue, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(super) struct TestParams {
    /// `embedder`, `ranker` or `provider`.
    pub role: Option<String>,
    /// The backend choice to try; the default choice when absent.
    #[map(rename = "use")]
    pub choice: Option<String>,
    /// The model to try, which an embedder and a ranker need.
    pub model: Option<String>,
    /// The knowledge provider to search, which the role `provider` needs.
    pub provider: Option<String>,
    /// What to search it for; a word of the host's own when absent.
    pub query: Option<String>,
    /// A reference to read from the provider instead of searching it.
    pub reference: Option<String>,
    /// The length of the vectors an embedder is asked for.
    pub dimensions: Option<u64>,
    /// How long to wait, in seconds.
    pub timeout_seconds: Option<u64>,
}

/// What a model says of its size, when it says anything.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Limits {
    pub context_tokens: Option<u64>,
    pub max_output_tokens: Option<u64>,
    pub dimensions: Option<u64>,
    pub dimensions_adjustable: bool,
}

/// A model of a backend.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct ModelRow {
    pub id: String,
    pub capabilities: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limits: Option<Limits>,
}

impl From<&ModelInfo> for ModelRow {
    fn from(model: &ModelInfo) -> Self {
        Self {
            id: model.id.clone(),
            capabilities: model.capabilities.clone(),
            name: model.name.clone(),
            description: model.description.clone(),
            limits: model.limits.as_ref().map(|limits| Limits {
                context_tokens: limits.context_tokens,
                max_output_tokens: limits.max_output_tokens,
                dimensions: limits.dimensions,
                dimensions_adjustable: limits.dimensions_adjustable,
            }),
        }
    }
}

/// The models a backend lists for an operation, or why it could not.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub(super) enum Models {
    Listed {
        listed: bool,
        offered: Vec<ModelRow>,
        unreported: Vec<ModelRow>,
    },
    Failed {
        listed: bool,
        why: String,
    },
}

/// A backend that serves an operation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Backend {
    pub id: String,
    pub title: String,
    pub kind: String,
    pub location: String,
    pub address: Option<String>,
    /// Its models, for the offer a call names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub models: Option<Models>,
}

/// One operation of the host's model work, the backends that serve it and how canoa.cfg orders them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct OperationRow {
    pub id: String,
    pub title: String,
    pub capability: String,
    #[serde(rename = "use")]
    pub choice: Option<String>,
    pub fallback: Vec<String>,
    pub asked: Vec<String>,
    pub problem: Option<String>,
    pub offers: Vec<Backend>,
}

/// An agent the person could offer as a backend.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Harness {
    pub source: String,
    pub accounts: Vec<String>,
    pub profiles: Vec<String>,
}

/// How the pool of sessions the backends use is bounded.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Pool {
    pub idle_seconds: u64,
    pub max_sessions: usize,
}

/// A knowledge provider a library of this host offers: a `kb_provider` a search is also asked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct ProviderRow {
    pub id: String,
    pub title: String,
    pub help: Option<String>,
    /// The overlays it covers; none means every connection may search it.
    pub overlays: Vec<String>,
    pub reads: bool,
    /// The entry or extension of canoa.cfg that loads it.
    pub origin: String,
}

/// `kb/offers`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct KbOffers {
    pub operations: Vec<OperationRow>,
    pub harnesses: Vec<Harness>,
    pub pool: Pool,
    pub providers: Vec<ProviderRow>,
}

/// `kb/test`: what came back from the sample, or `ok: false` and why.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub(super) enum Tried {
    Embedded {
        ok: bool,
        backend: String,
        model: String,
        vectors: usize,
        length: usize,
        ms: u64,
    },
    Ranked {
        ok: bool,
        order: Vec<usize>,
        best_first: bool,
        native: bool,
        model: String,
        ms: u64,
    },
    Provided {
        ok: bool,
        provider: String,
        hits: Vec<HitRow>,
        note: Option<String>,
        ms: u64,
    },
    Read {
        ok: bool,
        provider: String,
        reference: String,
        title: String,
        text: String,
        ms: u64,
    },
    Failed {
        ok: bool,
        why: String,
        ms: u64,
    },
}

/// A hit of a knowledge provider tried with `kb/test`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct HitRow {
    pub title: String,
    pub text: String,
    pub reference: String,
    pub score: f64,
}
