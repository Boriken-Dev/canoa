//! The parameters and the rows of the `store/*` methods that carry what a provider says: the stores, the Store types, a type's
//! models, and what a job reports.

use canoa::store::StoreInfo;
use canoa::store::models::{ModelBuild, ModelRow};
use coqui_acp_api::guatiao::FromValue;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

use super::typed_wire::{Settings, Typed};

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
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct StoreRow {
    /// What the store's provider describes it with.
    #[serde(flatten)]
    pub info: Typed<StoreInfo>,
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
    pub report: Option<Typed<canoa::store::ProgramReport>>,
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
pub(crate) struct RolledBack {
    pub provider: String,
    pub version: String,
    pub dir: String,
}

/// `store/remove`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Removed {
    pub provider: String,
    pub removed: bool,
}

/// What `store/apply` reports when a job ends.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Applied {
    pub applied: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lines: Option<Vec<String>>,
    /// The job that carried it out, in the answer to the request that started it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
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
    pub job: JobView,
}

/// What `store/plan` takes.
#[derive(FromValue, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(super) struct PlanParams {
    /// The id of the store provider.
    pub provider: String,
    /// `install`, `update` or `uninstall`.
    pub action: canoa::store::Action,
    pub channel: Option<String>,
    pub version: Option<String>,
}

/// What `store/report` takes.
#[derive(FromValue, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(super) struct ReportParams {
    /// The id of the store provider.
    pub provider: String,
    /// Whether to run each copy found for its version.
    pub probe: Option<bool>,
    /// The copy to report on, by path.
    pub pick: Option<String>,
}

/// What `store/latest` takes.
#[derive(FromValue, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(super) struct LatestParams {
    /// The id of the store provider.
    pub provider: String,
    /// The release channel to ask about.
    pub channel: Option<String>,
    /// Whether to ask the publisher now, whatever is kept.
    pub refresh: Option<bool>,
}

/// What `store/queue` and `store/apply` take.
#[derive(FromValue, Debug, Clone, PartialEq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(super) struct QueueParams {
    /// The id of the store provider.
    pub provider: String,
    /// The plan `store/plan` made, to carry out.
    pub plan: canoa::store::InstallPlan,
}

/// The answer of `store/queue`, `store/job_cancel` and `store/job_answer`: the job's row.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct JobRow {
    pub job: JobView,
}

/// `store/jobs`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct JobRows {
    pub jobs: Vec<JobView>,
}

/// Where a job is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum JobState {
    Queued,
    Running,
    /// Stopped at a question.
    Waiting,
    Done,
    Failed,
    Cancelled,
}

/// What a running job says of how far it is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct JobProgress {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fraction: Option<f64>,
}

/// Why a job ended as it did.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct JobError {
    pub code: i32,
    pub message: String,
}

/// What a job asks while it waits.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct JobQuestion {
    pub title: String,
    /// The form, a JSON Schema: guatiao's own description of it, which the application draws.
    pub schema: crate::forms::Doc,
    /// The request params that seal the answer to the question's own key; absent when the form has no secret.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sealing: Option<Value>,
}

/// One job of the Store's list, as `store/jobs` and `store/job` carry it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct JobView {
    pub id: String,
    /// Counts the rows made, so that a client that hears one twice, or out of order, keeps the later.
    pub revision: u64,
    pub provider: String,
    pub program: String,
    pub title: String,
    pub action: String,
    pub version: Option<String>,
    pub state: JobState,
    pub waiting_for: Option<String>,
    pub progress: Option<JobProgress>,
    pub lines: Vec<String>,
    pub result: Option<Applied>,
    pub question: Option<JobQuestion>,
    pub error: Option<JobError>,
    pub created: u128,
    pub started: Option<u128>,
    pub ended: Option<u128>,
}

/// The answer of `store/apply` to the request `id`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Reply {
    pub jsonrpc: coqui_acp_api::jsonrpc::Version,
    pub id: Value,
    pub result: Applied,
}

/// A build of a model, as the type's `model_store` lists it, with the settings canoa.cfg keeps for it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Build {
    #[serde(flatten)]
    pub build: Typed<ModelBuild>,
    pub values: Settings,
}

/// A model of `store/models`: the row its `model_store` listed, and what the host adds to it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct ModelShown {
    /// The row as the provider's kind writes it, without its builds.
    #[serde(flatten)]
    pub row: RowBody,
    /// Where a catalog listed it from, for a row a catalog listed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catalog: Option<crate::store::catalog_rows::CatalogInfo>,
    /// The algorithm its files' digests are made with (`SHA-256`, several joined by `, `); `null` when a file has none.
    pub verified: Option<String>,
    /// What canoa.cfg keeps for it.
    pub values: Settings,
    /// Its builds, each with what canoa.cfg keeps for it.
    pub builds: Vec<Build>,
}

/// A model's row as its Store type lists it, written without its builds, which the host lists with what canoa.cfg keeps for each.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct RowBody(pub ModelRow);

impl Serialize for RowBody {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let Value::Object(mut members) =
            serde_json::to_value(Typed(self.0.clone())).map_err(serde::ser::Error::custom)?
        else {
            return Err(serde::ser::Error::custom("a model row is no object"));
        };
        members.remove("builds");
        serializer.collect_map(members)
    }
}

impl<'de> Deserialize<'de> for RowBody {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Typed::<ModelRow>::deserialize(deserializer).map(|row| Self(row.0))
    }
}

/// What a Store type says of the settings of its models.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct TypeSettings {
    pub help: Option<String>,
    pub schema: crate::forms::Doc,
    pub form: Option<crate::forms::Form>,
}

/// The program a type's models run on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct ProgramRow {
    pub provider: String,
    pub title: String,
    pub installed: bool,
}

/// One catalog of a Store type, as `store/models` says how reading it went. A catalog that could not be read has only its label,
/// the problem and whether it is on.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct CatalogStatus {
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generator: Option<String>,
    /// `default`, `replaced` or `added`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trust: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pin: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub endpoints: Option<Vec<String>>,
    /// When it was read from its source, in milliseconds since the epoch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fetched: Option<u64>,
    /// Where the reading came from: `fetched`, `cache` or `snapshot`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stale: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
    /// How many models it lists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub items: Option<usize>,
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
    pub sources: Vec<CatalogStatus>,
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
    pub values: Settings,
    pub note: Option<String>,
}
