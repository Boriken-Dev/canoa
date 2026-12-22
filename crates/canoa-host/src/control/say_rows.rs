//! The parameters and the rows of `speech/voices`, `speech/say`, `speech/audio`, `speech/stop` and `speech/say_configure`.

use std::collections::BTreeMap;

use canoa::speech::output::{OutputInfo, Voice};
use coqui_acp_api::guatiao::{FromValue, Value as Given};
use serde::{Deserialize, Serialize};

use super::typed_wire::{Settings, Typed};

/// What `speech/voices` takes.
#[derive(FromValue, Debug, Clone, Default, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(super) struct VoicesParams {
    /// Lists this provider alone.
    pub provider: Option<String>,
    /// Lists the voices that speak this language.
    pub language: Option<String>,
}

/// What `speech/say` takes.
#[derive(FromValue, Debug, Clone, PartialEq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(super) struct SayParams {
    /// The provider that speaks.
    pub provider: String,
    /// What it reads aloud.
    pub text: String,
    pub voice: Option<String>,
    pub model: Option<String>,
    pub style: Option<String>,
    pub language: Option<String>,
    /// How fast, 1 being normal.
    pub speed: Option<f64>,
}

/// What `speech/audio` takes.
#[derive(FromValue, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(super) struct AudioParams {
    /// The utterance `speech/say` opened.
    pub utterance: String,
    /// How long to wait for audio, in milliseconds.
    pub wait_ms: Option<u64>,
    /// The most audio to answer, in bytes before base64.
    pub max_bytes: Option<u64>,
}

/// What `speech/stop` takes.
#[derive(FromValue, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(super) struct StopParams {
    /// The utterance to end.
    pub utterance: String,
}

/// What `speech/say_configure` takes.
#[derive(FromValue, Debug, Clone, PartialEq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(super) struct ConfigureParams {
    /// The name of the `[say.NAME]` table.
    pub name: String,
    /// Takes the table out.
    pub remove: Option<bool>,
    /// `true` turns on a table the person's file turned off: its `enabled = false` is taken out and nothing else is written.
    pub enabled: Option<bool>,
    /// The provider the table is for.
    pub provider: Option<String>,
    /// The provider's own settings, the members its schema names: each is checked against that schema before it is written.
    pub settings: Option<BTreeMap<String, Given>>,
}

/// A kind of provider, with the schema and the form its settings are drawn with.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct SayType {
    pub id: String,
    pub title: String,
    pub description: String,
    pub schema: crate::forms::Doc,
    pub form: crate::forms::Form,
}

/// One provider of `speech/voices`: the table that names it and what the provider says of itself.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct SayEntry {
    pub name: String,
    pub provider: Option<String>,
    /// Whether the host offers it without a table in canoa.cfg.
    pub builtin: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    /// The table's settings, a secret that is set answered as the placeholder.
    pub settings: Settings,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
    /// What the provider describes itself with (the title the table gives replaces the provider's, and the models it lists now
    /// replace the ones it describes); absent while the provider cannot be asked.
    #[serde(flatten, default, skip_serializing_if = "Option::is_none")]
    pub info: Option<Typed<OutputInfo>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub models_problem: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voices: Option<Typed<Vec<Voice>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voices_problem: Option<String>,
    /// What the layer that gives the table is called, when it is not the person's own canoa.cfg: a save writes a table of the same
    /// name to the person's own, which replaces it, and a removal turns it off there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layer: Option<String>,
    /// `false` when the person's own file turns the table of another layer off: it is listed so it can be turned on, and nothing
    /// of it is started or reached.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
}

impl SayEntry {
    /// The entry of provider table `name`, before the provider is asked.
    pub(super) fn named(
        name: &str,
        provider: Option<&str>,
        builtin: bool,
        account: Option<&str>,
    ) -> Self {
        Self {
            name: name.to_owned(),
            provider: provider.map(str::to_owned),
            builtin,
            account: account.map(str::to_owned),
            ..Self::default()
        }
    }
}

/// `speech/voices`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct VoicesAnswer {
    pub types: Vec<SayType>,
    pub providers: Vec<SayEntry>,
}

/// `speech/say`: the utterance that was opened and the audio it will make.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Spoken {
    pub utterance: String,
    pub encoding: String,
    pub rate: u32,
    pub channels: u8,
}

/// `speech/audio`: the next audio, base64.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Chunk {
    pub audio: String,
    pub done: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// `speech/stop`: nothing to say.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Stopped {}

/// `speech/say_configure` that took a table out.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Removed {
    pub name: String,
    pub removed: bool,
}

/// `speech/say_configure` that turned a table on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Enabled {
    pub name: String,
    pub enabled: bool,
}

/// `speech/say_configure` that wrote a table.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Saved {
    pub name: String,
    pub provider: String,
    pub saved: bool,
}
