//! The parameters and the rows of `config/layers`, `config/change`, `config/advanced` and `config/advanced_set`.
//!
//! What a layer's document and a table's values hold is canoa.cfg's own tree, which nothing here knows the members of, so those are
//! carried as the JSON the file reads to; a table's schema is the form the editor draws.

use coqui_acp_api::guatiao::{FromValue, Value as Config};
use serde::Serialize;
use serde_json::Value;

/// One change of `config/change`.
#[derive(FromValue, Debug, Clone, PartialEq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct OpParams {
    /// The keys from the top of the file.
    pub path: Vec<String>,
    /// What the path holds from now on; the path is taken out when absent or null.
    pub value: Option<Config>,
}

/// What `config/change` takes.
#[derive(FromValue, Debug, Clone, PartialEq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct ChangeParams {
    pub ops: Vec<OpParams>,
    /// Whether to only say whether the change would be made.
    pub check: Option<bool>,
    /// The revision the caller read; a change after it is refused.
    pub revision: Option<String>,
}

/// What `config/advanced_set` takes.
#[derive(FromValue, Debug, Clone, PartialEq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct AdvancedSetParams {
    /// The table, or the entry of a table of entries, from the top of the file.
    pub path: Vec<String>,
    /// What it holds from now on; it is taken out when absent or null.
    pub value: Option<Config>,
    pub check: Option<bool>,
    pub revision: Option<String>,
}

/// A layer of the configuration, with the document it holds.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub(crate) struct LayerRow {
    pub id: String,
    pub label: String,
    pub origin: Option<String>,
    pub writable: bool,
    pub role: &'static str,
    pub extension: Option<String>,
    pub document: Value,
}

/// What `config/layers` answers.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub(crate) struct Layers {
    pub name: Option<String>,
    pub base_dir: Option<String>,
    pub revision: String,
    pub layers: Vec<LayerRow>,
}

/// What `config/change` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Changed {
    pub revision: String,
    /// Whether the host has to start again to read it.
    pub restart: bool,
}

/// What `config/advanced_set` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct AdvancedChanged {
    pub path: Vec<String>,
    pub revision: String,
    pub restart: bool,
}

/// What a lower layer gives for a key of a table, and which layer it is.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub(crate) struct Inherited {
    pub layer: String,
    pub value: Value,
}

/// A table the generic editor offers.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub(crate) struct TableRow {
    pub path: &'static [&'static str],
    pub title: String,
    /// `flat`, `entries`, `list` or `pairs`.
    pub shape: &'static str,
    /// The guatiao schema of one entry, the form the editor draws.
    pub schema: crate::forms::Doc,
    /// What the person's own file holds; `null` when it holds none.
    pub own: Value,
    pub inherited: indexmap::IndexMap<String, Inherited>,
}

/// What `config/advanced` answers.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub(crate) struct Advanced {
    pub tables: Vec<TableRow>,
    pub revision: String,
    pub restart: bool,
}
