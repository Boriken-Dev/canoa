//! The two formats a catalog source answers with for a Store type that lists models or programs: `canoa.models/1` and
//! `canoa.releases/1`. Both are JSON, versioned by their `format` member, and what a source read upstream (a Hugging Face tree, a
//! publisher's release feed) is normalised into, so the host and the application know the formats and never a model or program.
//!
//! The JSON Schema of each is [`MODELS_SCHEMA`] and [`RELEASES_SCHEMA`]; the parsers below check what a schema cannot (a digest's
//! length, a revision in a URI). A file with no digest parses, with no check, and is offered as not verified.

use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use coqui_acp_api::guatiao::{FromValue, ToValue};

/// The `format` of a list of models.
pub const MODELS_FORMAT: &str = "canoa.models/1";

/// The `format` of a list of a program's releases.
pub const RELEASES_FORMAT: &str = "canoa.releases/1";

/// The formats an extension's catalogs may declare.
pub const FORMATS: [&str; 2] = [MODELS_FORMAT, RELEASES_FORMAT];

/// The JSON Schema (2020-12) of `canoa.models/1`.
pub const MODELS_SCHEMA: &str = include_str!("../../include/canoa.models.schema.json");

/// The JSON Schema (2020-12) of `canoa.releases/1`.
pub const RELEASES_SCHEMA: &str = include_str!("../../include/canoa.releases.schema.json");

/// How far a catalog's own list of files or items is read: more is refused, so a source cannot hand the host a document it cannot hold.
const MAX_ITEMS: usize = 5000;

/// How the SHA-256 algorithm is named for people, in a listing's `verified` and in [`FileCheck::algorithm`].
pub const SHA256_NAME: &str = "SHA-256";

/// What checks one file: the digest the publisher states, named by its algorithm.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum FileCheck {
    /// Its SHA-256, in lower-case hexadecimal.
    Sha256(String),
    /// Its SHA-512, in lower-case hexadecimal.
    Sha512(String),
    /// Its MD5, in lower-case hexadecimal.
    Md5(String),
    /// A git SHA-1 blob id, which says what the file holds only because its URI names a full commit.
    GitBlob(String),
    /// The publisher gives nothing to check it against, for the reason given.
    Unverified(String),
}

impl FileCheck {
    /// The name of the algorithm the publisher's digest is made with, as people write it; none for a file nothing checks.
    #[must_use]
    pub const fn algorithm(&self) -> Option<&'static str> {
        match self {
            Self::Sha256(_) => Some(SHA256_NAME),
            Self::Sha512(_) => Some("SHA-512"),
            Self::Md5(_) => Some("MD5"),
            Self::GitBlob(_) => Some("git blob id"),
            Self::Unverified(_) => None,
        }
    }
}

/// One file of a model or a release: where it is, and what says it is the one meant.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct CatalogFile {
    /// Where it is downloaded from.
    pub uri: String,
    /// Its name inside the folder it is kept in.
    pub file: String,
    /// Its size, when known.
    pub bytes: Option<u64>,
    /// What checks it; none when the catalog gives no digest.
    pub check: Option<FileCheck>,
    /// Whether the digest was computed from content at a pinned address, not given by the publisher.
    pub derived: bool,
}

impl CatalogFile {
    /// The algorithm of the digest this file is downloaded against; none when the publisher states no digest.
    #[must_use]
    pub fn verified_with(&self) -> Option<&'static str> {
        self.check.as_ref().and_then(FileCheck::algorithm)
    }
}

/// The algorithm each of `files` is checked with, each name once and joined by `, `; none when there is no file or one has no digest.
#[must_use]
pub fn verified_with<'a>(files: impl IntoIterator<Item = &'a CatalogFile>) -> Option<String> {
    let mut names: Vec<&'static str> = Vec::new();
    for file in files {
        let name = file.verified_with()?;
        if !names.contains(&name) {
            names.push(name);
        }
    }
    (!names.is_empty()).then(|| names.join(", "))
}

/// One way of running a model: a name for the person, the files it reads from the model's folder, and, when some of those are
/// written after the download rather than downloaded, the action that writes them.
#[derive(Debug, Clone, PartialEq, Eq, ToValue, FromValue)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct ItemEngine {
    /// Its name in the catalog, unique among the item's engines.
    pub id: String,
    /// What the person reads on the item's pill; the id when the catalog gives none.
    #[map(default)]
    pub label: String,
    /// The files it reads, in the folder the item's files are kept in (the item's `file` paths). A file here that no download
    /// supplies is one `make` writes.
    #[map(default)]
    pub files: Vec<String>,
    /// The action the provider of the type is asked for, once the download is done, to write the files `files` names that no
    /// download supplies; none when everything it reads is downloaded.
    pub make: Option<String>,
    /// The forms `make` can write, which the person picks in the install dialog: the first is the default. None when there is one.
    #[map(default, skip_serializing_if = "Vec::is_empty")]
    pub variants: Vec<EngineVariant>,
}

/// One form an engine's file can be written in.
#[derive(Debug, Clone, PartialEq, Eq, ToValue, FromValue)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct EngineVariant {
    /// What the action is told, unique among the engine's variants.
    pub id: String,
    /// What the person reads; the id when the catalog gives none.
    #[map(default)]
    pub label: String,
    /// What the dialog says beside it (its size, what it costs in accuracy).
    pub detail: Option<String>,
}

impl ItemEngine {
    /// An engine that reads `files` of the item's folder and writes nothing.
    #[must_use]
    pub fn new(
        id: impl Into<String>,
        label: impl Into<String>,
        files: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            files: files.into_iter().map(Into::into).collect(),
            make: None,
            variants: Vec::new(),
        }
    }

    /// This engine with the action that writes the files no download supplies, in each of `variants`.
    #[must_use]
    pub fn making(mut self, action: impl Into<String>, variants: Vec<EngineVariant>) -> Self {
        self.make = Some(action.into());
        self.variants = variants;
        self
    }
}

impl EngineVariant {
    /// A form named `id`, read as `label`.
    #[must_use]
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            detail: None,
        }
    }

    /// This form with what the dialog says beside it.
    #[must_use]
    pub fn detailed(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }
}

/// One model, voice or other file set a models catalog lists.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ModelItem {
    /// What it is called, unique in its catalog.
    pub id: String,
    /// Its name for people.
    pub label: String,
    /// Who made it.
    pub by: Option<String>,
    /// Words that narrow a list of them.
    pub tags: Vec<String>,
    /// Its licence.
    pub license: Option<String>,
    /// Facts shown beside it, a label and a value each.
    pub facts: Vec<(String, String)>,
    /// What is downloaded for it.
    pub files: Vec<CatalogFile>,
    /// The ways it can be run, each shown as a pill on its tile; none for an item with one use.
    pub engines: Vec<ItemEngine>,
}

impl ModelItem {
    /// The algorithms its files' digests are made with; none when a file has no digest.
    #[must_use]
    pub fn verified_with(&self) -> Option<String> {
        verified_with(&self.files)
    }
}

/// A parsed `canoa.models/1` document.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ModelsCatalog {
    /// What the source read it at: a commit, a version.
    pub revision: Option<String>,
    /// Its items, in the order the source gave them.
    pub items: Vec<ModelItem>,
}

/// One file of a platform's release, and where it goes.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ReleasePart {
    /// What is downloaded, with the digest that checks it.
    pub file: CatalogFile,
    /// Where it ends up inside the copy.
    pub path: String,
    /// Whether it is started.
    pub executable: bool,
}

/// What one platform downloads for a release.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ReleasePlatform {
    /// The file that is started, inside the copy.
    pub launch: Option<String>,
    /// What is downloaded.
    pub parts: Vec<ReleasePart>,
}

/// One version of a program.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Release {
    /// The version.
    pub version: String,
    /// The channels it is the answer of.
    pub channels: Vec<String>,
    /// What the person is told before installing it.
    pub notices: Vec<String>,
    /// What each platform downloads, by `<os>-<arch>`.
    pub platforms: BTreeMap<String, ReleasePlatform>,
}

/// A parsed `canoa.releases/1` document.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ReleasesCatalog {
    /// The version each channel is at.
    pub channels: BTreeMap<String, String>,
    /// The releases the catalog lists.
    pub releases: Vec<Release>,
    /// The key that signed the document the source read, and which document that was, when the source verified one.
    pub signed: Option<(String, String)>,
}

/// The `format` member alone, which is read first so a document of another format is named before its members are judged.
#[derive(FromValue)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct Header {
    format: Option<String>,
}

/// What checks a file, as a catalog writes it: one member, named by the algorithm.
#[derive(Default, ToValue, FromValue)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
struct CheckDoc {
    sha256: Option<String>,
    sha512: Option<String>,
    md5: Option<String>,
    git_blob: Option<String>,
    unverified: Option<String>,
}

/// A file of an item or a part of a release, as a catalog writes it.
#[derive(ToValue, FromValue)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct FileDoc {
    #[map(default)]
    uri: String,
    file: Option<String>,
    bytes: Option<u64>,
    check: Option<CheckDoc>,
    #[map(default, skip_serializing_if = "is_false")]
    derived: bool,
}

#[derive(ToValue, FromValue)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct FactDoc {
    #[map(default)]
    label: String,
    #[map(default)]
    value: String,
}

#[derive(ToValue, FromValue)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct ItemDoc {
    #[map(default)]
    id: String,
    label: Option<String>,
    by: Option<String>,
    #[map(default, skip_serializing_if = "Vec::is_empty")]
    tags: Vec<String>,
    license: Option<String>,
    #[map(default, skip_serializing_if = "Vec::is_empty")]
    facts: Vec<FactDoc>,
    files: Vec<FileDoc>,
    #[map(default, skip_serializing_if = "Vec::is_empty")]
    engines: Vec<ItemEngine>,
}

/// A `canoa.models/1` document.
#[derive(ToValue, FromValue)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct ModelsDoc {
    #[map(default)]
    format: String,
    revision: Option<String>,
    items: Vec<ItemDoc>,
}

#[derive(ToValue, FromValue)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct PartDoc {
    #[map(flatten)]
    file: FileDoc,
    #[map(default)]
    path: String,
    #[map(default, skip_serializing_if = "is_false")]
    executable: bool,
}

#[derive(ToValue, FromValue)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct PlatformDoc {
    launch: Option<String>,
    parts: Vec<PartDoc>,
}

#[derive(ToValue, FromValue)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct ReleaseDoc {
    #[map(default)]
    version: String,
    #[map(default, skip_serializing_if = "Vec::is_empty")]
    channels: Vec<String>,
    #[map(default, skip_serializing_if = "Vec::is_empty")]
    notices: Vec<String>,
    #[map(default)]
    platforms: BTreeMap<String, PlatformDoc>,
}

#[derive(ToValue, FromValue)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct SignedDoc {
    #[map(default)]
    by: String,
    #[map(default)]
    over: String,
}

/// A `canoa.releases/1` document.
#[derive(ToValue, FromValue)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct ReleasesDoc {
    #[map(default)]
    format: String,
    #[map(default)]
    channels: BTreeMap<String, String>,
    releases: Vec<ReleaseDoc>,
    signed: Option<SignedDoc>,
}

// The derive's `skip_serializing_if` hands the field by reference.
#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "the signature the derive calls"
)]
const fn is_false(flag: &bool) -> bool {
    !*flag
}

/// Text a member must hold: present and not blank.
fn named<'a>(text: &'a str, key: &str, what: &str) -> Result<&'a str, String> {
    if text.trim().is_empty() {
        Err(format!("{what} has no {key}"))
    } else {
        Ok(text)
    }
}

/// A member that reads as `label` or `id` when the catalog leaves it blank.
fn or_id(label: Option<String>, id: &str) -> String {
    label
        .filter(|text| !text.trim().is_empty())
        .unwrap_or_else(|| id.to_owned())
}

fn hex(text: &str, length: usize) -> Option<String> {
    (text.len() == length && text.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .then(|| text.to_ascii_lowercase())
}

/// Whether `uri` has a path segment that is a full 40-digit commit id, which is what makes a git blob id say what a file holds.
fn names_commit(uri: &str) -> bool {
    uri.split(['/', '?', '#', '=', '@'])
        .any(|part| hex(part, 40).is_some())
}

/// Whether `text` is a place a download may come from: an origin or a prefix of a URI of any scheme (`https://host/bucket`,
/// `hf://owner`), with no query.
#[must_use]
pub fn is_place(text: &str) -> bool {
    has_scheme(text)
        && text.split_once("://").is_some_and(|(_, rest)| {
            !rest.is_empty() && !rest.starts_with('/') && !rest.contains(['\\', ' ', '?', '#'])
        })
}

/// Whether `uri` names a scheme, as `https://host/x` and `hf://owner/name` do. A plain path or a drive letter names none.
fn has_scheme(uri: &str) -> bool {
    uri.split_once(':').is_some_and(|(scheme, rest)| {
        scheme.len() >= 2
            && scheme.starts_with(|c: char| c.is_ascii_lowercase())
            && scheme.bytes().all(|b| {
                b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'+' | b'.' | b'-')
            })
            && !rest.is_empty()
    })
}

/// Whether `name` is a relative path of plain names: no empty, `.` or `..` part and no backslash.
fn plain_path(name: &str) -> bool {
    !name.contains('\\')
        && !name
            .split('/')
            .any(|part| part.is_empty() || part == ".." || part == ".")
}

fn check_of(file: &FileDoc, uri: &str, what: &str) -> Result<(Option<FileCheck>, bool), String> {
    let Some(check) = &file.check else {
        return Ok((None, false));
    };
    let digest = |given: &str, key: &str, length: usize| -> Result<String, String> {
        hex(given, length)
            .ok_or_else(|| format!("{what}: {key} is not {length} hexadecimal digits"))
    };
    let one = match check {
        CheckDoc {
            sha256: Some(given),
            sha512: None,
            md5: None,
            git_blob: None,
            unverified: None,
        } => FileCheck::Sha256(digest(given, "sha256", 64)?),
        CheckDoc {
            sha256: None,
            sha512: Some(given),
            md5: None,
            git_blob: None,
            unverified: None,
        } => FileCheck::Sha512(digest(given, "sha512", 128)?),
        CheckDoc {
            sha256: None,
            sha512: None,
            md5: Some(given),
            git_blob: None,
            unverified: None,
        } => FileCheck::Md5(digest(given, "md5", 32)?),
        CheckDoc {
            sha256: None,
            sha512: None,
            md5: None,
            git_blob: Some(given),
            unverified: None,
        } => {
            if !names_commit(uri) {
                return Err(format!(
                    "{what}: a git blob id checks a file only at a URI that names a full commit"
                ));
            }
            FileCheck::GitBlob(digest(given, "git_blob", 40)?)
        }
        CheckDoc {
            sha256: None,
            sha512: None,
            md5: None,
            git_blob: None,
            unverified: Some(why),
        } => FileCheck::Unverified(why.clone()),
        other => {
            let given: Vec<&str> = [
                ("sha256", &other.sha256),
                ("sha512", &other.sha512),
                ("md5", &other.md5),
                ("git_blob", &other.git_blob),
                ("unverified", &other.unverified),
            ]
            .into_iter()
            .filter_map(|(key, member)| member.as_ref().map(|_| key))
            .collect();
            return Err(format!(
                "{what}: a check is one of sha256, sha512, md5, git_blob or unverified, not {}",
                given.join(", ")
            ));
        }
    };
    if file.derived && !names_commit(uri) {
        return Err(format!(
            "{what}: a derived digest is believed only at a URI that names a full commit"
        ));
    }
    Ok((Some(one), file.derived))
}

fn file_of(doc: &FileDoc, default_name: Option<&str>, what: &str) -> Result<CatalogFile, String> {
    let uri = named(&doc.uri, "uri", what)?;
    if !has_scheme(uri) {
        return Err(format!(
            "{what}: {uri:?} names no scheme (a file is named by an address such as https://host/file)"
        ));
    }
    let name = match &doc.file {
        Some(name) if !name.is_empty() => name.clone(),
        _ => default_name
            .map(str::to_owned)
            .or_else(|| {
                uri.split(['?', '#'])
                    .next()
                    .and_then(|bare| bare.rsplit('/').next())
                    .map(str::to_owned)
            })
            .filter(|name| !name.is_empty())
            .ok_or_else(|| format!("{what} has no file name"))?,
    };
    if !plain_path(&name) {
        return Err(format!(
            "{what}: {name:?} is not a relative path of plain names"
        ));
    }
    let (check, derived) = check_of(doc, uri, what)?;
    Ok(CatalogFile {
        uri: uri.to_owned(),
        file: name,
        bytes: doc.bytes,
        check,
        derived,
    })
}

fn engines_of(listed: Vec<ItemEngine>, what: &str) -> Result<Vec<ItemEngine>, String> {
    let mut engines: Vec<ItemEngine> = Vec::new();
    for mut engine in listed {
        named(&engine.id, "id", &format!("{what}: an engine"))?;
        let id = engine.id.clone();
        let here = format!("{what}: the engine {id:?}");
        if engines.iter().any(|each| each.id == id) {
            return Err(format!("{what}: the engine {id:?} is listed twice"));
        }
        if let Some(bad) = engine.files.iter().find(|file| !plain_path(file)) {
            return Err(format!(
                "{here}: {bad:?} is not a relative path of plain names"
            ));
        }
        let mut variants: Vec<EngineVariant> = Vec::new();
        for mut variant in core::mem::take(&mut engine.variants) {
            named(&variant.id, "id", &format!("{here}: a variant"))?;
            if variants.iter().any(|each| each.id == variant.id) {
                return Err(format!(
                    "{here}: the variant {:?} is listed twice",
                    variant.id
                ));
            }
            variant.label = or_id(Some(variant.label), &variant.id);
            variants.push(variant);
        }
        engine.make = engine.make.filter(|action| !action.trim().is_empty());
        if engine
            .make
            .as_deref()
            .is_some_and(|action| matches!(action, "fetch_files" | "delete_files"))
        {
            return Err(format!("{here}: make names a step the host does itself"));
        }
        if engine.make.is_none() && !variants.is_empty() {
            return Err(format!("{here}: variants without an action to write them"));
        }
        engine.label = or_id(Some(engine.label), &id);
        engine.variants = variants;
        engines.push(engine);
    }
    Ok(engines)
}

/// Reads `source` as a `T`, after checking that it names `format`.
fn document<T: FromValue>(source: &str, format: &str) -> Result<T, String> {
    let header: Header = crate::typed::from_json(source)
        .map_err(|why| format!("the catalog is not a JSON object: {why}"))?;
    match header.format {
        Some(found) if found == format => {}
        Some(other) => return Err(format!("the catalog is {other:?}, not {format:?}")),
        None => {
            return Err(format!(
                "the catalog names no format; it should be {format:?}"
            ));
        }
    }
    crate::typed::from_json(source).map_err(|why| format!("the catalog: {why}"))
}

/// Reads a `canoa.models/1` document.
///
/// # Errors
///
/// The reason the text is not one.
pub fn parse_models(source: &str) -> Result<ModelsCatalog, String> {
    let doc: ModelsDoc = document(source, MODELS_FORMAT)?;
    if doc.items.len() > MAX_ITEMS {
        return Err(format!("the catalog lists more than {MAX_ITEMS} items"));
    }
    let mut parsed: Vec<ModelItem> = Vec::new();
    for item in doc.items {
        let id = named(&item.id, "id", "an item")?.to_owned();
        let what = format!("the item {id:?}");
        if parsed.iter().any(|each| each.id == id) {
            return Err(format!("{what} is listed twice"));
        }
        let mut facts = Vec::new();
        for fact in &item.facts {
            let here = format!("{what}: a fact");
            facts.push((
                named(&fact.label, "label", &here)?.to_owned(),
                named(&fact.value, "value", &here)?.to_owned(),
            ));
        }
        let mut files = Vec::new();
        for file in &item.files {
            files.push(file_of(file, None, &format!("{what}: a file"))?);
        }
        let engines = engines_of(item.engines, &what)?;
        // An item with no file is one an engine's action installs.
        if files.is_empty() && !engines.iter().any(|engine| engine.make.is_some()) {
            return Err(format!("{what} has no files"));
        }
        parsed.push(ModelItem {
            engines,
            label: or_id(item.label, &id),
            by: item.by,
            tags: item.tags,
            license: item.license,
            facts,
            files,
            id,
        });
    }
    Ok(ModelsCatalog {
        revision: doc.revision,
        items: parsed,
    })
}

/// Reads a `canoa.releases/1` document.
///
/// # Errors
///
/// The reason the text is not one.
pub fn parse_releases(source: &str) -> Result<ReleasesCatalog, String> {
    let doc: ReleasesDoc = document(source, RELEASES_FORMAT)?;
    let mut releases = Vec::new();
    for release in doc.releases {
        let version = named(&release.version, "version", "a release")?.to_owned();
        let what = format!("the release {version:?}");
        let mut platforms = BTreeMap::new();
        for (name, platform) in &release.platforms {
            let mut parts = Vec::new();
            for part in &platform.parts {
                let here = format!("{what}: {name}: a part");
                let place = named(&part.path, "path", &here)?.to_owned();
                parts.push(ReleasePart {
                    file: file_of(
                        &part.file,
                        Some(&place),
                        &format!("{what}: {name}: {place}"),
                    )?,
                    executable: part.executable,
                    path: place,
                });
            }
            platforms.insert(
                name.clone(),
                ReleasePlatform {
                    launch: platform.launch.clone(),
                    parts,
                },
            );
        }
        releases.push(Release {
            channels: release.channels,
            notices: release.notices,
            platforms,
            version,
        });
    }
    let signed = match doc.signed {
        None => None,
        Some(signed) => Some((
            named(&signed.by, "by", "signed")?.to_owned(),
            named(&signed.over, "over", "signed")?.to_owned(),
        )),
    };
    Ok(ReleasesCatalog {
        channels: doc.channels,
        releases,
        signed,
    })
}

/// Whether `text` is a document of `format`, and why not.
///
/// # Errors
///
/// The reason it is not one.
pub fn check_format(format: &str, source: &str) -> Result<(), String> {
    match format {
        MODELS_FORMAT => parse_models(source).map(|_| ()),
        RELEASES_FORMAT => parse_releases(source).map(|_| ()),
        other => Err(format!("{other:?} is not a format this host reads")),
    }
}

/// One line of what the catalog's items are, for a log: the counts that tell a refresh from an empty answer.
#[must_use]
pub fn summary(format: &str, source: &str) -> String {
    match format {
        MODELS_FORMAT => parse_models(source).map_or_else(
            |why| why,
            |catalog| format!("{} items", catalog.items.len()),
        ),
        RELEASES_FORMAT => parse_releases(source).map_or_else(
            |why| why,
            |catalog| catalog.releases.len().to_string() + " releases",
        ),
        other => other.to_owned(),
    }
}

/// Whether `name` matches `pattern`, where `*` stands for any run of characters (a name with no `*` matches only itself).
#[must_use]
pub fn wildcard(pattern: &str, name: &str) -> bool {
    let mut parts = pattern.split('*');
    let first = parts.next().unwrap_or_default();
    let Some(mut rest) = name.strip_prefix(first) else {
        return false;
    };
    let mut parts: Vec<&str> = parts.collect();
    let Some(last) = parts.pop() else {
        return rest.is_empty();
    };
    for part in parts {
        let Some(at) = rest.find(part) else {
            return false;
        };
        rest = &rest[at + part.len()..];
    }
    rest.ends_with(last)
}

impl CatalogFile {
    /// A file at `uri` kept as `file`, with no digest yet.
    #[must_use]
    pub fn new(uri: impl Into<String>, file: impl Into<String>) -> Self {
        Self {
            uri: uri.into(),
            file: file.into(),
            bytes: None,
            check: None,
            derived: false,
        }
    }

    /// This file with its size.
    #[must_use]
    pub const fn sized(mut self, bytes: u64) -> Self {
        self.bytes = Some(bytes);
        self
    }

    /// This file checked by `check`.
    #[must_use]
    pub fn checked(mut self, check: FileCheck) -> Self {
        self.check = Some(check);
        self
    }

    /// This file's digest marked as one computed from content at a pinned address.
    #[must_use]
    pub const fn derived(mut self) -> Self {
        self.derived = true;
        self
    }

    fn doc(&self, with_name: bool) -> FileDoc {
        let (mut check, mut derived) = (CheckDoc::default(), false);
        match &self.check {
            Some(FileCheck::Sha256(value)) => check.sha256 = Some(value.clone()),
            Some(FileCheck::Sha512(value)) => check.sha512 = Some(value.clone()),
            Some(FileCheck::Md5(value)) => check.md5 = Some(value.clone()),
            Some(FileCheck::GitBlob(value)) => check.git_blob = Some(value.clone()),
            Some(FileCheck::Unverified(why)) => check.unverified = Some(why.clone()),
            None => {}
        }
        if self.check.is_some() {
            derived = self.derived;
        }
        FileDoc {
            uri: self.uri.clone(),
            file: with_name.then(|| self.file.clone()),
            bytes: self.bytes,
            check: self.check.is_some().then_some(check),
            derived,
        }
    }
}

impl ModelItem {
    /// An item with no tags, facts or files yet.
    #[must_use]
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            by: None,
            tags: Vec::new(),
            license: None,
            facts: Vec::new(),
            files: Vec::new(),
            engines: Vec::new(),
        }
    }
}

impl ModelsCatalog {
    /// A catalog read at `revision` listing `items`.
    #[must_use]
    pub fn new(revision: Option<String>, items: Vec<ModelItem>) -> Self {
        Self { revision, items }
    }

    /// This catalog as the text of a `canoa.models/1` document.
    #[must_use]
    pub fn to_json(&self) -> String {
        let items = self
            .items
            .iter()
            .map(|item| ItemDoc {
                id: item.id.clone(),
                label: Some(item.label.clone()),
                by: item.by.clone(),
                tags: item.tags.clone(),
                license: item.license.clone(),
                facts: item
                    .facts
                    .iter()
                    .map(|(label, value)| FactDoc {
                        label: label.clone(),
                        value: value.clone(),
                    })
                    .collect(),
                files: item.files.iter().map(|file| file.doc(true)).collect(),
                engines: item.engines.clone(),
            })
            .collect();
        crate::typed::to_json_pretty(&ModelsDoc {
            format: MODELS_FORMAT.to_owned(),
            revision: self.revision.clone(),
            items,
        })
        .unwrap_or_default()
    }
}

impl ReleasePart {
    /// A file placed at `path` in the copy.
    #[must_use]
    pub fn new(file: CatalogFile, path: impl Into<String>) -> Self {
        Self {
            file,
            path: path.into(),
            executable: false,
        }
    }

    /// This part started once placed.
    #[must_use]
    pub const fn executable(mut self) -> Self {
        self.executable = true;
        self
    }
}

impl ReleasePlatform {
    /// What one platform downloads, started from `launch`.
    #[must_use]
    pub const fn new(launch: Option<String>, parts: Vec<ReleasePart>) -> Self {
        Self { launch, parts }
    }
}

impl Release {
    /// A release of `version`, on no channel, with nothing to download yet.
    #[must_use]
    pub fn new(version: impl Into<String>) -> Self {
        Self {
            version: version.into(),
            channels: Vec::new(),
            notices: Vec::new(),
            platforms: BTreeMap::new(),
        }
    }
}

impl ReleasesCatalog {
    /// A catalog with the channels' versions and the releases it lists, signed by nobody.
    #[must_use]
    pub const fn new(channels: BTreeMap<String, String>, releases: Vec<Release>) -> Self {
        Self {
            channels,
            releases,
            signed: None,
        }
    }

    /// This catalog as the text of a `canoa.releases/1` document.
    #[must_use]
    pub fn to_json(&self) -> String {
        let releases = self
            .releases
            .iter()
            .map(|release| ReleaseDoc {
                version: release.version.clone(),
                channels: release.channels.clone(),
                notices: release.notices.clone(),
                platforms: release
                    .platforms
                    .iter()
                    .map(|(name, platform)| {
                        let parts = platform
                            .parts
                            .iter()
                            .map(|part| PartDoc {
                                file: part.file.doc(part.file.file != part.path),
                                path: part.path.clone(),
                                executable: part.executable,
                            })
                            .collect();
                        (
                            name.clone(),
                            PlatformDoc {
                                launch: platform.launch.clone(),
                                parts,
                            },
                        )
                    })
                    .collect(),
            })
            .collect();
        crate::typed::to_json_pretty(&ReleasesDoc {
            format: RELEASES_FORMAT.to_owned(),
            channels: self.channels.clone(),
            releases,
            signed: self.signed.as_ref().map(|(by, over)| SignedDoc {
                by: by.clone(),
                over: over.clone(),
            }),
        })
        .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_patterns_take_a_star_for_any_run_of_characters() {
        assert!(wildcard("ggml-*.bin", "ggml-base.en.bin"));
        assert!(!wildcard("ggml-*.bin", "ggml-base.zip"));
        assert!(wildcard("ggml-base.bin", "ggml-base.bin"));
        assert!(!wildcard("ggml-base.bin", "ggml-base.bin.zip"));
        assert!(wildcard("*large*", "ggml-large-v3.bin"));
        assert!(wildcard("a*b*c", "aXbYc"));
        assert!(!wildcard("a*a", "a"));
    }

    #[test]
    fn a_catalog_written_reads_back_the_same() {
        let mut item = ModelItem::new("base", "Base");
        item.tags = vec!["speech-to-text".into()];
        item.facts = vec![("Size".into(), "148 MB".into())];
        item.files = vec![
            CatalogFile::new(
                "https://huggingface.co/x/resolve/5359861c5359861c5359861c5359861c5359861c/ggml-base.bin",
                "ggml-base.bin",
            )
            .sized(7)
            .checked(FileCheck::Sha256(SHA256.into())),
            CatalogFile::new(
                "https://huggingface.co/x/resolve/5359861c5359861c5359861c5359861c5359861c/a.json",
                "a.json",
            )
            .checked(FileCheck::GitBlob("1799".repeat(10)))
            .derived(),
        ];
        let written = ModelsCatalog::new(Some("5359861c".into()), vec![item]);
        let read = parse_models(&written.to_json()).expect("a document");
        assert_eq!(read, written);

        let mut release = Release::new("1.2.3");
        release.channels = vec!["stable".into()];
        release.notices = vec!["a notice".into()];
        let file = CatalogFile::new("https://x.example/p.exe", "p.exe")
            .checked(FileCheck::Sha512("ab".repeat(64)));
        release.platforms.insert(
            "windows-x86_64".into(),
            ReleasePlatform::new(
                Some("p.exe".into()),
                vec![ReleasePart::new(file, "p.exe").executable()],
            ),
        );
        let mut channels = BTreeMap::new();
        channels.insert("stable".into(), "1.2.3".into());
        let mut written = ReleasesCatalog::new(channels, vec![release]);
        written.signed = Some(("5A3F".into(), "manifest.json".into()));
        assert_eq!(parse_releases(&written.to_json()), Ok(written));
    }

    const SHA256: &str = "60ed5bc3dd14eea856493d334349b405782ddcaf0028d4b5df4088345fba2efe";

    fn models(check: &str) -> String {
        format!(
            r#"{{"format":"canoa.models/1","revision":"5359861c","items":[{{"id":"base","label":"Base","by":"ggerganov",
            "tags":["multilingual"],"facts":[{{"label":"Language","value":"every"}}],
            "files":[{{"uri":"https://huggingface.co/x/resolve/5359861c5359861c5359861c5359861c5359861c/ggml-base.bin",
            "file":"ggml-base.bin","bytes":147951465{check}}}]}}]}}"#
        )
    }

    #[test]
    fn a_models_document_reads_with_its_digest() {
        let catalog = parse_models(&models(&format!(r#","check":{{"sha256":"{SHA256}"}}"#)))
            .expect("a document");
        assert_eq!(catalog.revision.as_deref(), Some("5359861c"));
        let item = &catalog.items[0];
        assert_eq!(item.files[0].check, Some(FileCheck::Sha256(SHA256.into())));
        assert_eq!(item.verified_with().as_deref(), Some("SHA-256"));
        assert_eq!(item.facts, [("Language".to_owned(), "every".to_owned())]);
    }

    #[test]
    fn a_file_is_kept_at_a_relative_path_that_stays_inside_the_folder() {
        for (name, fine) in [
            ("base/model.bin", true),
            ("a/../b", false),
            ("/abs", false),
            ("a//b", false),
            ("a\\b", false),
            ("..", false),
        ] {
            let doc = models("").replace("\"ggml-base.bin\"", &format!("{name:?}"));
            assert_eq!(parse_models(&doc).is_ok(), fine, "{name}");
        }
    }

    #[test]
    fn a_file_with_no_digest_is_offered_as_not_verified() {
        let catalog = parse_models(&models("")).expect("a document");
        assert_eq!(catalog.items[0].verified_with(), None);
    }

    #[test]
    fn a_digest_is_named_by_its_algorithm_whichever_it_is() {
        let sha512 = format!(r#","check":{{"sha512":"{}"}}"#, "ab".repeat(64));
        let md5 = r#","check":{"md5":"d41d8cd98f00b204e9800998ecf8427e"}"#;
        for (check, name) in [(sha512.as_str(), "SHA-512"), (md5, "MD5")] {
            let catalog = parse_models(&models(check)).expect("a document");
            assert_eq!(catalog.items[0].verified_with().as_deref(), Some(name));
        }
        let short = parse_models(&models(r#","check":{"md5":"d41d8cd9"}"#));
        assert!(short.is_err_and(|why| why.contains("32 hexadecimal")));
    }

    #[test]
    fn an_item_with_one_unchecked_file_is_not_verified() {
        let mut item = ModelItem::new("x", "X");
        item.files = vec![
            CatalogFile::new("https://x.example/a", "a").checked(FileCheck::Sha256(SHA256.into())),
            CatalogFile::new("https://x.example/b", "b"),
        ];
        assert_eq!(item.verified_with(), None);
        item.files[1] = CatalogFile::new("https://x.example/b", "b")
            .checked(FileCheck::Md5("d41d8cd98f00b204e9800998ecf8427e".into()));
        assert_eq!(item.verified_with().as_deref(), Some("SHA-256, MD5"));
    }

    #[test]
    fn a_git_blob_id_needs_a_url_that_names_a_commit() {
        let blob = r#","check":{"git_blob":"1799aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}"#;
        assert_eq!(
            parse_models(&models(blob)).map(|catalog| catalog.items[0].verified_with()),
            Ok(Some("git blob id".to_owned()))
        );
        let moving = models(blob).replace("5359861c5359861c5359861c5359861c5359861c", "main");
        assert!(parse_models(&moving).is_err_and(|why| why.contains("commit")));
    }

    #[test]
    fn a_document_of_another_format_is_named() {
        assert!(
            parse_models(r#"{"format":"canoa.releases/1","items":[]}"#)
                .is_err_and(|why| why.contains("canoa.releases/1"))
        );
        assert!(parse_models("[]").is_err());
    }

    #[test]
    fn a_releases_document_reads_its_platforms_and_signature() {
        let text = format!(
            r#"{{"format":"canoa.releases/1","channels":{{"stable":"1.0.92"}},
            "releases":[{{"version":"1.0.92","channels":["stable"],"notices":["n"],
            "platforms":{{"windows-x86_64":{{"launch":"grok.exe","parts":[
            {{"uri":"https://x.ai/cli/grok.exe","path":"grok.exe","executable":true,"check":{{"sha256":"{SHA256}"}}}}]}}}}}}],
            "signed":{{"by":"5A3F","over":"manifest.json"}}}}"#
        );
        let catalog = parse_releases(&text).expect("a document");
        assert_eq!(catalog.channels["stable"], "1.0.92");
        let part = &catalog.releases[0].platforms["windows-x86_64"].parts[0];
        assert!(part.executable);
        assert_eq!(part.file.file, "grok.exe");
        assert_eq!(
            catalog.signed,
            Some(("5A3F".into(), "manifest.json".into()))
        );
        assert_eq!(check_format(RELEASES_FORMAT, &text), Ok(()));
    }

    const ENGINES: &str = r#"{"format": "canoa.models/1", "items": [{"id": "m", "files": [{"uri": "https://h.example/m/a.bin"}],
        "engines": [
            {"id": "one", "label": "One", "files": ["m/a.bin"]},
            {"id": "two", "files": ["m/b.bin", "m/b.json"], "make": "write_b",
             "variants": [{"id": "big", "label": "Big", "detail": "all of it"}, {"id": "small"}]}
        ]}]}"#;

    #[test]
    fn an_item_lists_its_engines_with_the_files_each_reads_the_action_that_writes_them_and_the_forms()
     {
        let catalog = parse_models(ENGINES).expect("a catalog");
        let [one, two] = catalog.items[0].engines.as_slice() else {
            panic!("two engines");
        };
        assert_eq!((one.id.as_str(), one.label.as_str()), ("one", "One"));
        assert_eq!(one.files, ["m/a.bin"]);
        assert_eq!(one.make, None);
        assert!(one.variants.is_empty());
        assert_eq!(two.label, "two", "the id when no label is given");
        assert_eq!(two.make.as_deref(), Some("write_b"));
        assert_eq!(two.variants[0].detail.as_deref(), Some("all of it"));
        assert_eq!(two.variants[1].label, "small");
        // Written and read again, the document says the same.
        let again = parse_models(&catalog.to_json()).expect("read again");
        assert_eq!(again, catalog);
        let bare = parse_models(
            r#"{"format": "canoa.models/1", "items": [{"id": "m", "files": [{"uri": "https://h.example/a.bin"}]}]}"#,
        )
        .expect("a catalog");
        assert!(
            bare.items[0].engines.is_empty(),
            "an item with one use lists none"
        );
        assert!(!bare.to_json().contains("engines"));
    }

    #[test]
    fn an_engine_that_is_not_well_formed_is_refused_with_its_name() {
        let with = |engines: &str| {
            parse_models(&format!(
                r#"{{"format": "canoa.models/1", "items": [{{"id": "m", "files": [{{"uri": "https://h.example/a.bin"}}], "engines": {engines}}}]}}"#
            ))
        };
        for (engines, says) in [
            (r#"[{"id": "a"}, {"id": "a"}]"#, "listed twice"),
            (r#"[{"id": "a", "files": ["../x"]}]"#, "plain names"),
            (r#"[{"id": "a", "files": ["m\\x"]}]"#, "plain names"),
            (
                r#"[{"id": "a", "variants": [{"id": "v"}]}]"#,
                "without an action",
            ),
            (
                r#"[{"id": "a", "make": "fetch_files"}]"#,
                "the host does itself",
            ),
            (
                r#"[{"id": "a", "make": "w", "variants": [{"id": "v"}, {"id": "v"}]}]"#,
                "listed twice",
            ),
            (r#"{"id": "a"}"#, "where a list was needed"),
        ] {
            let why = with(engines).expect_err(engines);
            assert!(why.contains(says), "{engines}: {why}");
        }
    }

    #[test]
    fn the_schemas_are_json_that_names_their_format() {
        for (schema, format) in [
            (MODELS_SCHEMA, MODELS_FORMAT),
            (RELEASES_SCHEMA, RELEASES_FORMAT),
        ] {
            let schema: serde_json::Value = serde_json::from_str(schema).expect("JSON");
            assert_eq!(schema["properties"]["format"]["const"], format);
        }
    }
}
