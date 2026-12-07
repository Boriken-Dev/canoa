//! The speech providers the person set up in canoa.cfg (`[speech.NAME]` turns recordings into text, `[say.NAME]` reads text aloud),
//! and the operating system's voice, as backends of `transcribe` and `speak`: `speech:NAME` and `say:NAME`.
//!
//! A table that names an account or a Store service is not offered yet: the keys and the installed programs behind those are read by
//! the Voice settings' own methods. A provider is built when a request needs it, so listing the backends starts nothing.

use alloc::sync::Arc;
use std::path::{Path, PathBuf};

use canoa::sdk::{SpeakReply, SpeakRequest, TranscribeReply, TranscribeRequest};
use serde_json::Value;

use super::Backend;
use super::voice::{ProviderSpeaker, ProviderTranscriber, Speaker, Transcriber, VoiceBackend};
use crate::config::Layers;

/// The provider the operating system's voice is, which a host with no `[say.system]` table of its own still has.
const SYSTEM: &str = "system";

/// A `[speech.NAME]` table, built for each recording.
struct RecognizerTable {
    base: PathBuf,
    table: Value,
}

impl Transcriber for RecognizerTable {
    fn transcribe(&self, request: &TranscribeRequest) -> Result<TranscribeReply, String> {
        let (provider, code) = crate::control::plain_recognizer(&self.base, &self.table)?;
        ProviderTranscriber::new(provider, code).transcribe(request)
    }
}

/// A `[say.NAME]` table, built for each text.
struct VoiceTable {
    base: PathBuf,
    table: Value,
}

impl Speaker for VoiceTable {
    fn speak(&self, request: &SpeakRequest) -> Result<SpeakReply, String> {
        let (provider, code) = crate::control::plain_voice(&self.base, &self.table)?;
        ProviderSpeaker::new(provider, code).speak(request)
    }
}

/// The tables of `section` in the person's canoa.cfg, by name.
fn tables_of(file: &Path, section: &str) -> Vec<(String, Value)> {
    let Ok(text) = std::fs::read_to_string(file) else {
        return Vec::new();
    };
    let Ok(document) = text.parse::<toml::Table>() else {
        return Vec::new();
    };
    let Some(toml::Value::Table(found)) = document.get(section) else {
        return Vec::new();
    };
    found
        .iter()
        .filter(|(name, _)| {
            !name.is_empty()
                && name.len() <= 40
                && name
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
        })
        .filter_map(|(name, table)| Some((name.clone(), serde_json::to_value(table).ok()?)))
        .filter(|(_, table)| table.is_object())
        .collect()
}

fn title_of(name: &str, table: &Value) -> String {
    table
        .get("title")
        .and_then(Value::as_str)
        .map_or_else(|| name.to_owned(), str::to_owned)
}

/// The backends the person's speech tables make, and the operating system's voice, from the layers' own canoa.cfg.
pub(super) fn backends_of(layers: &Layers) -> Vec<Arc<dyn Backend>> {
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
            })),
        ));
    }
    made
}
