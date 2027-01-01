//! `assist/transcribe` and `assist/speak`: a whole recording to text and a whole text to sound, asked of the host's `assist` service,
//! so whichever backend the person chose for the operation (`[assist.transcribe]`, `[assist.speak]`: `use`, then `fallback`) serves it.
//! A backend is an `sdk_provider` on an account or at an address, an agent, or one of the speech providers the Voice settings set up.
//!
//! Audio crosses as base64. The live recording that shows partial text (`speech/open`, `push`, `finish`) and the voice that plays as it
//! is made (`speech/say`, `audio`) are their own methods and do not go through here.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "the control channel is std's"
)]

use std::time::Duration;

use batey_net::network::Network;
use canoa::sdk::{Audio, SpeakRequest, TranscribeRequest};
use coqui_acp_api::guatiao::FromValue;
use serde::Serialize;
use serde_json::Value;

use super::accounts::Accounts;
use super::assist_stream::Streams;
use super::params::{read, reply};
use super::{Caller, Grant, REFUSED, Stores, allow, bad};
use crate::assist::Assist;
use crate::config::DEFAULT_CHOICE;

type Outcome = Result<Value, (i32, String)>;

/// How long a backend has to turn a recording into text when the call names no time.
const TRANSCRIBE_SECONDS: u64 = 120;
/// How long a backend has to make the sound of a text when the call names no time.
const SPEAK_SECONDS: u64 = 60;

/// What `assist/transcribe` takes.
#[derive(FromValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct TranscribeParams {
    /// The recording, base64.
    audio: String,
    /// `pcm_s16le` when absent.
    encoding: Option<String>,
    /// Samples a second, 16000 when absent.
    rate: Option<u32>,
    /// Channels, 1 when absent.
    channels: Option<u8>,
    /// The language spoken, a BCP 47 tag.
    language: Option<String>,
    /// Words and names likely to be said.
    vocabulary: Option<Vec<String>>,
    /// The model, when the backend's own is not the one wanted.
    model: Option<String>,
    /// The backend, or `default` for what `[assist.transcribe]` says.
    #[map(rename = "use")]
    choice: Option<String>,
    /// How long the backend has.
    timeout_seconds: Option<u64>,
}

/// What `assist/speak` takes.
#[derive(FromValue, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct SpeakParams {
    /// What to say.
    text: String,
    /// The voice, as the backend names it.
    voice: Option<String>,
    /// The style, as the backend names it.
    style: Option<String>,
    /// Multiples of normal speed.
    speed: Option<f64>,
    /// The language of the text, a BCP 47 tag.
    language: Option<String>,
    /// The model, when the backend's own is not the one wanted.
    model: Option<String>,
    /// The backend, or `default` for what `[assist.speak]` says.
    #[map(rename = "use")]
    choice: Option<String>,
    /// How long the backend has.
    timeout_seconds: Option<u64>,
    /// Answer with a stream to read the sound from as it is made (`assist/audio`), not the whole sound.
    stream: Option<bool>,
}

/// `assist/speak` with `stream`.
#[derive(Debug, Serialize)]
struct Streaming {
    /// What `assist/audio` and `assist/stop` name.
    stream: String,
    /// The id of the backend that makes the sound.
    backend: String,
}

/// `assist/transcribe`.
#[derive(Debug, Serialize)]
struct Transcribed {
    text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    language: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    duration_ms: Option<u64>,
    /// The id of the backend that served it.
    backend: String,
}

/// `assist/speak`.
#[derive(Debug, Serialize)]
struct Spoken {
    /// The sound, base64.
    audio: String,
    encoding: String,
    rate: u32,
    channels: u8,
    /// The id of the backend that served it.
    backend: String,
}

/// `assist/transcribe` and `assist/speak`.
// typed-boundary: free-form a control method's parameters and answer are the JSON-RPC envelope, read into a struct on the first line
pub(super) fn call(
    accounts: Option<&Accounts>,
    live: Option<&std::sync::Arc<Assist>>,
    stores: Option<&Stores>,
    streams: &Streams,
    caller: &Caller,
    method: &str,
    params: &Value,
) -> Outcome {
    allow(caller, Grant::Voice)?;
    if matches!(method, "assist/audio" | "assist/stop") {
        return streams.call(caller, method, params);
    }
    let accounts =
        accounts.ok_or_else(|| (REFUSED, "this host does not manage accounts".to_owned()))?;
    let config = accounts.config()?;
    let from = Some((accounts.layers(), accounts.home_dir()));
    // canoa.cfg as it is now, which the Voice settings edit.
    let assist = match live {
        Some(live) => live.fresh(&config, from, stores),
        None => Assist::of(&config, from),
    };
    let network = canoa::network::current();
    let outcome = match method {
        "assist/transcribe" => transcribe(&assist, &network, params),
        "assist/speak" => speak(&assist, &network, streams, caller, params),
        _ => Err((super::NO_METHOD, "this host has no such method".to_owned())),
    };
    assist.close();
    outcome
}

// typed-boundary: free-form a control method's parameters and answer are the JSON-RPC envelope, read into a struct on the first line
pub(super) fn transcribe(
    assist: &Assist,
    network: &std::sync::Arc<Network>,
    params: &Value,
) -> Outcome {
    let asked: TranscribeParams = read("assist/transcribe", params)?;
    let data = data_encoding::BASE64
        .decode(asked.audio.as_bytes())
        .map_err(|_| bad("audio is base64"))?;
    let audio = Audio::new(
        asked.encoding.as_deref().unwrap_or("pcm_s16le"),
        asked.rate.unwrap_or(16_000),
        asked.channels.unwrap_or(1),
        data,
    );
    let mut request = TranscribeRequest::new(audio);
    request.model = asked.model;
    request.language = asked.language;
    request.vocabulary = asked.vocabulary.unwrap_or_default();
    let timeout = Duration::from_secs(asked.timeout_seconds.unwrap_or(TRANSCRIBE_SECONDS));
    let choice = asked.choice.as_deref().unwrap_or(DEFAULT_CHOICE);
    let done = assist
        .transcribe(network, choice, request, timeout)
        .map_err(|why| (REFUSED, why))?;
    Ok(reply(&Transcribed {
        text: done.value.text,
        language: done.value.language,
        duration_ms: done.value.duration_ms,
        backend: done.backend,
    }))
}

// typed-boundary: free-form a control method's parameters and answer are the JSON-RPC envelope, read into a struct on the first line
pub(super) fn speak(
    assist: &Assist,
    network: &std::sync::Arc<Network>,
    streams: &Streams,
    caller: &Caller,
    params: &Value,
) -> Outcome {
    let asked: SpeakParams = read("assist/speak", params)?;
    let mut request = SpeakRequest::new(asked.text);
    request.voice = asked.voice;
    request.style = asked.style;
    request.speed = asked.speed;
    request.language = asked.language;
    request.model = asked.model;
    let timeout = Duration::from_secs(asked.timeout_seconds.unwrap_or(SPEAK_SECONDS));
    let choice = asked.choice.as_deref().unwrap_or(DEFAULT_CHOICE);
    if asked.stream == Some(true) {
        let started = assist
            .speak_stream(network, choice, &request, timeout)
            .map_err(|why| (REFUSED, why))?;
        let stream = streams.open(caller, started.value)?;
        return Ok(reply(&Streaming {
            stream,
            backend: started.backend,
        }));
    }
    let done = assist
        .speak(network, choice, request, timeout)
        .map_err(|why| (REFUSED, why))?;
    let sound = done.value.audio;
    Ok(reply(&Spoken {
        audio: data_encoding::BASE64.encode(&sound.data.0),
        encoding: sound.encoding,
        rate: sound.rate,
        channels: sound.channels,
        backend: done.backend,
    }))
}
