//! The rows `store/catalog` answers: a catalog's items or releases, each file with how far its digest can be believed.

use alloc::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// What checks a file, as the control channel words it: the algorithm and the digest, or why nothing does.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub(crate) enum Check {
    Sha256(String),
    Sha512(String),
    Md5(String),
    GitBlob(String),
    Unverified(String),
}

/// One file of an item or a release.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct FileRow {
    pub uri: String,
    pub file: String,
    pub bytes: Option<u64>,
    /// `null` when the catalog gives none.
    pub check: Option<Check>,
    pub derived: bool,
    pub verified: Option<String>,
}

/// A part of a release for one platform: a file, and where it goes and whether it runs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct PartRow {
    #[serde(flatten)]
    pub file: FileRow,
    pub path: String,
    pub executable: bool,
}

/// What a release starts for one platform.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct PlatformRow {
    pub launch: Option<String>,
    pub parts: Vec<PartRow>,
}

/// Which catalog an item came from and how it was read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct CatalogInfo {
    pub label: String,
    pub generator: Option<String>,
    pub origin: String,
    pub trust: Option<String>,
    pub pin: Option<String>,
    pub revision: Option<String>,
    pub fetched: u64,
    pub from: String,
    pub stale: bool,
    pub problem: Option<String>,
}

/// A fact an item states of itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Fact {
    pub label: String,
    pub value: String,
}

/// One form an engine's file can be written in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct VariantRow {
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// One way of running an item: the files it reads and the action that writes the ones no download supplies.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct EngineRow {
    pub id: String,
    pub label: String,
    pub files: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub make: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variants: Vec<VariantRow>,
}

/// An item (a model) of a models catalog.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct ItemRow {
    pub id: String,
    pub label: String,
    pub by: Option<String>,
    pub tags: Vec<String>,
    pub license: Option<String>,
    pub facts: Vec<Fact>,
    pub files: Vec<FileRow>,
    /// The engines that run it, as the `canoa.models/1` document writes them.
    pub engines: Vec<EngineRow>,
    pub verified: Option<String>,
    pub catalog: CatalogInfo,
}

/// A release of a releases catalog.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct ReleaseRow {
    pub version: String,
    pub channels: Vec<String>,
    pub notices: Vec<String>,
    pub platforms: BTreeMap<String, PlatformRow>,
    pub verified: Option<String>,
    pub catalog: CatalogInfo,
}

/// Who signed a releases catalog, and over what.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Signed {
    pub by: String,
    pub over: String,
}

/// `store/catalog` of a models catalog.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct ModelsView {
    #[serde(rename = "type")]
    pub type_id: String,
    pub label: String,
    pub generator: Option<String>,
    pub format: String,
    pub revision: Option<String>,
    pub catalog: CatalogInfo,
    pub items: Vec<ItemRow>,
}

/// `store/catalog` of a releases catalog.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct ReleasesView {
    #[serde(rename = "type")]
    pub type_id: String,
    pub label: String,
    pub generator: Option<String>,
    pub format: String,
    pub channels: BTreeMap<String, String>,
    pub signed: Option<Signed>,
    pub catalog: CatalogInfo,
    pub releases: Vec<ReleaseRow>,
}
