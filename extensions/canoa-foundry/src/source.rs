//! The Foundry Local type's catalog source: a listing of models read from the address a catalog entry names, as `canoa.models/1`.
//!
//! The listing is a JSON object with `models` (or a bare array), each entry shaped like a row of `foundry model list -o json`
//! (`alias`, `displayName`, `publisher`, `license`, `fileSizeMb`, `type`, `device`) and, when the publisher states the files, `files`:
//! `{"uri", "name", "bytes", "sha256" | "sha512" | "md5"}`. An entry whose every file carries a digest is downloaded by the host and
//! checked against it. An entry with no files, or with a file that has no digest, lists no file at all: its install asks Foundry
//! Local's program to download it (`download`, the action of the type's models page), so the host never keeps a file nothing checks.
//! No model, address or digest is named here.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use canoa::store::catalog::{CatalogFile, FileCheck, ItemEngine, ModelItem, ModelsCatalog};
use canoa::store::source::{CatalogSourceProvider, ReadRequest, SourceFetch, SourceInfo};
use coqui_acp_api::ProcessSpawner;
use coqui_acp_api::guatiao::library::{Object, ProviderError};
use coqui_acp_api::guatiao::{FromValue, Provider, Schema, Status, ToValue};
use guatiao_intake::Form;
use serde_json::Value;

use crate::STORE_TYPE;

/// The id of the source, which canoa.cfg names as `provider`.
pub const SOURCE: &str = "foundry_catalog";

/// The engine every item names: Foundry Local, whose program runs the model and, for an entry with no checked file, installs it.
const ENGINE: &str = "foundry";

/// The action of the type's models page that has Foundry Local download a model.
const INSTALL: &str = "download";

/// The most a listing is read for.
const MOST_LISTING: u64 = 8 << 20;

/// What the source asks for: where the listing is.
#[derive(ToValue, FromValue, Schema, Form, Debug, Clone, PartialEq, Eq)]
#[form(section(id = "source", label = "Listing"))]
#[non_exhaustive]
pub struct FoundryCatalogSettings {
    /// The address of the listing, an `https` document.
    #[schema(section = "source", title = "Address")]
    #[form(placeholder = "https://")]
    pub source: String,
}

/// The models a listing names, as a catalog of the Foundry Local type.
#[derive(Default, Debug, Clone, Copy, Provider)]
#[provider(CatalogSourceProvider, id = "foundry_catalog", crate = ::coqui_acp_api::guatiao)]
pub struct FoundryCatalog;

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
    let mut items: Vec<ModelItem> = Vec::new();
    for item in entries.iter().filter_map(item_of) {
        if !items.iter().any(|seen| seen.id == item.id) {
            items.push(item);
        }
    }
    if items.is_empty() {
        return Err("the listing names no model".to_owned());
    }
    Ok(ModelsCatalog::new(revision, items))
}

impl CatalogSourceProvider for FoundryCatalog {
    fn describe(&self) -> Result<SourceInfo, ProviderError> {
        let mut info =
            SourceInfo::new(SOURCE, "Foundry Local models").asking::<FoundryCatalogSettings>()?;
        info.help = Some(
            "A listing of Foundry Local's models at an address. A model whose files state a digest is downloaded and checked against it; any other is installed by Foundry Local's own program."
                .to_owned(),
        );
        info.types = vec![STORE_TYPE.to_owned()];
        Ok(info)
    }

    fn read(
        &self,
        request: ReadRequest,
        spawner: Object<dyn ProcessSpawner>,
        fetch: Object<dyn SourceFetch>,
    ) -> Result<String, ProviderError> {
        drop(spawner);
        let fields: Value = serde_json::from_str(&request.fields)
            .map_err(|_| bad(format!("the fields of {} are not JSON", request.label)))?;
        let address = text(&fields, "source").ok_or_else(|| {
            bad(format!(
                "{} names no address for its listing",
                request.label
            ))
        })?;
        let listing = fetch.get_json(address, MOST_LISTING)?;
        catalog_of(&listing, request.pin)
            .map(|catalog| catalog.to_json())
            .map_err(bad)
    }
}

#[cfg(test)]
#[path = "source_tests.rs"]
mod tests;
