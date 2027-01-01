//! The parameters and the rows of `store/index`: the catalogs' sources, and the entry each lists, as the app and the Store's tools read
//! them.

use coqui_acp_api::guatiao::FromValue;
use serde::{Deserialize, Serialize};

use super::typed_wire::Typed;

/// What `store/index` takes.
#[derive(FromValue, Debug, Clone, Default, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct IndexParams {
    /// Whether to ask every source whether it moved and fetch the ones that did.
    pub refresh: Option<bool>,
    /// Whether an entry's icon comes with its bytes.
    pub icons: Option<bool>,
}

/// Where an entry is fetched from, in parts, without user information or query.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Origin {
    /// `git`, `url` or `directory`.
    pub kind: String,
    pub location: String,
    #[serde(rename = "ref")]
    pub reference: Option<String>,
    pub path: Option<String>,
    /// The source as the content kind reads it, for an entry found as a folder of a catalog's repository.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uri: Option<String>,
}

/// What an overlay's manifest says it carries, by name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, guatiao::ToValue)]
pub(crate) struct Carries {
    pub skills: Vec<String>,
    pub hooks: Vec<String>,
    pub env_scripts: Vec<String>,
    pub mcp_servers: Vec<String>,
}

/// An entry's icon, kept on disk beside the index.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Icon {
    pub file: String,
    pub format: String,
    pub width: u32,
    pub height: u32,
    pub bytes: usize,
    /// The file's bytes, base64, when the call asked for them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<String>,
}

/// What an extension needs of the host.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct NeedsRow {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platforms: Option<Vec<String>>,
}

/// What the index gives of an extension beside its origin: the provider, the digest, the file to load or the language of the
/// scripts, and what it needs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ExtensionFacts {
    pub provider: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pin: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub load: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime: Option<String>,
    pub needs: NeedsRow,
}

/// An overlay, a skill or an extension a catalog lists.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct CatalogEntry {
    pub id: String,
    /// `overlay`, `skill` or `extension`.
    pub kind: String,
    pub catalog: String,
    pub name: String,
    pub summary: Option<String>,
    /// The source as the person reads it.
    pub source: String,
    /// `null` for an entry the catalog lists but this host refused.
    pub origin: Option<Origin>,
    pub version: Option<String>,
    pub tags: Vec<String>,
    pub requirements: Vec<String>,
    pub pin: Option<String>,
    pub contents: Option<Carries>,
    pub icon: Option<Icon>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub homepage: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub authors: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extension: Option<ExtensionFacts>,
    /// Why the entry cannot be used.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
}

/// What an agent program store needs of the host.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub(crate) struct ProgramNeeds {
    pub platforms: Vec<Typed<canoa::store::Platform>>,
    pub serves: Vec<Typed<canoa::store::Serves>>,
}

/// An agent program store as one entry: what the host knows of it with no network.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub(crate) struct ProgramEntry {
    pub id: String,
    /// Always `program`.
    pub kind: &'static str,
    /// Always `programs`.
    pub catalog: &'static str,
    pub name: String,
    pub summary: Option<String>,
    pub source: String,
    pub version: Option<String>,
    pub tags: Vec<String>,
    pub requirements: ProgramNeeds,
    pub pin: Option<String>,
    pub contents: Option<Carries>,
    pub icon: Option<Icon>,
    pub homepage: Option<String>,
    pub program: String,
    pub provider: String,
    pub channels: Vec<String>,
}

/// An entry of either list.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub(crate) enum Entry {
    Catalog(Box<CatalogEntry>),
    Program(Box<ProgramEntry>),
}

/// What the index says of a catalog it read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct CatalogSourceRow {
    pub id: String,
    /// `catalog` or `extension_catalog`.
    pub kind: String,
    /// `overlays` or `extensions`.
    #[serde(rename = "type")]
    pub of_type: String,
    pub label: String,
    pub generator: Option<String>,
    pub spec: String,
    pub commit: String,
    /// When it was last known to match its remote, in milliseconds since the epoch.
    pub checked: u64,
    pub stale: bool,
    pub refreshing: bool,
    pub name: Option<String>,
    pub description: Option<String>,
    /// Why the last refresh failed; the entries are then the last good ones.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
    pub entries: usize,
}

/// What the index says of a catalog row that names no source it can read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct FailedSourceRow {
    pub id: String,
    /// Always `catalog`.
    pub kind: &'static str,
    pub label: String,
    pub stale: bool,
    pub problem: String,
    pub entries: usize,
}

/// What the index says of the agent program stores.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct ProgramsSourceRow {
    /// Always `programs`.
    pub id: &'static str,
    /// Always `programs`.
    pub kind: &'static str,
    pub stale: bool,
    pub refreshing: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
    pub entries: usize,
}

/// A source of `store/index`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub(crate) enum SourceRow {
    Catalog(Box<CatalogSourceRow>),
    Failed(FailedSourceRow),
    Programs(ProgramsSourceRow),
}

impl SourceRow {
    /// The commit the source was read at, when it was read.
    pub(crate) fn commit(&self) -> &str {
        match self {
            Self::Catalog(row) => &row.commit,
            _ => "",
        }
    }

    /// Says how many entries the source lists.
    pub(crate) fn counted(&mut self, entries: usize) {
        match self {
            Self::Catalog(row) => row.entries = entries,
            Self::Failed(row) => row.entries = entries,
            Self::Programs(row) => row.entries = entries,
        }
    }
}

/// What `store/index` answers.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub(crate) struct IndexReply {
    /// The form of the answer.
    pub schema: u32,
    pub sources: Vec<SourceRow>,
    pub entries: Vec<Entry>,
}
