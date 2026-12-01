//! Where the Whisper type's models come from: the repositories a Hugging Face publisher lists, each read at the branch it serves
//! (`main`, unless an entry pins another), so what is listed is what the publisher has now. A model is a folder of the three files
//! Candle reads; the repository's description gives its commit, every file's size and the digest that checks it, and the files are
//! listed at that commit, so a digest and the bytes it checks cannot come from two moments. This crate keeps no model name and no
//! digest.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::catalog::{self, Check, FILE_NAMES, Model, runs_model};
use canoa::content::{ContentHost, GenerateRequest, scheme_of, without_query};
#[cfg(feature = "whispercpp")]
use canoa::store::catalog::EngineVariant;
use canoa::store::catalog::{CatalogFile, FileCheck, ItemEngine, ModelItem, ModelsCatalog};
use canoa::store::extension::DefaultCatalog;
use coqui_acp_api::guatiao::library::{Object, ProviderError};
use coqui_acp_api::guatiao::{FromValue, Schema, Status, ToValue};
use guatiao_intake::Form;
use serde_json::Value;

use crate::{CANDLE, NAME};
#[cfg(feature = "whispercpp")]
use crate::{WHISPERCPP, WRITE_GGML};

/// The catalog generator id.
pub const SOURCE: &str = "whisper_hf";

/// What canoa.cfg calls the default catalog, `[store.whisper.catalogs.openai]`.
const LABEL: &str = "openai";
const DEFAULT_SOURCE: &str = "hf://openai?search=whisper";

/// The most a listing of repositories, and one repository's description, is read for.
const MOST_LISTING: u64 = 4 << 20;

/// The catalog the Whisper type registers: the default publisher's repositories, read at the branch they serve, with every field at
/// its default.
#[must_use]
pub fn default_catalog() -> DefaultCatalog {
    DefaultCatalog::generated(LABEL, SOURCE, DEFAULT_SOURCE)
}

/// What the source asks for: whose repositories, and which of them are models.
#[derive(ToValue, FromValue, Schema, Form, Debug, Clone, PartialEq, Eq)]
#[form(section(id = "source", label = "Hugging Face publisher"))]
#[non_exhaustive]
pub struct WhisperHfSettings {
    /// The repositories listed, by name after the owner: a name may hold `*` for any characters. None lists every one the search finds.
    #[map(default)]
    #[schema(section = "source", title = "Repositories listed")]
    pub include: Vec<String>,
    /// Repositories left out, by the same patterns.
    #[map(default)]
    #[schema(section = "source", title = "Repositories left out")]
    pub exclude: Vec<String>,
}

/// `text` as one part of a query string.
fn query_part(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn bad(why: impl ToString) -> ProviderError {
    ProviderError::new(Status::GUATIAO_ERR_BAD_VALUE, &why.to_string())
}

fn generate(
    source: &str,
    request: &GenerateRequest,
    host: &Object<dyn ContentHost>,
) -> Result<String, ProviderError> {
    if scheme_of(source).as_deref() != Some("hf") {
        return Err(bad("name a Hugging Face publisher or model repository"));
    }
    let bare = without_query(source).trim_end_matches('/');
    let path = bare.split_once("://").map_or("", |(_, path)| path);
    let pin = request
        .pin
        .as_deref()
        .filter(|pin| !pin.starts_with("sha256:"));
    let revision = pin.unwrap_or("main");
    let mut models = Vec::new();
    if let Some((owner, name)) = path.split_once('/') {
        if !canoa::content::is_component(owner) || !canoa::content::is_component(name) {
            return Err(bad("name a Hugging Face model repository"));
        }
        let uri = pin.map_or_else(
            || source.to_owned(),
            |pin| format!("{bare}?ref={}", query_part(pin)),
        );
        if let Some(model) = read_model(host, &uri, path)? {
            models.push(model);
        }
    } else {
        let fields: Value = serde_json::from_str(&request.fields)
            .map_err(|_| bad(format!("the fields of {} are not JSON", request.label)))?;
        let patterns = |name: &str| -> Vec<String> {
            fields[name]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        };
        let listing = host.open_json(source, MOST_LISTING)?;
        let repositories =
            catalog::repositories(&listing, &patterns("include"), &patterns("exclude"))
                .map_err(bad)?;
        for repository in repositories {
            let Some((owner, name)) = repository.split_once('/') else {
                continue;
            };
            if owner != path || !canoa::content::is_component(name) {
                continue;
            }
            let repository_uri = host.child(bare, name)?;
            let uri = format!("{repository_uri}?ref={}", query_part(revision));
            if let Some(model) = read_model(host, &uri, &repository)? {
                models.push(model);
            }
        }
    }
    catalog_of(revision, &models)
        .map(|catalog| catalog.to_json())
        .map_err(bad)
}

fn read_model(
    host: &Object<dyn ContentHost>,
    uri: &str,
    repository: &str,
) -> Result<Option<Model>, ProviderError> {
    let description = host.open_json(uri, MOST_LISTING)?;
    let model = catalog::model_of(&description).map_err(bad)?;
    if model
        .as_ref()
        .is_some_and(|model| model.repository != repository)
    {
        return Err(bad("the description names a different repository"));
    }
    Ok(model)
}

canoa::catalog_generator!(
    /// The Whisper models of a Hugging Face publisher.
    WhisperHf,
    "whisper_hf",
    "Whisper on Hugging Face",
    "whisper",
    "hf://owner[?search=TEXT] or hf://owner/name[?ref=REV]",
    settings = [WhisperHfSettings],
    endpoints = [],
    keys = [],
    generate
);

/// The forms whisper.cpp's file can be written in, the full-precision one first, each with what it costs against it.
#[cfg(feature = "whispercpp")]
fn variants() -> Vec<EngineVariant> {
    [
        ("f16", "f16", "Full precision: the largest file."),
        ("q8_0", "q8_0", "About 55% of the size of f16."),
        ("q5_1", "q5_1", "About 40% of the size of f16."),
        ("q5_0", "q5_0", "About 38% of the size of f16."),
    ]
    .into_iter()
    .filter(|(id, _, _)| canoa_whispercpp::Precision::parse(id).is_some())
    .map(|(id, label, detail)| EngineVariant::new(id, label).detailed(detail))
    .collect()
}

/// The engines that run `model`: Candle when it can, and whisper.cpp when this build has it, whose file the install writes.
fn engines_of(model: &Model) -> Vec<ItemEngine> {
    let mut engines = Vec::new();
    if runs_model(&model.id) {
        engines.push(ItemEngine::new(
            CANDLE,
            "Candle",
            FILE_NAMES.map(|name| format!("{}/{name}", model.id)),
        ));
    }
    #[cfg(feature = "whispercpp")]
    engines.push(
        ItemEngine::new(
            WHISPERCPP,
            "Whisper.cpp",
            [canoa_whispercpp::GGML_FILE, canoa_whispercpp::GGML_RECORD]
                .map(|name| format!("{}/{name}", model.id)),
        )
        .making(WRITE_GGML, variants()),
    );
    engines
}

/// The catalog of `models`, as read at `revision`.
///
/// # Errors
///
/// When there is no model.
pub fn catalog_of(revision: &str, models: &[Model]) -> Result<ModelsCatalog, String> {
    if models.is_empty() {
        return Err(format!(
            "no repository lists the three files {NAME} reads at {revision}"
        ));
    }
    let items = models
        .iter()
        .map(|model| {
            let mut item = ModelItem::new(&model.id, &model.label);
            item.by = model.repository.split('/').next().map(str::to_owned);
            item.tags = vec![
                "speech-to-text".to_owned(),
                if runs_model(&model.id) {
                    "Every language"
                } else {
                    "English only"
                }
                .to_owned(),
            ];
            item.license.clone_from(&model.license);
            item.facts = vec![
                (
                    "Size".to_owned(),
                    format!("{} MB", model.bytes().div_ceil(1_000_000)),
                ),
                ("Repository".to_owned(), model.repository.clone()),
                ("Revision".to_owned(), model.revision.clone()),
            ];
            item.files = model
                .files
                .iter()
                .map(|file| {
                    let check = match &file.check {
                        Check::Sha256(value) => FileCheck::Sha256(value.clone()),
                        Check::GitBlob(value) => FileCheck::GitBlob(value.clone()),
                    };
                    CatalogFile::new(
                        format!(
                            "hf://{}/{}?ref={}",
                            model.repository, file.name, model.revision
                        ),
                        format!("{}/{}", model.id, file.name),
                    )
                    .sized(file.bytes)
                    .checked(check)
                })
                .collect();
            item.engines = engines_of(model);
            item
        })
        .collect();
    Ok(ModelsCatalog::new(Some(revision.to_owned()), items))
}

#[cfg(all(test, feature = "whispercpp"))]
#[path = "source_tests.rs"]
mod tests;
