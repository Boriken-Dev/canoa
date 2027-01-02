//! `content/schemes`: the URI schemes this host reads, the provider that serves each and who brought it, the catalog generators, and
//! the providers a library offered that this host does not run, with the reason.

use serde::Serialize;

use super::Control;

/// One URI scheme of `content/schemes`.
#[derive(Debug, Serialize)]
struct SchemeRow {
    scheme: String,
    grammar: String,
    title: String,
    provider: String,
    extension: Option<String>,
    lists: bool,
    resolves: bool,
    state: &'static str,
}

/// One catalog generator of `content/schemes`.
#[derive(Debug, Serialize)]
pub(super) struct GeneratorRow {
    pub id: String,
    pub title: String,
    pub help: Option<String>,
    pub extension: Option<String>,
    pub types: Vec<String>,
    pub source: &'static str,
    pub grammar: Option<String>,
    pub schema: Option<crate::forms::Doc>,
    pub form: Option<crate::forms::Form>,
}

/// One provider a library offered that this host does not run.
#[derive(Debug, Serialize)]
struct RefusedRow {
    kind: String,
    id: String,
    extension: Option<String>,
    why: String,
}

/// `content/schemes`.
#[derive(Debug, Serialize)]
pub(super) struct SchemesReply {
    schema: u8,
    schemes: Vec<SchemeRow>,
    generators: Vec<GeneratorRow>,
    refused: Vec<RefusedRow>,
}

impl GeneratorRow {
    pub(super) fn from_info(
        info: &canoa::content::GeneratorInfo,
        extension: Option<String>,
    ) -> Self {
        Self {
            id: info.id.clone(),
            title: info.title.clone(),
            help: info.help.clone(),
            extension,
            types: info.types.clone(),
            source: info.source.word(),
            grammar: info.grammar.clone(),
            schema: info.schema.clone().map(crate::forms::Doc::new),
            form: info.form.clone().map(crate::forms::Form::new),
        }
    }
}

impl Control {
    /// `content/schemes` `{}` -> `{"schema": 1, "schemes": [{"scheme", "grammar", "title", "provider", "extension"?, "lists",
    /// "resolves", "state": "on" | "off"}], "generators": [{"id", "title", "help"?, "extension"?, "types", "source", "grammar"?,
    /// "schema"?, "form"?}], "refused": [{"kind", "id", "extension"?, "why"}]}`. A provider `[host.disabled]` turns off stays
    /// listed with `state` `off`. Needs `config.read`.
    pub(super) fn content_schemes(&self) -> SchemesReply {
        let sources = self.content_sources();
        let content = sources.content();
        let schemes = content
            .schemes()
            .into_iter()
            .map(|row| SchemeRow {
                scheme: row.scheme,
                grammar: row.grammar,
                title: row.title,
                provider: row.provider,
                extension: row.extension,
                lists: row.lists,
                resolves: row.resolves,
                state: if row.on { "on" } else { "off" },
            })
            .collect();
        let generators = content
            .generators()
            .map(|(info, extension)| GeneratorRow::from_info(info, extension.map(str::to_owned)))
            .collect();
        let refused = content
            .refused()
            .iter()
            .map(|each| RefusedRow {
                kind: each.kind.to_owned(),
                id: each.id.clone(),
                extension: each.extension.clone(),
                why: each.why.clone(),
            })
            .collect();
        SchemesReply {
            schema: 1,
            schemes,
            generators,
            refused,
        }
    }
}
