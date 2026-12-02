//! The parameters and the rows of the `overlay/*` and `catalog/*` methods, and the record the host keeps of an installed overlay.

use std::collections::BTreeMap;

use coqui_acp_api::guatiao::FromValue;
use serde::{Deserialize, Serialize};

use crate::profile::NeedLine;

/// What `overlay/installed` takes.
#[derive(FromValue, Debug, Clone, Default, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct InstalledParams {
    /// The one overlay to list; every installed one when absent.
    pub name: Option<String>,
}

/// What `overlay/needs`, `overlay/prepare`, `overlay/remove` and `overlay/discard` take.
#[derive(FromValue, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct NameParams {
    /// The overlay.
    pub name: String,
}

/// What `overlay/updates` takes.
#[derive(FromValue, Debug, Clone, Default, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct UpdatesParams {
    /// Whether to look at every source now and answer when done.
    pub refresh: Option<bool>,
}

/// What `overlay/read` takes.
#[derive(FromValue, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct TokenParams {
    /// The plan a check made.
    pub token: String,
}

/// What `overlay/apply` takes.
#[derive(FromValue, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct ApplyParams {
    /// The plan a check made.
    pub token: String,
    /// The catalog the overlay was chosen from.
    pub catalog: Option<String>,
}

/// What `overlay/check` takes.
#[derive(FromValue, Debug, Clone, Default, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct CheckParams {
    /// The name the overlay is installed under.
    pub name: String,
    /// Any address the host reads a tree from, in place of `repo`.
    pub uri: Option<String>,
    /// The git repository.
    pub repo: Option<String>,
    /// The ref of the repository; its default branch when absent.
    #[map(rename = "ref")]
    pub reference: Option<String>,
    /// The folder of the repository that holds the overlay.
    pub path: Option<String>,
    /// The text canoa.cfg writes the source as.
    pub spec: Option<String>,
    /// The tree digest the source has to have.
    pub pin: Option<String>,
    /// The catalog the overlay was chosen from, whose listing is someone else's.
    pub catalog: Option<String>,
}

/// What `catalog/fetch` takes.
#[derive(FromValue, Debug, Clone, Default, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct FetchParams {
    /// The label the fetch is kept under.
    pub label: String,
    /// The git repository.
    pub repo: Option<String>,
    /// The ref of the repository; its default branch when absent.
    #[map(rename = "ref")]
    pub reference: Option<String>,
    /// The folder of the repository.
    pub path: Option<String>,
    /// The text canoa.cfg writes the source as.
    pub spec: Option<String>,
    /// Whether it is an extensions catalog.
    pub extensions: Option<bool>,
}

/// What `catalog/read` takes.
#[derive(FromValue, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct CatalogReadParams {
    /// The label the catalog was fetched under.
    pub label: String,
    /// The whole commit id to read at.
    pub commit: String,
    /// The files to read, looked up literally.
    pub paths: Vec<String>,
    /// The most bytes of a file whose contents come back.
    #[map(rename = "maxBytes")]
    pub max_bytes: Option<u64>,
    /// A directory whose subdirectories' names come back.
    pub list: Option<String>,
    /// Whether it is an extensions catalog.
    pub extensions: Option<bool>,
}

/// What `catalog/remove` takes.
#[derive(FromValue, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct CatalogRemoveParams {
    /// The label the catalog was fetched under.
    pub label: String,
    /// Whether it is an extensions catalog.
    pub extensions: Option<bool>,
}

/// What the host keeps of an installed overlay, beside its folder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Record {
    /// The source it was installed from, as canoa.cfg writes it.
    pub source: String,
    pub commit: String,
    /// The tree digest of what was installed; absent in a record from before the host read AOS overlays.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<String>,
    /// Each file's blob id, by path.
    pub files: BTreeMap<String, String>,
    /// The entries under an excluded name, which were not installed.
    #[serde(default)]
    pub skipped: Vec<String>,
    /// When it was installed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installed: Option<String>,
    /// The catalog whose store page installed it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catalog: Option<String>,
}

/// `overlay/installed`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Installed {
    pub overlays: BTreeMap<String, Record>,
}

/// One thing an overlay needs of this computer, as `overlay/needs` lists it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct NeedRow {
    pub key: String,
    /// `applied` or `off`.
    pub state: String,
    pub how: String,
    /// The Store runtime that installs it, when it is missing and one does.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offer: Option<String>,
    /// What preparing the overlay would run for it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub runs: Option<String>,
}

impl From<&NeedLine> for NeedRow {
    fn from(line: &NeedLine) -> Self {
        Self {
            key: line.key.clone(),
            state: if line.met { "applied" } else { "off" }.to_owned(),
            how: line.how.clone(),
            offer: line.offer.clone(),
            runs: line.runs.clone(),
        }
    }
}

/// `overlay/needs`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Needs {
    pub items: Vec<NeedRow>,
}

/// `overlay/prepare`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct PrepareDone {
    /// `install` or `sync`; null when the overlay has nothing to set up.
    pub phase: Option<String>,
    pub steps: Vec<String>,
}

/// `overlay/check`: what installing a source would change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Checked {
    /// The plan `overlay/apply` and `overlay/read` take.
    pub token: String,
    pub name: String,
    /// The commit installed now, null when the overlay is not installed.
    pub from: Option<String>,
    #[serde(rename = "fromSource")]
    pub from_source: Option<String>,
    #[serde(rename = "fromDigest")]
    pub from_digest: Option<String>,
    pub commit: String,
    pub digest: String,
    /// Each file's blob id, by path.
    pub files: BTreeMap<String, String>,
    pub skipped: Vec<String>,
    pub added: Vec<String>,
    pub changed: Vec<String>,
    pub removed: Vec<String>,
    /// The manifest's text, null when the source holds none.
    pub manifest: Option<String>,
}

/// `overlay/read`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Files {
    /// Each file's bytes in base64, by path.
    pub files: BTreeMap<String, String>,
}

/// `overlay/remove`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Removed {
    pub removed: bool,
}

/// `overlay/discard`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Discarded {
    pub discarded: bool,
}

/// One overlay's look at its source, as `overlay/updates` says it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct LookRow {
    /// `current`, `available`, `pinned`, `unreachable`, `unknown` or `checking`.
    pub state: String,
    pub installed: String,
    /// Milliseconds since the epoch; absent while the overlay is `checking`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checked: Option<u64>,
    /// `branch`, `tag` or `commit`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub follows: Option<String>,
    /// The commit the source names now, when the state is `available`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latest: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
}

/// `overlay/updates`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Updates {
    pub overlays: BTreeMap<String, LookRow>,
    pub available: u64,
    /// The oldest look's time in milliseconds, null when none was made.
    pub checked: Option<u64>,
    pub stale: bool,
    pub refreshing: bool,
    pub checking: bool,
}

/// `catalog/fetch`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct CatalogFetched {
    pub commit: String,
}

/// A file of a catalog, as `catalog/read` says it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct CatalogFile {
    pub size: u64,
    /// The bytes in base64, when the file is within `maxBytes`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<String>,
}

/// `catalog/read`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct CatalogRead {
    /// Each file asked for, null when the catalog has no regular file by that path.
    pub files: BTreeMap<String, Option<CatalogFile>>,
    /// The subdirectories' names of the `list` directory, null when there is no such directory; absent when none was asked for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub directories: Option<Option<Vec<String>>>,
}

/// Where a request says its tree is: the address of any scheme the host reads, or the parts of a git source.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Place<'a> {
    pub uri: Option<&'a str>,
    pub repo: Option<&'a str>,
    pub reference: Option<&'a str>,
    pub path: Option<&'a str>,
    pub spec: Option<&'a str>,
}

impl CheckParams {
    /// The source the check names.
    pub(crate) fn place(&self) -> Place<'_> {
        Place {
            uri: self.uri.as_deref(),
            repo: self.repo.as_deref(),
            reference: self.reference.as_deref(),
            path: self.path.as_deref(),
            spec: self.spec.as_deref(),
        }
    }
}

impl FetchParams {
    /// The git source the fetch names.
    pub(crate) fn place(&self) -> Place<'_> {
        Place {
            repo: self.repo.as_deref(),
            reference: self.reference.as_deref(),
            path: self.path.as_deref(),
            spec: self.spec.as_deref(),
            ..Place::default()
        }
    }
}

/// What `skill/read` and `skill/remove` take.
#[derive(FromValue, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct SkillNameParams {
    /// The skill.
    pub name: String,
}

/// What `skill/fetch` and `skill/scan` take.
#[derive(FromValue, Debug, Clone, Default, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct SkillSourceParams {
    /// Any address the host reads a tree from, in place of `repo`.
    pub uri: Option<String>,
    /// The git repository.
    pub repo: Option<String>,
    /// The ref of the repository; its default branch when absent.
    #[map(rename = "ref")]
    pub reference: Option<String>,
    /// The folder of the repository that holds the skill, or the skills.
    pub path: Option<String>,
    /// The text canoa.cfg writes the source as.
    pub spec: Option<String>,
    /// Whether the person typed the source themselves, so that it is fetched with their git settings.
    pub own: Option<bool>,
}

impl SkillSourceParams {
    /// The source the request names.
    pub(crate) fn place(&self) -> Place<'_> {
        Place {
            uri: self.uri.as_deref(),
            repo: self.repo.as_deref(),
            reference: self.reference.as_deref(),
            path: self.path.as_deref(),
            spec: self.spec.as_deref(),
        }
    }
}

/// What `skill/save` takes: the record the app keeps of an accepted skill, and its files.
#[derive(FromValue, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct SaveParams {
    /// The skill's name.
    pub name: String,
    /// Where it was fetched from.
    pub source: String,
    /// The AOS tree digest of its files.
    pub digest: String,
    /// The ref of its source.
    #[map(rename = "ref")]
    pub reference: Option<String>,
    /// The digest its catalog pins.
    pub pin: Option<String>,
    /// The catalog it was chosen from.
    pub catalog: Option<String>,
    /// The overlays that name it.
    pub overlays: Option<Vec<String>>,
    /// Whether the person chose it.
    pub chosen: Option<bool>,
    /// Each file's bytes in base64, by path.
    pub files: BTreeMap<String, String>,
}

/// What the host keeps of an accepted skill, beside its folder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SkillRecord {
    pub name: String,
    pub source: String,
    pub digest: String,
    #[serde(default, rename = "ref", skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pin: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catalog: Option<String>,
    #[serde(default)]
    pub overlays: Vec<String>,
    #[serde(default)]
    pub chosen: bool,
}

/// `skill/list`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Skills {
    /// The records, by lower-case name.
    pub skills: BTreeMap<String, SkillRecord>,
}

/// `skill/fetch`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct SkillFetched {
    pub commit: String,
    /// Each file's bytes in base64, by path.
    pub files: BTreeMap<String, String>,
}

/// `skill/save`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Saved {
    pub saved: bool,
}

/// A skill a scan found.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct ScannedSkill {
    pub name: String,
    pub description: String,
    /// Its folder from the source's root, as `skill/fetch` takes it.
    pub path: String,
    /// Why it is not to be installed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
}

/// `skill/scan`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Scanned {
    /// The revision the skills were read at, null for a source with no revisions.
    pub commit: Option<String>,
    pub skills: Vec<ScannedSkill>,
    /// What was left out: a `SKILL.md` that is no skill, one marked internal, and a second of a name.
    pub skipped: usize,
    pub truncated: bool,
}

/// The member of a skill's record that says whether the person chose the skill.
#[derive(Deserialize)]
pub(crate) struct ChosenMark {
    pub chosen: Option<bool>,
}
