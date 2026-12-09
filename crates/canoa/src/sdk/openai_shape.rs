//! The OpenAI-shaped client: chat completions, embeddings, rerank and the model list as an OpenAI-compatible server answers them,
//! and the `server` provider that offers it for any address the person names.
//!
//! A vendor whose service speaks this shape (OpenAI's own) builds [`OpenAiShaped`] with its own [`Dialect`] and model rule; the
//! `server` provider builds it with the capabilities the person says the server has.

use crate::reach::HostReach;
use alloc::string::{String, ToString as _};
use alloc::vec::Vec;
use std::sync::{Mutex, PoisonError};

use coqui_acp_api::guatiao::library::{Object, ProviderError};
use coqui_acp_api::guatiao::{FromValue, Provider, Schema, ToValue};
use coqui_acp_api::{CapabilitiesSource, ModelInfo, ModelListing};
use guatiao_intake::Form;
use serde_json::{Value, json};

use super::{
    Audio, AudioStream, Capability, ChatReply, ChatRequest, EmbedReply, EmbedRequest, HttpReply,
    HttpRequest, LentBody, LentHttp, Multipart, OpenRequest, Ranked, RerankReply, RerankRequest,
    SIGNED_OUT_PREFIX, Sdk, SdkInfo, SdkProvider, SpeakChunk, SpeakReply, SpeakRequest,
    TranscribeReply, TranscribeRequest, capability,
};

/// The body of `POST /audio/speech`.
#[derive(serde::Serialize)]
struct SpeechBody<'a> {
    model: &'a str,
    input: &'a str,
    response_format: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    voice: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    speed: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    instructions: Option<&'a str>,
}

/// The samples a second of the audio `/audio/speech` answers with `response_format` `pcm`.
const SPEECH_RATE: u32 = 24_000;

/// The file a recording is sent as: its name, its content type and its bytes. Raw samples are wrapped as a WAV file.
fn recording(audio: &Audio) -> Result<(&'static str, &'static str, Vec<u8>), ProviderError> {
    let data = &audio.data.0;
    Ok(match audio.encoding.as_str() {
        "pcm_s16le" => {
            let length = u32::try_from(data.len())
                .map_err(|_| crate::status::bad_value("the recording is too long"))?;
            let channels = u16::from(audio.channels.max(1));
            let block = channels * 2;
            let mut wav = Vec::with_capacity(data.len() + 44);
            wav.extend_from_slice(b"RIFF");
            wav.extend_from_slice(&length.saturating_add(36).to_le_bytes());
            wav.extend_from_slice(b"WAVEfmt ");
            wav.extend_from_slice(&16_u32.to_le_bytes());
            wav.extend_from_slice(&1_u16.to_le_bytes());
            wav.extend_from_slice(&channels.to_le_bytes());
            wav.extend_from_slice(&audio.rate.to_le_bytes());
            wav.extend_from_slice(&audio.rate.saturating_mul(u32::from(block)).to_le_bytes());
            wav.extend_from_slice(&block.to_le_bytes());
            wav.extend_from_slice(&16_u16.to_le_bytes());
            wav.extend_from_slice(b"data");
            wav.extend_from_slice(&length.to_le_bytes());
            wav.extend_from_slice(data);
            ("audio.wav", "audio/wav", wav)
        }
        "wav" => ("audio.wav", "audio/wav", data.clone()),
        "mp3" => ("audio.mp3", "audio/mpeg", data.clone()),
        "flac" => ("audio.flac", "audio/flac", data.clone()),
        "opus" | "ogg" => ("audio.ogg", "audio/ogg", data.clone()),
        "webm" => ("audio.webm", "audio/webm", data.clone()),
        "m4a" => ("audio.m4a", "audio/mp4", data.clone()),
        other => {
            return Err(crate::status::unsupported(alloc::format!(
                "the encoding {other:?} is not one the service takes"
            )));
        }
    })
}

/// A boundary that no byte of `data` spells: the text of the form never holds it either.
fn boundary(data: &[u8]) -> String {
    let mut count = 0_u32;
    loop {
        let boundary = alloc::format!("canoa-boundary-{count:08x}");
        if !data
            .windows(boundary.len())
            .any(|window| window == boundary.as_bytes())
        {
            return boundary;
        }
        count += 1;
    }
}

/// The id of the `server` provider, which an offer of the person's own is made of (`[sdk.NAME] provider = "server"`).
pub const SERVER_ID: &str = "server";

/// How a service words the parts of the shape that vary.
#[derive(Debug, Clone, Copy)]
pub struct Dialect {
    /// The request key that caps the answer's tokens (`max_tokens`, or `max_completion_tokens` where the older one is refused).
    pub max_tokens_key: &'static str,
    /// Whether a model takes no temperature other than the default, so none is sent for it.
    pub fixed_temperature: fn(&str) -> bool,
}

impl Dialect {
    /// The widest-read dialect: `max_tokens` and a temperature for every model.
    #[must_use]
    pub const fn plain() -> Self {
        Self {
            max_tokens_key: "max_tokens",
            fixed_temperature: |_| false,
        }
    }
}

/// An OpenAI-shaped client over a lent address.
pub struct OpenAiShaped {
    http: Object<dyn LentHttp>,
    prefix: &'static str,
    dialect: Dialect,
    rule: Option<fn(ModelInfo) -> ModelInfo>,
    declared: Vec<String>,
    styles: &'static [&'static str],
}

impl core::fmt::Debug for OpenAiShaped {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter
            .debug_struct("OpenAiShaped")
            .field("prefix", &self.prefix)
            .field("declared", &self.declared)
            .finish_non_exhaustive()
    }
}

impl OpenAiShaped {
    /// A client over `http`, bound to `address`: paths start with `/v1` unless the address already ends with it.
    #[must_use]
    pub fn new(http: Object<dyn LentHttp>, address: &str) -> Self {
        let prefix = if address.trim_end_matches('/').ends_with("/v1") {
            ""
        } else {
            "/v1"
        };
        Self {
            http,
            prefix,
            dialect: Dialect::plain(),
            rule: None,
            declared: Vec::new(),
            styles: &[],
        }
    }

    /// The same client where a speech style is one of `styles` (`name=instruction`); with none, a style is sent as the instruction.
    #[must_use]
    pub fn styles(mut self, styles: &'static [&'static str]) -> Self {
        self.styles = styles;
        self
    }

    /// The same client in `dialect`.
    #[must_use]
    pub fn dialect(mut self, dialect: Dialect) -> Self {
        self.dialect = dialect;
        self
    }

    /// The same client where each listed model is passed through `rule`, which says what the service's list does not.
    #[must_use]
    pub fn rule(mut self, rule: fn(ModelInfo) -> ModelInfo) -> Self {
        self.rule = Some(rule);
        self
    }

    /// The same client where each listed model is said to have `capabilities`, because the person said so.
    #[must_use]
    pub fn declared(mut self, capabilities: Vec<String>) -> Self {
        self.declared = capabilities;
        self
    }

    /// The answer of `request` when its status is a success, and the error that says why otherwise.
    fn answer(&self, request: HttpRequest) -> Result<HttpReply, ProviderError> {
        let path = request.path.clone();
        let reply: HttpReply = self.http.request(request)?;
        if !(200..300).contains(&reply.status) {
            let said: String = reply.text().chars().take(200).collect();
            return Err(refused(&path, reply.status, &said));
        }
        Ok(reply)
    }

    /// The `POST /audio/speech` that asks for the sound of `request` as raw samples.
    fn speech(&self, request: SpeakRequest) -> Result<HttpRequest, ProviderError> {
        let model = request
            .model
            .filter(|model| !model.is_empty())
            .ok_or_else(|| crate::status::bad_value("a speech request names its model"))?;
        let instructions = request
            .style
            .as_deref()
            .filter(|style| !style.is_empty())
            .map(|style| self.instructions(style))
            .transpose()?;
        let body = SpeechBody {
            model: &model,
            input: &request.text,
            response_format: "pcm",
            voice: request.voice.as_deref().filter(|voice| !voice.is_empty()),
            speed: request.speed.map(|speed| speed.clamp(0.25, 4.0)),
            instructions: instructions.as_deref(),
        };
        let body = serde_json::to_string(&body).map_err(|error| bad(error.to_string()))?;
        Ok(HttpRequest::post_json(self.path("/audio/speech"), body))
    }

    fn call(&self, request: HttpRequest) -> Result<Value, ProviderError> {
        let path = request.path.clone();
        let reply = self.answer(request)?;
        serde_json::from_slice(&reply.body.0).map_err(|error| {
            crate::status::internal(alloc::format!("{path}: the answer is not JSON: {error}"))
        })
    }

    /// The instruction a style asks of the voice: the table's, or the word itself when the client has no table.
    fn instructions(&self, style: &str) -> Result<String, ProviderError> {
        if self.styles.is_empty() {
            return Ok(style.to_owned());
        }
        self.styles
            .iter()
            .find_map(|entry| {
                entry
                    .split_once('=')
                    .filter(|(name, _)| *name == style)
                    .map(|(_, text)| text.to_owned())
            })
            .ok_or_else(|| crate::status::bad_value(alloc::format!("no style {style:?}")))
    }

    fn path(&self, tail: &str) -> String {
        alloc::format!("{}{tail}", self.prefix)
    }
}

fn bad(why: impl AsRef<str>) -> ProviderError {
    crate::status::internal(why)
}

/// The most bytes of a refused answer read to say why.
const ERROR_BYTES: usize = 1024;

/// The error of an answer whose status is not a success: a key the service refused says to sign in again.
fn refused(path: &str, status: u16, said: &str) -> ProviderError {
    let why = alloc::format!("{path} answered {status}: {said}");
    if matches!(status, 401 | 403) {
        crate::status::internal(alloc::format!("{SIGNED_OUT_PREFIX}{why}"))
    } else {
        crate::status::internal(why)
    }
}

/// Where a [`PcmStream`] is: the byte that began a sample whose second byte has not come, and whether any sound went out.
#[derive(Default)]
struct PcmState {
    half: Option<u8>,
    sounded: bool,
    over: bool,
}

/// The raw samples of `/audio/speech` as they arrive, cut into chunks of whole 16-bit samples.
struct PcmStream {
    body: Object<dyn LentBody>,
    state: Mutex<PcmState>,
}

impl AudioStream for PcmStream {
    fn next(&self) -> Result<SpeakChunk, ProviderError> {
        let held = || self.state.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            if held().over {
                return Ok(SpeakChunk::end());
            }
            // The wait for the next bytes holds nothing, so a `stop` is never kept waiting behind it.
            let received = self.body.next()?.data;
            let mut state = held();
            let Some(data) = received else {
                state.over = true;
                if state.sounded {
                    return Ok(SpeakChunk::end());
                }
                return Err(bad("the answer holds no audio"));
            };
            let mut samples = Vec::with_capacity(data.0.len() + 1);
            samples.extend(state.half.take());
            samples.extend_from_slice(&data.0);
            if samples.len() % 2 == 1 {
                state.half = samples.pop();
            }
            if samples.is_empty() {
                continue;
            }
            state.sounded = true;
            return Ok(SpeakChunk::of(Audio::new(
                "pcm_s16le",
                SPEECH_RATE,
                1,
                samples,
            )));
        }
    }

    fn stop(&self) -> Result<(), ProviderError> {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .over = true;
        self.body.stop()
    }
}

impl Sdk for OpenAiShaped {
    fn models(&self) -> Result<ModelListing, ProviderError> {
        let value = self.call(HttpRequest::get(self.path("/models")))?;
        let data = value
            .get("data")
            .and_then(Value::as_array)
            .ok_or_else(|| bad("the model list has no `data` list"))?;
        let mut models = Vec::new();
        for item in data {
            let Some(id) = item.get("id").and_then(Value::as_str) else {
                continue;
            };
            let mut model = ModelInfo::new(id);
            if !self.declared.is_empty() {
                model = model.with_capabilities(
                    self.declared.iter().map(String::as_str),
                    CapabilitiesSource::Declared,
                );
            }
            models.push(match self.rule {
                Some(rule) => rule(model),
                None => model,
            });
        }
        Ok(ModelListing::of(models))
    }

    fn chat(&self, request: ChatRequest) -> Result<ChatReply, ProviderError> {
        let mut messages = Vec::new();
        if let Some(system) = &request.system {
            messages.push(json!({"role": "system", "content": system}));
        }
        for message in &request.messages {
            messages.push(json!({"role": message.role, "content": message.content}));
        }
        let mut body = json!({"model": request.model, "messages": messages, "stream": false});
        if let Some(tokens) = request.max_tokens {
            body[self.dialect.max_tokens_key] = json!(tokens);
        }
        if let Some(temperature) = request.temperature
            && !(self.dialect.fixed_temperature)(&request.model)
        {
            body["temperature"] = json!(temperature);
        }
        if request.json {
            body["response_format"] = json!({"type": "json_object"});
        }
        let value = self.call(HttpRequest::post_json(
            self.path("/chat/completions"),
            body.to_string(),
        ))?;
        let text = value
            .pointer("/choices/0/message/content")
            .and_then(Value::as_str)
            .ok_or_else(|| bad("the answer has no message"))?;
        let mut reply = ChatReply::new(text);
        reply.input_tokens = value
            .pointer("/usage/prompt_tokens")
            .and_then(Value::as_u64);
        reply.output_tokens = value
            .pointer("/usage/completion_tokens")
            .and_then(Value::as_u64);
        Ok(reply)
    }

    fn embed(&self, request: EmbedRequest) -> Result<EmbedReply, ProviderError> {
        let mut body = json!({"model": request.model, "input": request.inputs});
        if let Some(dimensions) = request.dimensions {
            body["dimensions"] = json!(dimensions);
        }
        let value = self.call(HttpRequest::post_json(
            self.path("/embeddings"),
            body.to_string(),
        ))?;
        let vectors = vectors_of(&value, request.inputs.len())?;
        let mut reply = EmbedReply::new(vectors);
        reply.input_tokens = value
            .pointer("/usage/prompt_tokens")
            .and_then(Value::as_u64);
        Ok(reply)
    }

    fn transcribe(&self, request: TranscribeRequest) -> Result<TranscribeReply, ProviderError> {
        let model = request
            .model
            .filter(|model| !model.is_empty())
            .ok_or_else(|| crate::status::bad_value("a transcription names its model"))?;
        let (file_name, content_type, data) = recording(&request.audio)?;
        let mut form = Multipart::new(boundary(&data))
            .text("model", &model)
            .text("response_format", "json");
        if let Some(language) = request.language.as_deref().filter(|tag| !tag.is_empty()) {
            // The call names a language by its primary subtag.
            form = form.text(
                "language",
                language.split(['-', '_']).next().unwrap_or(language),
            );
        }
        if !request.vocabulary.is_empty() {
            form = form.text("prompt", &request.vocabulary.join(", "));
        }
        let form = form.file("file", file_name, content_type, &data);
        let value = self.call(HttpRequest::post_multipart(
            self.path("/audio/transcriptions"),
            form,
        ))?;
        let text = value
            .get("text")
            .and_then(Value::as_str)
            .ok_or_else(|| bad("the answer has no text"))?;
        let mut reply = TranscribeReply::new(text.trim());
        reply.language = value
            .get("language")
            .and_then(Value::as_str)
            .map(ToString::to_string);
        reply.duration_ms = value
            .get("duration")
            .and_then(Value::as_f64)
            .filter(|seconds| *seconds >= 0.0)
            .map(|seconds| {
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let millis = (seconds * 1000.0).round() as u64;
                millis
            });
        Ok(reply)
    }

    fn speak(&self, request: SpeakRequest) -> Result<SpeakReply, ProviderError> {
        let reply = self.answer(self.speech(request)?)?;
        if reply.body.0.is_empty() {
            return Err(bad("the answer holds no audio"));
        }
        Ok(SpeakReply::new(Audio::new(
            "pcm_s16le",
            SPEECH_RATE,
            1,
            reply.body.0,
        )))
    }

    fn speak_stream(
        &self,
        request: SpeakRequest,
    ) -> Result<Object<dyn AudioStream>, ProviderError> {
        let path = self.path("/audio/speech");
        let body = self.http.stream(self.speech(request)?)?;
        let head = body.head()?;
        if !(200..300).contains(&head.status) {
            // The words of a refusal are short; what follows them is not read.
            let mut said = Vec::new();
            while said.len() < ERROR_BYTES {
                let Some(data) = body.next().ok().and_then(|chunk| chunk.data) else {
                    break;
                };
                said.extend_from_slice(&data.0);
            }
            let _ = body.stop();
            let said: String = String::from_utf8_lossy(&said).chars().take(200).collect();
            return Err(refused(&path, head.status, &said));
        }
        Ok(PcmStream {
            body,
            state: Mutex::new(PcmState::default()),
        }
        .into_object())
    }

    fn rerank(&self, request: RerankRequest) -> Result<RerankReply, ProviderError> {
        let mut body = json!({
            "model": request.model,
            "query": request.query,
            "documents": request.passages,
        });
        if let Some(top) = request.top {
            body["top_n"] = json!(top);
        }
        let value = self.call(HttpRequest::post_json(
            self.path("/rerank"),
            body.to_string(),
        ))?;
        ranked_of(&value, request.passages.len())
    }
}

/// The vectors an embeddings answer holds, ordered by their `index`.
fn vectors_of(value: &Value, expected: usize) -> Result<Vec<Vec<f32>>, ProviderError> {
    let data = value
        .get("data")
        .and_then(Value::as_array)
        .ok_or_else(|| bad("the answer has no `data` list"))?;
    if data.len() != expected {
        return Err(bad(alloc::format!(
            "{} vectors for {expected} inputs",
            data.len()
        )));
    }
    let mut slots: Vec<Option<Vec<f32>>> = alloc::vec![None; expected];
    for (position, item) in data.iter().enumerate() {
        let index = item
            .get("index")
            .and_then(Value::as_u64)
            .map_or(position, |index| {
                usize::try_from(index).unwrap_or(usize::MAX)
            });
        let vector = item
            .get("embedding")
            .and_then(Value::as_array)
            .ok_or_else(|| bad("an item has no `embedding` list"))?
            .iter()
            .map(|number| {
                #[allow(clippy::cast_possible_truncation)]
                number.as_f64().map(|number| number as f32)
            })
            .collect::<Option<Vec<f32>>>()
            .ok_or_else(|| bad("an embedding holds a value that is not a number"))?;
        let slot = slots
            .get_mut(index)
            .ok_or_else(|| bad(alloc::format!("an item's index {index} is out of range")))?;
        if slot.replace(vector).is_some() {
            return Err(bad(alloc::format!("two items have index {index}")));
        }
    }
    Ok(slots.into_iter().flatten().collect())
}

/// The order a rerank answer gives: a list of `{index, relevance_score}` under `results` or `data`, best first.
fn ranked_of(value: &Value, count: usize) -> Result<RerankReply, ProviderError> {
    let list = value
        .as_array()
        .or_else(|| {
            ["results", "data", "ranking", "rankings"]
                .iter()
                .find_map(|key| value.get(key).and_then(Value::as_array))
        })
        .ok_or_else(|| bad("the answer has no list of results"))?;
    let mut scored: Vec<Ranked> = Vec::new();
    for (position, item) in list.iter().enumerate() {
        let index = item
            .get("index")
            .and_then(Value::as_u64)
            .and_then(|index| u32::try_from(index).ok())
            .or_else(|| u32::try_from(position).ok())
            .ok_or_else(|| bad("a result has no index"))?;
        if usize::try_from(index).unwrap_or(usize::MAX) >= count {
            return Err(bad(alloc::format!(
                "a result's index {index} is out of range"
            )));
        }
        let score = ["relevance_score", "score", "relevance"]
            .iter()
            .find_map(|key| item.get(key).and_then(Value::as_f64))
            .or_else(|| item.as_f64())
            .ok_or_else(|| bad("a result has no score"))?;
        scored.push(Ranked::new(index, score));
    }
    scored.sort_by(|a, b| b.score.total_cmp(&a.score));
    Ok(RerankReply::new(scored))
}

/// What the person says of a server by address: the operations it has. The address and the key variable are the host's.
#[derive(ToValue, FromValue, Schema, Form, Debug, Clone, Default, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub struct ServerSettings {
    /// The operations the server has, from `chat`, `embed`, `rerank`, `speech_to_text` and `text_to_speech`.
    #[schema(title = "What the server does")]
    #[map(default)]
    pub capabilities: Vec<String>,
}

/// Any server by address that speaks the OpenAI shape.
#[derive(Default, Debug, Clone, Copy, Provider)]
#[provider(SdkProvider, id = "server", crate = ::coqui_acp_api::guatiao)]
pub struct Server;

impl SdkProvider for Server {
    fn describe(&self) -> Result<SdkInfo, ProviderError> {
        let mut info = SdkInfo::new(SERVER_ID, "A server by address").taking::<ServerSettings>()?;
        info.summary = "Any server that speaks the OpenAI API, at an address you give.".to_owned();
        info.location =
            "The text goes to the address you gave, and whoever runs it sees it.".to_owned();
        info.capabilities = alloc::vec![
            Capability::new(capability::CHAT),
            Capability::new(capability::EMBED),
            Capability::new(capability::RERANK),
            Capability::new(capability::SPEECH_TO_TEXT),
            Capability::new(capability::TEXT_TO_SPEECH).streaming(),
        ];
        Ok(info)
    }

    fn open(
        &self,
        request: OpenRequest,
        http: Object<dyn LentHttp>,
        _reach: &dyn HostReach,
    ) -> Result<Object<dyn Sdk>, ProviderError> {
        let settings: ServerSettings =
            crate::settings::read(&request.settings).map_err(crate::status::bad_value)?;
        Ok(OpenAiShaped::new(http, &request.address)
            .declared(settings.capabilities)
            .into_object())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vectors_come_back_in_the_order_of_their_index_and_are_checked() {
        let value: Value = serde_json::from_str(
            r#"{"data":[{"index":1,"embedding":[3,4]},{"index":0,"embedding":[1,2]}]}"#,
        )
        .unwrap();
        assert_eq!(
            vectors_of(&value, 2).unwrap(),
            vec![vec![1.0, 2.0], vec![3.0, 4.0]]
        );
        assert!(vectors_of(&value, 3).is_err());
        assert!(vectors_of(&json!({}), 1).is_err());
    }

    #[test]
    fn a_rerank_answer_is_read_under_the_usual_names_best_first() {
        let value = json!({"results": [
            {"index": 0, "relevance_score": 0.1}, {"index": 2, "relevance_score": 0.9}]});
        let reply = ranked_of(&value, 3).unwrap();
        assert_eq!(reply.results[0].index, 2);
        assert!(
            ranked_of(&value, 2).is_err(),
            "an index out of range is refused"
        );
        assert!(ranked_of(&json!({"x": 1}), 1).is_err());
    }
}
