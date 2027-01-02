//! `store/catalogs`: for each Store type that reads catalogs, what it calls them, the catalogs canoa.cfg lists under it and the
//! catalog generators whose form can add one. Each type answers from its own table, `[store.<type>.catalogs]`, so a catalog added
//! under one type is never listed under another.

use coqui_acp_api::guatiao::FromValue;
use serde::Serialize;
use serde_json::Value;

use super::content_schemes::GeneratorRow;
use super::{Caller, Control, DENIED, Grant};
use crate::store::catalog_run::Run;
use crate::store::catalogs::{TypeCatalogs, built_in_types, merge, row_of, table_of};
use crate::store::layers::{StoreLayer, annotate};

type Refused = (i32, String);

/// What `store/catalogs` takes.
#[derive(FromValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(super) struct StoreCatalogsParams {
    #[map(rename = "type")]
    kind: Option<String>,
}

#[derive(Debug, Serialize)]
struct WordsRow {
    noun: String,
    plural: String,
    lists: String,
}

#[derive(Debug, Serialize)]
struct DefaultCatalogRow {
    label: String,
    source: Option<Value>,
}

#[derive(Debug, Serialize)]
struct ReadableSchemeRow {
    scheme: String,
    grammar: String,
    title: String,
    resolves: bool,
}

#[derive(Debug, Serialize)]
struct TypeCatalogRow {
    #[serde(rename = "type")]
    kind: String,
    title: String,
    words: WordsRow,
    default: Option<DefaultCatalogRow>,
    format: Option<String>,
    catalogs: Vec<Value>,
    generators: Vec<GeneratorRow>,
    schemes: Vec<ReadableSchemeRow>,
    #[serde(skip_serializing_if = "Option::is_none")]
    skills_search: Option<&'static str>,
}

/// `store/catalogs`.
#[derive(Debug, Serialize)]
pub(super) struct StoreCatalogsReply {
    schema: u8,
    types: Vec<TypeCatalogRow>,
}

impl Control {
    /// `store/catalogs` `{"type"?: string}` -> `{"schema": 1, "types": [{"type", "title", "words": {"noun", "plural", "lists"},
    /// "default"?: {"label", "source"}, "format"?, "catalogs": [{"label", "generator"?, "fields", "source"?, "default", "origin", "enabled", "pin"?, "ttl"?, "keys"?, "endpoints"?, "trust"? (`pinned`), "snapshot"?, "fetched"?, "from"?, "problem"?}],
    /// "generators": [{"id", "title", "help"?, "extension"?, "types", "source", "grammar"?, "schema"?, "form"?}], "schemes": [...]}]}`, the
    /// schema and the form a guatiao schema and a guatiao-intake form document. With `type` only that type is answered.
    /// Needs `overlay.read`, as the catalogs it lists do.
    pub(super) fn store_catalogs(
        &self,
        caller: &Caller,
        asked: StoreCatalogsParams,
    ) -> Result<StoreCatalogsReply, Refused> {
        if !caller.may(Grant::OverlayRead) {
            return Err((
                DENIED,
                "this key does not hold the overlay.read grant".to_owned(),
            ));
        }
        let wanted = asked.kind.as_deref();
        let store = self.store_section();
        let layers = self.store_layers();
        let mut kinds = built_in_types();
        let mut run = None;
        if let Ok(stores) = self.stores() {
            kinds.extend(stores.catalog_types());
            run = Some(stores.catalog_run());
        }
        let sources = self.content_sources();
        let mut types = Vec::new();
        for kind in kinds
            .iter()
            .filter(|kind| wanted.is_none_or(|id| id == kind.id))
        {
            types.push(answer_for(kind, &store, &layers, &sources, run.as_ref()));
        }
        if let Some(id) = wanted
            && types.is_empty()
        {
            return Err((
                super::NOT_FOUND,
                format!("this host has no Store type {id:?} that reads catalogs"),
            ));
        }
        Ok(StoreCatalogsReply { schema: 1, types })
    }
}

// typed-boundary: free-form `[store]` holds provider-defined catalog tables read by `table_of`
fn answer_for(
    kind: &TypeCatalogs,
    store: &Value,
    layers: &[StoreLayer],
    sources: &crate::store::sources::Sources,
    run: Option<&Run>,
) -> TypeCatalogRow {
    let generators = sources
        .content()
        .generators()
        .filter(|(info, _)| info.serves(&kind.id))
        .map(|(info, extension)| GeneratorRow::from_info(info, extension.map(str::to_owned)))
        .collect();
    let mut catalogs: Vec<Value> = merge(kind, table_of(store, &kind.id))
        .iter()
        .map(|merged| {
            let mut row = row_of(kind, merged);
            if let (Some(run), Ok(entry)) = (run, &merged.parsed)
                && kind.format.is_some()
                && entry.enabled
            {
                // What was last read, with nothing asked: the page is opened without waiting on any source.
                let seen = run.peek(kind, entry);
                row["fetched"] = seen["fetched"].clone();
                row["from"] = seen["from"].clone();
            }
            row
        })
        .collect();
    annotate(&mut catalogs, &kind.id, layers);
    TypeCatalogRow {
        kind: kind.id.clone(),
        title: kind.title.clone(),
        words: WordsRow {
            noun: kind.noun.clone(),
            plural: kind.plural.clone(),
            lists: kind.lists.clone(),
        },
        default: kind.defaults.first().map(|default| DefaultCatalogRow {
            label: default.label.clone(),
            source: default.fields.get("source").cloned(),
        }),
        format: kind.format.clone(),
        catalogs,
        generators,
        schemes: readable_schemes(kind, sources),
        skills_search: (kind.id == "skills").then_some(crate::control::skill_search::DEFAULT_BASE),
    }
}

/// The URI schemes a source of `kind` may be written in: the ones this host serves now (a source turned off offers none) that
/// the type reads. Overlays, skills and extensions are read out of a git repository; any other type reads a document from any
/// scheme.
fn readable_schemes(
    kind: &TypeCatalogs,
    sources: &crate::store::sources::Sources,
) -> Vec<ReadableSchemeRow> {
    let trees = matches!(kind.id.as_str(), "overlays" | "skills" | "extensions");
    sources
        .content()
        .schemes()
        .into_iter()
        .filter(|row| row.on)
        .filter(|row| !trees || crate::content::tree::GIT_SCHEMES.contains(&row.scheme.as_str()))
        .map(|row| ReadableSchemeRow {
            scheme: row.scheme,
            grammar: row.grammar,
            title: row.title,
            resolves: row.resolves,
        })
        .collect()
}
