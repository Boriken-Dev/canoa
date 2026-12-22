//! The rows `speech/offers` and `speech/enable` answer and the table of a `[speech]` or `[say]` provider the host writes.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// A model an offer can transcribe with.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct ModelChoice {
    pub id: String,
    pub label: String,
    pub capabilities: Vec<String>,
}

impl ModelChoice {
    /// A model that transcribes.
    pub(super) fn transcribing(id: &str, label: &str) -> Self {
        Self {
            id: id.to_owned(),
            label: label.to_owned(),
            capabilities: vec!["speech_to_text".to_owned()],
        }
    }
}

/// One offer of `speech/offers`: what the person could turn on, and whether it is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Offer {
    pub id: String,
    pub title: String,
    pub summary: String,
    /// A program's or a service's licence; an account's offer has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<Option<String>>,
    pub local: bool,
    #[serde(rename = "where")]
    pub location: String,
    /// The store a program is installed through (a program's offer).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub store: Option<Option<String>>,
    /// The Store type whose service the offer calls (a service's offer).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service: Option<String>,
    /// The account whose key the offer is sent under (an account's offer).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    pub default_model: Option<String>,
    pub models: Vec<ModelChoice>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installed: Option<bool>,
    /// The installed copy's version (a program's offer).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<Option<String>>,
    pub unavailable: Option<String>,
    /// The name of the provider already made of the offer.
    pub provider: Option<String>,
    /// `false` when the person's own file turns that provider off, a table another layer gives: it is listed so it can be turned on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
}

/// `speech/offers`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Offers {
    pub offers: Vec<Offer>,
}

/// What `speech/enable` and `speech/configure` answer: the provider that was written.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Saved {
    pub name: String,
    pub provider: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    pub saved: bool,
}

/// The table of a provider the host writes in `[speech]` or `[say]`: the keys that are the host's, then the provider's own
/// settings. Members left `None` are not written.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct ProviderTable {
    /// The id of the provider that serves the table.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    /// The offer the table was made from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offer: Option<String>,
    /// The account whose key the provider uses.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    /// The Store type whose service on this computer the provider calls.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service: Option<String>,
    /// The settings of the provider itself.
    #[serde(flatten)]
    pub settings: Map<String, Value>,
}

impl ProviderTable {
    /// A table of `provider` made from `offer`, holding `settings`.
    pub(super) fn made(provider: &str, offer: &str, settings: Map<String, Value>) -> Self {
        Self {
            provider: Some(provider.to_owned()),
            offer: Some(offer.to_owned()),
            settings,
            ..Self::default()
        }
    }

    /// The table as the object canoa.cfg keeps.
    pub(super) fn into_map(self) -> Map<String, Value> {
        match serde_json::to_value(self) {
            Ok(Value::Object(map)) => map,
            _ => Map::new(),
        }
    }
}
