//! Generate a Foundry Local model catalog from a JSON listing or a paged catalog query.
//!
//! The listing is a JSON object with `models` (or a bare array), each entry shaped like a row of `foundry model list -o json`
//! (`alias`, `displayName`, `publisher`, `license`, `fileSizeMb`, `type`, `device`) and, when the publisher states the files, `files`:
//! `{"uri", "name", "bytes", "sha256" | "sha512" | "md5"}`. An entry whose every file carries a digest is downloaded by the host and
//! checked against it. An entry with no files, or with a file that has no digest, lists no file at all: its install asks Foundry
//! Local's program to download it (`download`, the action of the type's models page), so the host never keeps a file nothing checks.
//! The public catalog lists models without files. Foundry Local installs those entries.

use alloc::collections::BTreeSet;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use canoa::content::{ContentHost, GenerateRequest};
use canoa::store::catalog::{CatalogFile, FileCheck, ItemEngine, ModelItem, ModelsCatalog};
use coqui_acp_api::guatiao::library::{Object, ProviderError};
use coqui_acp_api::guatiao::{FromValue, Schema, Status, ToValue};
use guatiao_intake::Form;
use serde_json::{Value, json};

/// The catalog generator id.
pub const SOURCE: &str = "foundry_catalog";

pub(crate) const CATALOG: &str = "https://www.foundrylocal.ai/api/models";

/// The engine every item names: Foundry Local, whose program runs the model and, for an entry with no checked file, installs it.
const ENGINE: &str = "foundry";

/// The action of the type's models page that has Foundry Local download a model.
const INSTALL: &str = "download";

/// The most a listing is read for.
const MOST_LISTING: u64 = 8 << 20;

/// How the generator reads its source.
#[derive(ToValue, FromValue, Schema, Form, Debug, Clone, PartialEq, Eq)]
#[form(section(id = "source", label = "Listing"))]
#[non_exhaustive]
pub struct FoundryCatalogSettings {
    /// Query the Foundry Local catalog API. Leave off for an ordinary JSON listing.
    #[map(default)]
    #[schema(section = "source", title = "Use the Foundry Local catalog API")]
    pub post: bool,
}

canoa::catalog_generator!(
    /// Foundry Local models, as a Canoa model catalog.
    FoundryCatalog,
    "foundry_catalog",
    "Foundry Local models",
    "foundry",
    "https://host/path",
    settings = [FoundryCatalogSettings],
    endpoints = [],
    keys = [],
    generate
);

fn bad(why: impl ToString) -> ProviderError {
    ProviderError::new(Status::GUATIAO_ERR_BAD_VALUE, &why.to_string())
}

fn text<'a>(entry: &'a Value, key: &str) -> Option<&'a str> {
    entry
        .get(key)
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
}

/// The digest a file states, lower-cased, when it is one of the hexadecimal forms its algorithm has.
fn check_of(file: &Value) -> Option<FileCheck> {
    let hex = |key: &str, length: usize| {
        text(file, key)
            .map(str::to_ascii_lowercase)
            .filter(|value| {
                value.len() == length && value.bytes().all(|byte| byte.is_ascii_hexdigit())
            })
    };
    hex("sha256", 64)
        .map(FileCheck::Sha256)
        .or_else(|| hex("sha512", 128).map(FileCheck::Sha512))
        .or_else(|| hex("md5", 32).map(FileCheck::Md5))
}

/// The files of `entry` under `id`, when it lists some and every one carries a digest.
fn checked_files(id: &str, entry: &Value) -> Vec<CatalogFile> {
    let Some(listed) = entry.get("files").and_then(Value::as_array) else {
        return Vec::new();
    };
    let files: Option<Vec<CatalogFile>> = listed
        .iter()
        .map(|file| {
            let (uri, name) = (text(file, "uri")?, text(file, "name")?);
            let mut made = CatalogFile::new(uri, format!("{id}/{name}")).checked(check_of(file)?);
            if let Some(bytes) = file.get("bytes").and_then(Value::as_u64) {
                made = made.sized(bytes);
            }
            Some(made)
        })
        .collect();
    files.unwrap_or_default()
}

fn item_of(entry: &Value) -> Option<ModelItem> {
    let id = text(entry, "alias").or_else(|| text(entry, "id"))?;
    let label = text(entry, "displayName").unwrap_or(id);
    let mut item = ModelItem::new(id, label);
    item.by = text(entry, "publisher").map(str::to_owned);
    item.license = text(entry, "license").map(str::to_owned);
    for key in ["type", "device"] {
        if let Some(word) = text(entry, key) {
            item.tags.push(word.to_owned());
        }
    }
    if let Some(mb) = entry.get("fileSizeMb").and_then(Value::as_u64) {
        item.facts.push(("Size".to_owned(), format!("{mb} MB")));
    }
    item.files = checked_files(id, entry);
    item.engines = vec![if item.files.is_empty() {
        ItemEngine::new(ENGINE, "Foundry Local", [] as [&str; 0]).making(INSTALL, Vec::new())
    } else {
        ItemEngine::new(
            ENGINE,
            "Foundry Local",
            item.files.iter().map(|file| file.file.clone()),
        )
    }];
    Some(item)
}

/// The catalog a listing's text makes.
///
/// # Errors
///
/// When the text is not JSON, or names no model.
pub fn catalog_of(listing: &str, revision: Option<String>) -> Result<ModelsCatalog, String> {
    let document: Value =
        serde_json::from_str(listing).map_err(|why| format!("the listing is not JSON: {why}"))?;
    let entries = document
        .as_array()
        .or_else(|| {
            ["models", "variants", "value", "items"]
                .into_iter()
                .find_map(|key| document.get(key).and_then(Value::as_array))
        })
        .ok_or_else(|| "the listing holds no list of models".to_owned())?;
    catalog(entries.iter().filter_map(item_of), revision)
}

fn catalog(
    items: impl Iterator<Item = ModelItem>,
    revision: Option<String>,
) -> Result<ModelsCatalog, String> {
    let mut seen = BTreeSet::new();
    let items: Vec<_> = items.filter(|item| seen.insert(item.id.clone())).collect();
    if items.is_empty() {
        return Err("the listing names no model".to_owned());
    }
    Ok(ModelsCatalog::new(revision, items))
}

fn portal_item(entry: &Value) -> Option<ModelItem> {
    let annotations = entry.get("annotations")?;
    let tags = &annotations["tags"];
    let variant = entry.pointer("/properties/variantInfo/variantMetadata")?;
    let alias = text(tags, "alias").or_else(|| text(&annotations["systemCatalogData"], "alias"))?;
    if annotations["archived"].as_bool() == Some(true) {
        return None;
    }
    item_of(&json!({
        "alias": alias,
        "displayName": text(annotations, "displayName"),
        "publisher": text(annotations, "publisher"),
        "license": text(tags, "license"),
        "type": text(tags, "task"),
        "device": text(variant, "device"),
        "fileSizeMb": variant["fileSizeBytes"].as_u64().map(|bytes| bytes.div_ceil(1_000_000))
    }))
}

fn query_portal(
    source: &str,
    host: &Object<dyn ContentHost>,
    device: &str,
    provider: &str,
    items: &mut Vec<ModelItem>,
) -> Result<(), ProviderError> {
    let mut token = None;
    let mut seen = BTreeSet::new();
    for _ in 0..32 {
        let filters = [
            ("type", "eq", "models"),
            ("kind", "eq", "Versioned"),
            ("labels", "eq", "latest"),
            ("annotations/systemCatalogData/deploymentOptions", "eq", "Foundry Local on Devices"),
            ("annotations/archived", "NotEquals", "true"),
            ("properties/variantInfo/variantMetadata/device", "eq", device),
            ("properties/variantInfo/variantMetadata/executionProvider", "eq", provider),
        ].map(|(field, operator, value)| json!({"field": field, "operator": operator, "values": [value]}));
        let mut query = json!({"filters": filters, "pageSize": 50});
        if let Some(token) = token {
            query["continuationToken"] = Value::String(token);
        }
        let page = host.post_json(source, &query.to_string(), MOST_LISTING)?;
        let page: Value = serde_json::from_str(&page).map_err(bad)?;
        let entries = page["value"]
            .as_array()
            .ok_or_else(|| bad("the catalog returned no model list"))?;
        items.extend(entries.iter().filter_map(portal_item));
        if page["continuationToken"].is_null() || page["continuationToken"].as_str() == Some("") {
            return Ok(());
        }
        let next = page["continuationToken"]
            .as_str()
            .filter(|next| seen.insert((*next).to_owned()))
            .ok_or_else(|| bad("the catalog returned an invalid or repeated continuation token"))?;
        token = Some(next.to_owned());
    }
    Err(bad("the catalog exceeded the page limit"))
}

fn generate(
    source: &str,
    request: &GenerateRequest,
    host: &Object<dyn ContentHost>,
) -> Result<String, ProviderError> {
    let fields: Value = serde_json::from_str(&request.fields).map_err(bad)?;
    let revision = request
        .pin
        .clone()
        .filter(|pin| !pin.starts_with("sha256:"));
    let catalog = if fields["post"] == true {
        let mut items = Vec::new();
        for (device, providers) in [
            ("cpu", &["CPU", "OpenVINO", "VitisAI"][..]),
            (
                "gpu",
                &[
                    "CUDA",
                    "TensorRT",
                    "NvTensorRTRTX",
                    "WebGpu",
                    "OpenVINO",
                    "VitisAI",
                ],
            ),
            ("npu", &["QNN", "VitisAI", "OpenVINO"]),
        ] {
            for provider in providers {
                query_portal(source, host, device, provider, &mut items)?;
            }
        }
        catalog(items.into_iter(), revision)
    } else {
        let listing = host.open_json(source, MOST_LISTING)?;
        catalog_of(&listing, revision)
    };
    catalog.map(|catalog| catalog.to_json()).map_err(bad)
}

#[cfg(test)]
#[path = "source_tests.rs"]
mod tests;
