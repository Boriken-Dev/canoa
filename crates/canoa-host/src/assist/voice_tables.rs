//! The speech providers the person set up in canoa.cfg (`[speech.NAME]` turns recordings into text, `[say.NAME]` reads text aloud),
//! and the operating system's voice, as backends of `transcribe` and `speak`: `speech:NAME` and `say:NAME`.
//!
//! A table that names an account, an offer or a Store service is opened as `speech/open` and `speech/say` open it, through
//! [`VoiceReach`]: the account's key is read from its store when a request needs the provider (never kept here), the installed
//! program and the running service of a Store type are found then too, so a program that is not installed or a key that is refused
//! fails that request and the next backend serves it. The voices the host offers by itself (Piper from the Store, an account's
//! voice service) are `say:NAME` as well, unless a table of the person's has the name.
//!
//! A provider is built when a request needs it, so listing the backends starts nothing.

use alloc::sync::Arc;
use std::path::{Path, PathBuf};

use canoa::sdk::{SpeakReply, SpeakRequest, TranscribeReply, TranscribeRequest};
use serde_json::Value;

use super::voice::{ProviderSpeaker, ProviderTranscriber, Speaker, Transcriber, VoiceBackend};
use super::{AudioFlow, Backend};
use crate::config::Layers;
use crate::control::Stores;
use crate::control::assist_lend::VoiceReach;

/// The provider the operating system's voice is, which a host with no `[say.system]` table of its own still has.
const SYSTEM: &str = "system";

/// A `[speech.NAME]` table, built for each recording.
struct RecognizerTable {
    base: PathBuf,
    table: Value,
    reach: VoiceReach,
}

impl Transcriber for RecognizerTable {
    fn transcribe(&self, request: &TranscribeRequest) -> Result<TranscribeReply, String> {
        let (provider, code) = self.reach.recognizer(&self.base, &self.table)?;
        ProviderTranscriber::new(provider, code).transcribe(request)
    }
}

/// A voice provider and the code that has to stay loaded while it lives.
type Opened = (
    Arc<dyn canoa::speech::output::SpeechOutput>,
    Option<Arc<coqui_acp_api::guatiao::library::Registry>>,
);

/// The voice of a Store type, whose table is made of the copy installed when the text comes.
struct StoreVoice {
    base: PathBuf,
    name: String,
    reach: VoiceReach,
}

impl StoreVoice {
    fn opened(&self) -> Result<Opened, String> {
        self.reach.store_voice(&self.base, &self.name)
    }
}

impl Speaker for StoreVoice {
    fn speak(&self, request: &SpeakRequest) -> Result<SpeakReply, String> {
        let (provider, code) = self.opened()?;
        ProviderSpeaker::new(provider, code).speak(request)
    }

    fn stream(&self, request: &SpeakRequest) -> Result<Box<dyn AudioFlow>, String> {
        let (provider, code) = self.opened()?;
        ProviderSpeaker::new(provider, code).stream(request)
    }
}

/// A `[say.NAME]` table, built for each text.
struct VoiceTable {
    base: PathBuf,
    table: Value,
    reach: VoiceReach,
}

impl Speaker for VoiceTable {
    fn speak(&self, request: &SpeakRequest) -> Result<SpeakReply, String> {
        let (provider, code) = self.reach.voice(&self.base, &self.table)?;
        ProviderSpeaker::new(provider, code).speak(request)
    }

    fn stream(&self, request: &SpeakRequest) -> Result<Box<dyn AudioFlow>, String> {
        let (provider, code) = self.reach.voice(&self.base, &self.table)?;
        ProviderSpeaker::new(provider, code).stream(request)
    }
}

/// The tables of `section` in the canoa.cfg at `file`, by name, as that one file holds them.
fn tables_of(file: &Path, section: &str) -> Vec<(String, Value)> {
    let Ok(Some(found)) = crate::config_store::FileStore::section_of(file, section) else {
        return Vec::new();
    };
    found
        .into_iter()
        .filter(|(name, _)| valid_name(name))
        .filter_map(|(name, table)| Some((name.to_string(), canoa::config_store::json_of(&table)?)))
        .filter(|(_, table)| table.is_object())
        .collect()
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 40
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

/// One table of a section as every layer of canoa.cfg says it together.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Merged {
    /// The table's name.
    pub(crate) name: String,
    /// The table as the highest layer that names it holds it, whole.
    pub(crate) table: Value,
    /// What the layer that gives it is called, when it is not the person's own.
    pub(crate) layer: Option<String>,
    /// Whether the person's own `enabled = false` turns off a table a lower layer gives: it is listed, so it can be turned on
    /// again, and nothing starts or reaches it.
    pub(crate) off: bool,
}

impl Merged {
    /// The id of the provider the table names.
    pub(crate) fn provider(&self) -> Option<&str> {
        const KEY: &str = "provider";
        self.table.get(KEY).and_then(Value::as_str)
    }

    /// Whether the person's own layer is the one that gives this table, so a save or a removal is theirs to make.
    pub(crate) const fn is_own(&self) -> bool {
        self.layer.is_none()
    }
}

/// The tables of one section of every layer, lowest first, as one list. A table is one entry, named by its key: a higher layer's
/// table of the same name replaces a lower one's whole, so an administrator's secret never meets a key of the person's. A table
/// whose `enabled` is false is left out, except the person's own over a lower one, which is listed `off` so it can be turned on
/// again (what starts or reaches a table leaves `off` ones out). `layers` are `[speech]` or `[say]` as
/// each layer holds it, with the label a person is told for it and whether it is the person's own, which a write reaches alone.
pub(crate) fn merged(layers: &[crate::store::layers::StoreLayer]) -> Vec<Merged> {
    let mut tables: Vec<Merged> = Vec::new();
    for layer in layers {
        let Some(held) = layer.table.as_object() else {
            continue;
        };
        for (name, table) in held {
            if !valid_name(name) || !table.is_object() {
                continue;
            }
            let mut table = table.clone();
            if let (false, Some(base)) = (layer.own, layer.base.as_deref()) {
                from_folder(&mut table, base);
            }
            let mut each = Merged {
                name: name.clone(),
                table,
                layer: (!layer.own).then(|| layer.label.clone()),
                off: false,
            };
            let at = tables.iter().position(|had| had.name == *name);
            if let Some(at) = at
                && layer.own
                && is_disabled(&each.table)
                && !is_disabled(&tables[at].table)
                && !tables[at].is_own()
            {
                // The person's file turns a lower table off: it stays listed, as the lower layer gives it when that is all the
                // person's table says, and as their own when it says more.
                let lower = &tables[at];
                each.layer.clone_from(&lower.layer);
                each.off = true;
                if only_enabled(&each.table) {
                    each.table.clone_from(&lower.table);
                }
            }
            match at {
                Some(at) => tables[at] = each,
                None => tables.push(each),
            }
        }
    }
    tables.retain(|each| each.off || !is_disabled(&each.table));
    tables
}

fn is_disabled(table: &Value) -> bool {
    table.get("enabled") == Some(&Value::Bool(false))
}

/// Whether `enabled` is the one key of `table`.
fn only_enabled(table: &Value) -> bool {
    table.as_object().is_some_and(|map| map.len() == 1)
}

/// The keys of a table that name a file or a folder: where the provider comes from, and the program or the voices it runs with.
const PATH_KEYS: [&str; 4] = ["library", "source", "program", "voices_dir"];

/// Puts the folder of the file that holds a lower layer's `table` in front of each relative path it names, so the path means the
/// file beside the administrator's canoa.cfg and not one of the same name in the person's folder. A program named with no folder
/// (`espeak-ng`) is found on the path as ever, and `bundled:js` is no file.
fn from_folder(table: &mut Value, base: &Path) {
    let from = |text: &str| {
        let joined = base.join(text);
        std::path::absolute(&joined).unwrap_or(joined)
    };
    let relative = |text: &str| !text.is_empty() && !Path::new(text).is_absolute();
    let Some(map) = table.as_object_mut() else {
        return;
    };
    for key in PATH_KEYS {
        let Some(Value::String(text)) = map.get_mut(key) else {
            continue;
        };
        let bare_program = key == "program" && !text.contains(['/', '\\']);
        if relative(text) && !bare_program && text.as_str() != crate::provider::BUNDLED_JS {
            *text = from(text).to_string_lossy().into_owned();
        }
    }
    let Some(Value::Object(settings)) = map.get_mut("source_settings") else {
        return;
    };
    for key in ["dirs", "manifests", "paths", "import_dirs"] {
        if let Some(Value::Array(items)) = settings.get_mut(key) {
            for item in items {
                if let Value::String(text) = item
                    && relative(text)
                {
                    *text = from(text).to_string_lossy().into_owned();
                }
            }
        }
    }
    if let Some(Value::String(text)) = settings.get_mut("home")
        && relative(text)
    {
        *text = from(text).to_string_lossy().into_owned();
    }
}

/// The tables of `section` as every file of `layers` says them together.
pub(crate) fn tables_over(layers: &Layers, section: &str) -> Vec<Merged> {
    let mut files: Vec<&Path> = layers.files.iter().map(PathBuf::as_path).collect();
    if !files.contains(&layers.own.as_path()) {
        files.push(&layers.own);
    }
    let held: Vec<crate::store::layers::StoreLayer> = files
        .into_iter()
        .map(|file| crate::store::layers::StoreLayer {
            label: file.display().to_string(),
            own: file == layers.own,
            base: file.parent().map(Path::to_path_buf),
            table: Value::Object(tables_of(file, section).into_iter().collect()),
        })
        .collect();
    merged(&held).into_iter().filter(|each| !each.off).collect()
}

fn title_of(name: &str, table: &Value) -> String {
    table
        .get("title")
        .and_then(Value::as_str)
        .map_or_else(|| name.to_owned(), str::to_owned)
}

/// The backends the person's speech tables make, the voices the host offers by itself and the operating system's voice, from the
/// already-loaded `config` and `registries` plus the layers' own speech tables. `home` is where the accounts' credentials rest and
/// `stores` the Store, when the host has one.
pub(super) fn backends_of(
    config: &crate::config::Config,
    registries: &[Arc<coqui_acp_api::guatiao::library::Registry>],
    layers: &Layers,
    home: &Path,
    stores: Option<&Stores>,
) -> Vec<Arc<dyn Backend>> {
    backends_with(
        layers,
        &VoiceReach::new(layers, home, stores),
        Some((config, registries)),
    )
}

/// As [`backends_of`], over a `reach` made by the caller.
#[cfg(test)]
pub(crate) fn backends_from(layers: &Layers, reach: &VoiceReach) -> Vec<Arc<dyn Backend>> {
    backends_with(layers, reach, None)
}

fn backends_with(
    layers: &Layers,
    reach: &VoiceReach,
    loaded: Option<(
        &crate::config::Config,
        &[Arc<coqui_acp_api::guatiao::library::Registry>],
    )>,
) -> Vec<Arc<dyn Backend>> {
    let base = layers
        .own
        .parent()
        .map_or_else(|| PathBuf::from("."), Path::to_path_buf);
    let mut made: Vec<Arc<dyn Backend>> = Vec::new();
    for Merged { name, table, .. } in tables_over(layers, "speech") {
        made.push(Arc::new(
            VoiceBackend::new(
                format!("speech:{name}"),
                format!("{}, speech to text", title_of(&name, &table)),
                format!(
                    "Wherever the provider of [speech.{name}] sends a recording: its page in Settings, Voice, says."
                ),
            )
            .listening(Arc::new(RecognizerTable {
                base: base.clone(),
                table,
                reach: reach.clone(),
            })),
        ));
    }
    let mut voices: Vec<(String, Value)> = tables_over(layers, "say")
        .into_iter()
        .map(|each| (each.name, each.table))
        .collect();
    if !voices.iter().any(|(name, _)| name == SYSTEM) && cfg!(any(windows, unix)) {
        let mut table = serde_json::Map::new();
        table.insert(
            "provider".to_owned(),
            Value::String("speech_say_system".to_owned()),
        );
        voices.push((SYSTEM.to_owned(), Value::Object(table)));
    }
    let account_voices = match loaded {
        Some((config, registries)) => reach.account_voices_of(config, registries),
        None => reach.account_voices(),
    };
    for (name, table) in account_voices {
        if !voices.iter().any(|(each, _)| *each == name) {
            voices.push((name, table));
        }
    }
    // The Store's voices are listed by type and found installed (or not) when asked, so one installed later is there at its next use.
    let stored: Vec<String> = reach
        .store_voices()
        .names()
        .into_iter()
        .filter(|name| !voices.iter().any(|(each, _)| each == name))
        .collect();
    for name in stored {
        let held = Arc::clone(reach.store_voices());
        let asked = name.clone();
        made.push(Arc::new(
            VoiceBackend::new(
                format!("say:{name}"),
                format!("{name}, read aloud"),
                format!(
                    "Wherever the voice of the Store's {name} sends the text: its page in Settings, Voice, says."
                ),
            )
            .speaking(Arc::new(StoreVoice {
                base: base.clone(),
                name,
                reach: reach.clone(),
            }))
            .only_when(Arc::new(move || held.installed(&asked))),
        ));
    }
    for (name, table) in voices {
        made.push(Arc::new(
            VoiceBackend::new(
                format!("say:{name}"),
                format!("{}, read aloud", title_of(&name, &table)),
                format!(
                    "Wherever the provider of [say.{name}] sends the text: its page in Settings, Voice, says."
                ),
            )
            .speaking(Arc::new(VoiceTable {
                base: base.clone(),
                table,
                reach: reach.clone(),
            })),
        ));
    }
    made
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "json")]
    #[test]
    fn the_voice_tables_of_a_json_canoa_cfg_are_found() {
        let dir = crate::test_isolation::temp_dir()
            .join(format!("canoa-voices-json-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("directory");
        let file = dir.join("canoa.cfg");
        std::fs::write(
            &file,
            "#!json\n{\"say\": {\"mine\": {\"provider\": \"voice\", \"title\": null}, \"bad name\": {\"provider\": \"x\"}}}",
        )
        .expect("write");
        let found = tables_of(&file, "say");
        std::fs::remove_dir_all(&dir).expect("cleanup");
        assert_eq!(
            found,
            vec![("mine".to_owned(), serde_json::json!({"provider": "voice"}))]
        );
    }

    #[test]
    fn account_voices_are_built_from_the_loaded_config_without_reloading_files() {
        let dir = crate::test_isolation::temp_dir()
            .join(format!("canoa-voices-loaded-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("directory");
        let missing = dir.join("not-a-valid-canoa.cfg");
        // Write invalid syntax to disk so any reload via Config::load_layers would fail.
        std::fs::write(&missing, "not valid = [toml").expect("write broken file");
        let config = crate::config::Config::from_str_in(
            r#"
[host.accounts.work]
kind = "openai-api-key"
id = "id-work"
"#,
            &dir,
        )
        .expect("in-memory config");
        let registries = crate::control::providers::registries_of(Some(&config));
        let layers = Layers::from_files(vec![missing]);
        let backends = backends_of(&config, &registries, &layers, &dir, None);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(
            backends
                .iter()
                .any(|backend| backend.id() == "say:openai:work"),
            "expected say:openai:work from loaded config without reloading disk layers, got: {:?}",
            backends.iter().map(|b| b.id()).collect::<Vec<_>>()
        );
    }
}
