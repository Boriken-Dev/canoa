//! The parameters and the rows of the `store/*` methods that carry what a provider says: the stores, the Store types, a type's
//! models, and what a job reports.

use coqui_acp_api::guatiao::FromValue;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// What a method that names one store takes.
#[derive(FromValue, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(super) struct StoreParams {
    /// The id of the store provider.
    pub provider: String,
}

/// What `store/list` and `store/overview` take.
#[derive(FromValue, Debug, Clone, Default, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(super) struct ListParams {
    /// `agents` (the default) or `programs`.
    pub kind: Option<String>,
}

/// One store of `store/list`: what its provider says of it and where it comes from.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct StoreRow {
    /// What the store's provider describes it with, as its kind writes it.
    #[serde(flatten)]
    pub info: Map<String, Value>,
    pub provider: String,
    /// The library that offers the store (a program store).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub library: Option<String>,
    /// The Store type that claims the store.
    #[serde(default, rename = "type", skip_serializing_if = "Option::is_none")]
    pub of_type: Option<String>,
    /// The library's own name for itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub library_title: Option<String>,
}

/// `store/list`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct StoreList {
    pub stores: Vec<StoreRow>,
}

/// One store of `store/overview`: its row with the copies found, or why they could not be, and the newest version kept.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct OverviewRow {
    #[serde(flatten)]
    pub row: StoreRow,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub report: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest: Option<Value>,
}

/// `store/overview`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Overview {
    pub stores: Vec<OverviewRow>,
}

/// The model store a Store type lists its models with.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct TypeModels {
    pub provider: Option<String>,
    pub title: String,
}

/// One Store type of `store/extensions`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct TypeRow {
    pub id: String,
    pub title: String,
    pub icon: Option<String>,
    pub stores: Vec<String>,
    pub extension: String,
    pub extension_title: String,
    pub publisher: String,
    pub models: Option<TypeModels>,
}

/// `store/extensions`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Types {
    pub types: Vec<TypeRow>,
}

/// `store/rollback`: the version the copy went back to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct RolledBack {
    pub provider: String,
    pub version: String,
    pub dir: String,
}

/// `store/remove`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Removed {
    pub provider: String,
    pub removed: bool,
}

/// What `store/apply` reports when a job ends.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Applied {
    pub applied: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lines: Option<Vec<String>>,
}

/// The parameters of a `store/progress` notification.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Progress {
    /// The id of the request the job answers.
    pub id: Value,
    pub job: String,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fraction: Option<f64>,
}

/// The parameters of a `store/job` notification: the job's row as its state changed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct JobChanged {
    pub id: Value,
    pub job: Value,
}

/// What `store/plan` takes.
#[derive(FromValue, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(super) struct PlanParams {
    /// The id of the store provider.
    pub provider: String,
    /// `install`, `update` or `uninstall`.
    pub action: String,
    pub channel: Option<String>,
    pub version: Option<String>,
}

/// The answer of `store/queue`, `store/job_cancel` and `store/job_answer`: the job's row.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct JobRow {
    pub job: Value,
}

/// `store/jobs`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct JobRows {
    pub jobs: Vec<Value>,
}

/// The answer of `store/apply` to the request `id`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Reply {
    pub jsonrpc: canoa::jsonrpc::Version,
    pub id: Value,
    pub result: Value,
}

/// A build of a model, as the type's `model_store` lists it, with the settings canoa.cfg keeps for it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Build {
    #[serde(flatten)]
    pub build: Map<String, Value>,
    pub values: Map<String, Value>,
}

/// A model of `store/models`: the row its `model_store` listed, and what the host adds to it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct ModelShown {
    /// The row as the provider's kind writes it (without its builds).
    #[serde(flatten)]
    pub row: Map<String, Value>,
    /// Where a catalog listed it from, for a row a catalog listed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catalog: Option<crate::store::catalog_rows::CatalogInfo>,
    /// The algorithm its files' digests are made with (`SHA-256`, several joined by `, `); `null` when a file has none.
    pub verified: Option<String>,
    /// What canoa.cfg keeps for it.
    pub values: Map<String, Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub builds: Option<Vec<Build>>,
}

/// What a Store type says of the settings of its models.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct TypeSettings {
    pub help: Option<String>,
    pub schema: Value,
    pub form: Option<Value>,
}

/// The program a type's models run on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct ProgramRow {
    pub provider: String,
    pub title: String,
    pub installed: bool,
}

/// `store/models`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct ModelsAnswer {
    #[serde(rename = "type")]
    pub type_id: String,
    pub provider: String,
    pub title: String,
    pub catalog: String,
    pub publisher: String,
    pub missing: String,
    pub unavailable: Option<String>,
    pub settings: Option<TypeSettings>,
    pub speech: bool,
    pub program: Option<ProgramRow>,
    pub sources: Vec<Value>,
    pub models: Vec<ModelShown>,
}

/// `store/model`: what the action of a model's row said.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct ModelActed {
    pub ok: bool,
    pub model: String,
    pub action: String,
    pub note: Option<String>,
}

impl ModelActed {
    /// The answer of `action` on `model`, with the provider's `note`.
    pub(super) fn of(model: &str, action: &str, note: Option<String>) -> Self {
        Self {
            ok: true,
            model: model.to_owned(),
            action: action.to_owned(),
            note,
        }
    }
}

/// `store/model_setting`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct ModelSet {
    pub ok: bool,
    pub model: String,
    pub values: Map<String, Value>,
    pub note: Option<String>,
}
