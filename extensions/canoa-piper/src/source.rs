//! Where the Store type's voices come from: a Hugging Face repository laid out as `rhasspy/piper-voices` is, with a `voices.json` at
//! its root that names every voice and the files of each.
//!
//! The generator takes the model's published SHA-256 from the file listing and derives the description's SHA-256 from its bytes.
//! Both reads and the download URIs use the same repository commit.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use canoa::content::{ContentHost, GenerateRequest, scheme_of, without_query};
use canoa::store::catalog::{CatalogFile, FileCheck, ModelItem, ModelsCatalog, wildcard};
use coqui_acp_api::guatiao::library::{Object, ProviderError};
use coqui_acp_api::guatiao::{FromValue, Schema, Status, ToValue};
use guatiao_intake::Form;
use serde_json::Value;
use sha2::{Digest as _, Sha256};

use crate::catalog::HUGGING_FACE;

/// The catalog generator id.
pub const SOURCE: &str = "piper_voices";

/// The most `voices.json` and a file listing are read for.
const MOST_DOCUMENT: u64 = 8 << 20;

/// Which repository voices to list.
#[derive(ToValue, FromValue, Schema, Form, Debug, Clone, PartialEq, Eq)]
#[form(section(id = "source", label = "Hugging Face repository"))]
#[non_exhaustive]
pub struct PiperVoicesSettings {
    /// The voices listed, by key (`en_US-ljspeech-medium`): a key may hold `*` for any characters. None lists every voice the
    /// languages below allow.
    #[map(default)]
    #[schema(section = "source", title = "Voices listed")]
    pub include: Vec<String>,
    /// The languages listed, by family (`en`, `es`). None lists every language.
    #[map(default)]
    #[schema(section = "source", title = "Languages")]
    pub languages: Vec<String>,
}

fn generate(
    source: &str,
    request: &GenerateRequest,
    host: &Object<dyn ContentHost>,
) -> Result<String, ProviderError> {
    if scheme_of(source).as_deref() != Some("hf") {
        return Err(bad("name a Hugging Face repository with voices.json"));
    }
    let fields: Value = serde_json::from_str(&request.fields)
        .map_err(|_| bad(format!("the fields of {} are not JSON", request.label)))?;
    let patterns = |name: &str| -> Vec<String> {
        fields
            .get(name)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect()
    };
    let pin = request
        .pin
        .as_deref()
        .filter(|pin| !pin.starts_with("sha256:"));
    let uri = pin.map(|pin| format!("{}?ref={}", without_query(source), query_value(pin)));
    let fixed = host.resolve(uri.as_deref().unwrap_or(source))?;
    let voices = host.open_json(&host.child(&fixed.uri, "voices.json")?, MOST_DOCUMENT)?;
    catalog_with(
        source,
        &fixed.revision,
        &voices,
        &patterns("include"),
        &patterns("languages"),
        |key, onnx| {
            let mut model_uri = fixed.uri.clone();
            for component in onnx.split('/') {
                model_uri = host
                    .child(&model_uri, component)
                    .map_err(|error| error.to_string())?;
            }
            let config_uri = format!("{onnx}.json");
            let mut description_uri = fixed.uri.clone();
            for component in config_uri.split('/') {
                description_uri = host
                    .child(&description_uri, component)
                    .map_err(|error| error.to_string())?;
            }
            let stat = host.stat(&model_uri).map_err(|error| error.to_string())?;
            let bytes = stat.size.ok_or_else(|| format!("{onnx} lists no size"))?;
            let sha256 = stat
                .digests
                .iter()
                .find(|digest| digest.algorithm == "sha256")
                .ok_or_else(|| format!("{onnx} lists no SHA-256"))?;
            let model = CatalogFile::new(model_uri, format!("{key}.onnx"))
                .sized(bytes)
                .checked(FileCheck::Sha256(sha256.value.clone()));
            let description = host
                .open_bytes(&description_uri, MOST_DOCUMENT)
                .map_err(|error| error.to_string())?;
            let digest = data_encoding::HEXLOWER.encode(&Sha256::digest(&description.0));
            let config = CatalogFile::new(description_uri, format!("{key}.onnx.json"))
                .sized(description.0.len() as u64)
                .checked(FileCheck::Sha256(digest))
                .derived();
            Ok((model, config))
        },
    )
    .map(|catalog| catalog.to_json())
    .map_err(bad)
}

fn query_value(value: &str) -> String {
    use core::fmt::Write as _;
    let mut text = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            text.push(char::from(byte));
        } else {
            let _ = write!(text, "%{byte:02X}");
        }
    }
    text
}

canoa::catalog_generator!(
    /// Piper voices in a Hugging Face repository, as a Canoa model catalog.
    PiperVoices,
    "piper_voices",
    "Piper voices on Hugging Face",
    "piper",
    "hf://owner/name[?ref=REV]",
    settings = [PiperVoicesSettings],
    endpoints = [],
    keys = [],
    generate
);

fn bad(why: impl ToString) -> ProviderError {
    ProviderError::new(Status::GUATIAO_ERR_BAD_VALUE, &why.to_string())
}

fn megabytes(bytes: u64) -> u64 {
    (bytes + 500_000) / 1_000_000
}

/// The catalog of the voices in `voices` (a repository's `voices.json`) at `revision`, with each voice's digests read from the file
/// listing `listing` answers for the voice's folder.
///
/// # Errors
///
/// The reason `voices` is not one, a listed voice has no model or description file, or the listing gives no digest.
pub fn catalog_of(
    repo: &str,
    revision: &str,
    voices: &str,
    include: &[String],
    languages: &[String],
    listing: impl Fn(&str) -> Result<String, ProviderError>,
) -> Result<ModelsCatalog, String> {
    catalog_with(repo, revision, voices, include, languages, |key, onnx| {
        listed_files(repo, revision, key, onnx, &listing)
    })
}

fn catalog_with(
    repo: &str,
    revision: &str,
    voices: &str,
    include: &[String],
    languages: &[String],
    lookup: impl Fn(&str, &str) -> Result<(CatalogFile, CatalogFile), String>,
) -> Result<ModelsCatalog, String> {
    let all: Value =
        serde_json::from_str(voices).map_err(|_| format!("voices.json of {repo} is not JSON"))?;
    let all = all
        .as_object()
        .ok_or_else(|| format!("voices.json of {repo} is not an object"))?;
    let mut items = Vec::new();
    for (key, voice) in all {
        let family = voice
            .pointer("/language/family")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let chosen = include.is_empty() || include.iter().any(|pattern| wildcard(pattern, key));
        let spoken = languages.is_empty() || languages.iter().any(|each| each == family);
        if !chosen || !spoken {
            continue;
        }
        items.push((key.as_str(), voice));
    }
    // The order the person wrote `include` in, then the repository's.
    items.sort_by_key(|(key, _)| {
        include
            .iter()
            .position(|pattern| wildcard(pattern, key))
            .unwrap_or(usize::MAX)
    });
    let mut made = Vec::new();
    for (key, voice) in items {
        made.push(item_of(key, voice, &lookup)?);
    }
    if made.is_empty() {
        return Err(format!("{repo} lists no voice the entry asks for"));
    }
    Ok(ModelsCatalog::new(Some(revision.to_owned()), made))
}

fn item_of(
    key: &str,
    voice: &Value,
    lookup: &impl Fn(&str, &str) -> Result<(CatalogFile, CatalogFile), String>,
) -> Result<ModelItem, String> {
    let files = voice
        .get("files")
        .and_then(Value::as_object)
        .ok_or_else(|| format!("{key} lists no files"))?;
    let onnx = files
        .keys()
        .find(|path| path.ends_with(".onnx"))
        .ok_or_else(|| format!("{key} has no model file"))?;
    let (model_file, description_file) = lookup(key, onnx)?;
    let model_bytes = model_file.bytes.unwrap_or_default();
    let sha256 = match &model_file.check {
        Some(FileCheck::Sha256(value)) => value.as_str(),
        _ => return Err(format!("{onnx} lists no SHA-256")),
    };

    let language = voice.get("language");
    let word = |pointer: &str| {
        language
            .and_then(|language| language.pointer(pointer))
            .and_then(Value::as_str)
    };
    let family = word("/family").unwrap_or_default();
    let name = voice
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or(key)
        .to_owned();
    let quality = voice
        .get("quality")
        .and_then(Value::as_str)
        .unwrap_or("unknown");
    let english = word("/name_english").unwrap_or(family);
    let country = word("/country_english");
    let spoken = country.map_or_else(
        || english.to_owned(),
        |country| format!("{english}, {country}"),
    );
    let mut item = ModelItem::new(key, format!("{name} ({spoken}, {quality})"));
    // The language by name, so the Models page's tag chips filter the voices by it.
    item.tags = vec![english.to_owned(), quality.to_owned()];
    item.facts = vec![
        ("Language".to_owned(), spoken),
        ("Quality".to_owned(), quality.to_owned()),
        ("Size".to_owned(), format!("{} MB", megabytes(model_bytes))),
        ("SHA-256".to_owned(), sha256.to_owned()),
    ];
    if let Some(speakers) = voice.get("num_speakers").and_then(Value::as_u64) {
        item.facts
            .push(("Speakers".to_owned(), speakers.to_string()));
    }
    item.files = vec![model_file, description_file];
    Ok(item)
}

fn listed_files(
    repo: &str,
    revision: &str,
    key: &str,
    onnx: &str,
    listing: &impl Fn(&str) -> Result<String, ProviderError>,
) -> Result<(CatalogFile, CatalogFile), String> {
    let (folder, _) = onnx
        .rsplit_once('/')
        .ok_or_else(|| format!("{key}: {onnx} is not in a folder"))?;
    let tree: Value = serde_json::from_str(&listing(folder).map_err(|error| error.to_string())?)
        .map_err(|_| format!("the listing of {folder} is not JSON"))?;
    let tree = tree
        .as_array()
        .ok_or_else(|| format!("the listing of {folder} is not a list"))?;
    let entry = |path: &str| {
        tree.iter()
            .find(|each| each.get("path").and_then(Value::as_str) == Some(path))
            .ok_or_else(|| format!("{path} is not in the listing of {folder} at {revision}"))
    };
    let json_path = format!("{onnx}.json");
    let model = entry(onnx)?;
    let model_bytes = model
        .get("size")
        .and_then(Value::as_u64)
        .ok_or_else(|| format!("{onnx} lists no size"))?;
    let sha256 = model
        .pointer("/lfs/oid")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("{onnx} lists no SHA-256: it is not a large file"))?;
    let description = entry(&json_path)?;
    let description_bytes = description.get("size").and_then(Value::as_u64);
    let blob = description
        .get("oid")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("{json_path} lists no git blob id"))?;
    let model_file = CatalogFile::new(
        format!("{HUGGING_FACE}{repo}/resolve/{revision}/{onnx}"),
        format!("{key}.onnx"),
    )
    .sized(model_bytes)
    .checked(FileCheck::Sha256(sha256.to_ascii_lowercase()));
    // The small files are served from `raw`, which answers where they are rather than through a redirect.
    let mut description_file = CatalogFile::new(
        format!("{HUGGING_FACE}{repo}/raw/{revision}/{json_path}"),
        format!("{key}.onnx.json"),
    )
    .checked(FileCheck::GitBlob(blob.to_ascii_lowercase()));
    if let Some(bytes) = description_bytes {
        description_file = description_file.sized(bytes);
    }
    Ok((model_file, description_file))
}

#[cfg(test)]
#[path = "source_tests.rs"]
mod tests;
