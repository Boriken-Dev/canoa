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

/// The tables of `section` in the person's canoa.cfg, by name.
fn tables_of(file: &Path, section: &str) -> Vec<(String, Value)> {
    let Ok(Some(found)) = crate::config_store::FileStore::section_of(file, section) else {
        return Vec::new();
    };
    found
        .into_iter()
        .filter(|(name, _)| {
            !name.is_empty()
                && name.len() <= 40
                && name
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
        })
        .filter_map(|(name, table)| Some((name.to_string(), canoa::config_store::json_of(&table)?)))
        .filter(|(_, table)| table.is_object())
        .collect()
}

fn title_of(name: &str, table: &Value) -> String {
    table
        .get("title")
        .and_then(Value::as_str)
        .map_or_else(|| name.to_owned(), str::to_owned)
}

/// The backends the person's speech tables make, the voices the host offers by itself and the operating system's voice, from the
/// layers' own canoa.cfg. `home` is where the accounts' credentials rest and `stores` the Store, when the host has one.
pub(super) fn backends_of(
    layers: &Layers,
    home: &Path,
    stores: Option<&Stores>,
) -> Vec<Arc<dyn Backend>> {
    backends_from(layers, &VoiceReach::new(layers, home, stores))
}

/// As [`backends_of`], over a `reach` made by the caller.
pub(crate) fn backends_from(layers: &Layers, reach: &VoiceReach) -> Vec<Arc<dyn Backend>> {
    let file = &layers.own;
    let base = file
        .parent()
        .map_or_else(|| PathBuf::from("."), Path::to_path_buf);
    let mut made: Vec<Arc<dyn Backend>> = Vec::new();
    for (name, table) in tables_of(file, "speech") {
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
    let mut voices = tables_of(file, "say");
    if !voices.iter().any(|(name, _)| name == SYSTEM) && cfg!(any(windows, unix)) {
        let mut table = serde_json::Map::new();
        table.insert(
            "provider".to_owned(),
            Value::String("speech_say_system".to_owned()),
        );
        voices.push((SYSTEM.to_owned(), Value::Object(table)));
    }
    for (name, table) in reach.account_voices() {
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
        let dir = std::env::temp_dir().join(format!("canoa-voices-json-{}", std::process::id()));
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
}
