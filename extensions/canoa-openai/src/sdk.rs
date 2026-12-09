//! OpenAI's `sdk_provider`: chat, embeddings, transcription and speech for the accounts that hold an OpenAI API key, and what each model can do.
//!
//! OpenAI's `GET /v1/models` lists an id, a date and an owner and nothing about what a model does, so this crate declares it: a rule
//! by model id says the capabilities and limits. The listing says which models the key may use; the rule says what each can do. An
//! id the rule does not match reports no capabilities, which a consumer lists apart and still accepts typed.

use canoa::reach::HostReach;
use canoa::sdk::{
    Capability, Dialect, LentHttp, OpenAiShaped, OpenRequest, Sdk, SdkInfo, SdkProvider, capability,
};
use coqui_acp_api::guatiao::Provider;
use coqui_acp_api::guatiao::library::{Object, ProviderError};
use coqui_acp_api::{CapabilitiesSource, ModelInfo, ModelLimits, standard};

use crate::{ADDRESS, CREDENTIAL, SERVICE, STYLES};

/// Whether a model takes no temperature other than its default: the reasoning families.
fn fixed_temperature(model: &str) -> bool {
    model.starts_with("gpt-5")
        || model.starts_with("o1")
        || model.starts_with("o3")
        || model.starts_with("o4")
}

/// What a model of this id can do, from OpenAI's documentation. A change in OpenAI's catalog is a release of this crate.
#[must_use]
pub fn rule(model: ModelInfo) -> ModelInfo {
    let id = model.id.clone();
    let declared = CapabilitiesSource::Declared;
    if id.starts_with("text-embedding-") {
        let third = id.starts_with("text-embedding-3-");
        let dimensions = if id == "text-embedding-3-large" {
            3072
        } else {
            1536
        };
        return model
            .with_capabilities([capability::EMBED], declared)
            .with_limits(ModelLimits::new().embedding(dimensions, third, Some(8191)));
    }
    if transcribes(&id) {
        return model.with_capabilities([capability::SPEECH_TO_TEXT, "audio_input"], declared);
    }
    if id.starts_with("tts-") || id.contains("-tts") {
        // Which voices a model takes is prose in OpenAI's documentation, so none is declared: the service answers a pair it refuses.
        // The same prose says `instructions` do not work with the `tts-` models.
        let styled = !id.starts_with("tts-");
        let styles: Vec<&str> = if styled {
            STYLES
                .iter()
                .filter_map(|style| style.split('=').next())
                .collect()
        } else {
            Vec::new()
        };
        return model
            .with_capabilities([capability::TEXT_TO_SPEECH, "audio_output"], declared)
            .with_limits(ModelLimits::new().speaking(Vec::<&str>::new(), styles));
    }
    if id.contains("realtime") || id.contains("-audio-") {
        return model.with_capabilities(["audio_input", "audio_output"], declared);
    }
    if id.starts_with("gpt-") || id.starts_with("chatgpt-") || is_o_series(&id) {
        let mut can = vec![capability::CHAT, "tool_use", "structured_output"];
        if fixed_temperature(&id) {
            can.push("reasoning");
        }
        if id.starts_with("gpt-4o") || id.starts_with("gpt-4.1") || id.starts_with("gpt-5") {
            can.push("image_input");
        }
        return model.with_capabilities(can, declared);
    }
    model
}

/// Whether the id names a model that turns audio into text.
pub(crate) fn transcribes(id: &str) -> bool {
    id.contains("transcribe") || id.starts_with("whisper-")
}

fn is_o_series(id: &str) -> bool {
    let mut chars = id.chars();
    chars.next() == Some('o') && chars.next().is_some_and(|digit| digit.is_ascii_digit())
}

/// OpenAI's chat, embeddings, transcription and speech, for the accounts that hold an API key.
#[derive(Default, Debug, Clone, Copy, Provider)]
#[provider(SdkProvider, id = "openai_sdk", crate = ::coqui_acp_api::guatiao)]
pub struct OpenAiSdk;

impl SdkProvider for OpenAiSdk {
    fn describe(&self) -> Result<SdkInfo, ProviderError> {
        let mut info = SdkInfo::new(SERVICE, "OpenAI");
        info.summary = "Chat, embeddings, transcription and speech by OpenAI's API.".to_owned();
        info.location = "The text and audio go over the internet to the address of the account (api.openai.com for an OpenAI key) with your key, and the service's terms say what it does with it.".to_owned();
        info.standards = vec![standard::OPENAI_API.to_owned()];
        info.credential = CREDENTIAL.to_owned();
        info.capabilities = vec![
            Capability::new(capability::CHAT),
            Capability::new(capability::EMBED),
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
        let own = request.address.trim_end_matches('/') == ADDRESS;
        let mut client = OpenAiShaped::new(http, &request.address).styles(&STYLES);
        if own {
            // OpenAI's own service words its token cap and its fixed-temperature models; a gateway that speaks the shape takes the plain one.
            client = client.dialect(Dialect {
                max_tokens_key: "max_completion_tokens",
                fixed_temperature,
            });
        }
        Ok(client.rule(rule).into_object())
    }
}

#[cfg(test)]
mod tests {
    use canoa::sdk::contract::{self, Fixtures};
    use canoa::sdk::testing::{Recorded, Route};
    use canoa::sdk::{Audio, ChatRequest, SpeakRequest, TranscribeRequest, models_for};

    use super::*;

    const MODELS: &str = include_str!("../tests/fixtures/models.json");
    const CHAT: &str = include_str!("../tests/fixtures/chat.json");
    const EMBEDDINGS: &str = include_str!("../tests/fixtures/embeddings.json");

    fn routes() -> Vec<Route> {
        vec![
            Route::new("GET", "/models", 200, MODELS),
            Route::new("POST", "/chat/completions", 200, CHAT),
            Route::new("POST", "/embeddings", 200, EMBEDDINGS),
            Route::new(
                "POST",
                "/audio/transcriptions",
                200,
                "{\"text\":\" hello \",\"language\":\"en\",\"duration\":1.5}",
            ),
            Route::new("POST", "/audio/speech", 200, vec![0_u8, 159, 255, 1]),
        ]
    }

    #[test]
    fn a_transcription_is_a_multipart_form_with_the_model_and_the_recording_as_a_wav_file() {
        let (http, asked) = Recorded::new(routes());
        let sdk = OpenAiSdk
            .open(
                OpenRequest::new(ADDRESS, "{}"),
                http.into_object(),
                &canoa::reach::NoReach,
            )
            .expect("opens");
        let mut request = TranscribeRequest::new(Audio::pcm(16_000, vec![1, 2, 3, 4]));
        request.model = Some("gpt-4o-transcribe".to_owned());
        request.language = Some("es-PR".to_owned());
        request.vocabulary = vec!["Canoa".to_owned(), "Boriken".to_owned()];
        let reply = sdk.transcribe(request).expect("transcribed");
        assert_eq!(reply.text, "hello");
        assert_eq!(reply.language.as_deref(), Some("en"));
        assert_eq!(reply.duration_ms, Some(1500));
        let sent = &asked.requests()[0];
        assert_eq!(sent.path, "/audio/transcriptions");
        let content_type = &sent.headers[0].value;
        let boundary = content_type
            .strip_prefix("multipart/form-data; boundary=")
            .expect("a multipart form");
        let body = sent.body.clone().expect("a body").0;
        let text = String::from_utf8_lossy(&body);
        for part in [
            "name=\"model\"\r\n\r\ngpt-4o-transcribe\r\n",
            "name=\"language\"\r\n\r\nes\r\n",
            "name=\"prompt\"\r\n\r\nCanoa, Boriken\r\n",
            "name=\"file\"; filename=\"audio.wav\"\r\nContent-Type: audio/wav\r\n\r\nRIFF",
        ] {
            assert!(text.contains(part), "{part:?} in {text:?}");
        }
        assert!(text.ends_with(&format!("--{boundary}--\r\n")));
        let wav_end = body
            .windows(4)
            .position(|w| w == [1, 2, 3, 4])
            .expect("the samples");
        assert_eq!(&body[wav_end - 8..wav_end - 4], b"data");
    }

    #[test]
    fn speech_is_a_json_request_answered_with_the_bytes_of_the_sound() {
        let (http, asked) = Recorded::new(routes());
        let sdk = OpenAiSdk
            .open(
                OpenRequest::new(ADDRESS, "{}"),
                http.into_object(),
                &canoa::reach::NoReach,
            )
            .expect("opens");
        let mut request = SpeakRequest::new("hello");
        request.model = Some("gpt-4o-mini-tts".to_owned());
        request.voice = Some("marin".to_owned());
        request.style = Some("calm".to_owned());
        request.speed = Some(9.0);
        let reply = sdk.speak(request).expect("spoken");
        assert_eq!(
            reply.audio.data.0,
            [0, 159, 255, 1],
            "bytes that are not UTF-8"
        );
        assert_eq!(
            (reply.audio.encoding.as_str(), reply.audio.rate),
            ("pcm_s16le", 24_000)
        );
        let body: serde_json::Value =
            serde_json::from_slice(&asked.requests()[0].body.clone().expect("a body").0)
                .expect("JSON");
        assert_eq!(body["model"], "gpt-4o-mini-tts");
        assert_eq!(body["voice"], "marin");
        assert_eq!(body["response_format"], "pcm");
        assert_eq!(body["speed"], 4.0);
        assert!(
            body["instructions"]
                .as_str()
                .is_some_and(|text| text.contains("calmly"))
        );
        let mut unknown = SpeakRequest::new("hello");
        unknown.model = Some("tts-1".to_owned());
        unknown.style = Some("sarcastic".to_owned());
        assert!(
            sdk.speak(unknown).is_err(),
            "a style the provider does not list is refused"
        );
        assert!(
            sdk.speak(SpeakRequest::new("hello")).is_err(),
            "a model is needed"
        );
    }

    #[test]
    fn speech_streams_as_whole_samples_however_the_answer_is_cut() {
        let (http, asked) = Recorded::new(routes());
        let sdk = OpenAiSdk
            .open(
                OpenRequest::new(ADDRESS, "{}"),
                http.pieces(3).into_object(),
                &canoa::reach::NoReach,
            )
            .expect("opens");
        let mut request = SpeakRequest::new("hello");
        request.model = Some("gpt-4o-mini-tts".to_owned());
        request.voice = Some("marin".to_owned());
        let stream = sdk.speak_stream(request).expect("a stream");
        let mut heard = Vec::new();
        while let Some(audio) = stream.next().expect("a chunk").audio {
            assert_eq!(
                (audio.encoding.as_str(), audio.rate, audio.channels),
                ("pcm_s16le", 24_000, 1)
            );
            assert_eq!(audio.data.0.len() % 2, 0, "a chunk holds whole samples");
            heard.extend(audio.data.0);
        }
        assert_eq!(heard, [0, 159, 255, 1]);
        let body: serde_json::Value =
            serde_json::from_slice(&asked.requests()[0].body.clone().expect("a body").0)
                .expect("JSON");
        assert_eq!(body["response_format"], "pcm");
        assert_eq!(body["voice"], "marin");
        assert!(
            sdk.speak_stream(SpeakRequest::new("hello")).is_err(),
            "a model is needed"
        );
    }

    #[test]
    fn a_speech_stream_ends_when_stopped_and_a_refused_key_says_to_sign_in_again() {
        let (http, _) = Recorded::new(routes());
        let sdk = OpenAiSdk
            .open(
                OpenRequest::new(ADDRESS, "{}"),
                http.pieces(2).into_object(),
                &canoa::reach::NoReach,
            )
            .expect("opens");
        let mut request = SpeakRequest::new("hello");
        request.model = Some("tts-1".to_owned());
        let stream = sdk.speak_stream(request.clone()).expect("a stream");
        assert!(stream.next().expect("a chunk").audio.is_some());
        stream.stop().expect("stopped");
        assert!(stream.next().expect("the end").audio.is_none());

        let (http, _) = Recorded::new(vec![Route::new(
            "POST",
            "/audio/speech",
            401,
            "{\"error\":{\"message\":\"bad key\"}}",
        )]);
        let sdk = OpenAiSdk
            .open(
                OpenRequest::new(ADDRESS, "{}"),
                http.into_object(),
                &canoa::reach::NoReach,
            )
            .expect("opens");
        let error = sdk.speak_stream(request).expect_err("refused").to_string();
        assert!(error.contains(canoa::sdk::SIGNED_OUT_PREFIX), "{error}");
        assert!(error.contains("bad key"), "{error}");
    }

    #[test]
    fn the_provider_passes_the_contract_over_recorded_answers() {
        let fixtures = Fixtures {
            address: ADDRESS.to_owned(),
            settings: "{}".to_owned(),
            routes: routes(),
            model: "gpt-5-mini".to_owned(),
        };
        contract::run(&OpenAiSdk, &fixtures).expect("the contract");
    }

    #[test]
    fn the_listing_of_a_key_is_given_the_capabilities_the_rule_declares() {
        let (http, _) = Recorded::new(routes());
        let sdk = OpenAiSdk
            .open(
                OpenRequest::new(ADDRESS, "{}"),
                http.into_object(),
                &canoa::reach::NoReach,
            )
            .expect("opens");
        let models = sdk.models().expect("listed").models;
        let embed = models_for(&models, "embed");
        assert_eq!(
            embed
                .offered
                .iter()
                .map(|m| m.id.as_str())
                .collect::<Vec<_>>(),
            ["text-embedding-3-small", "text-embedding-3-large"]
        );
        let small = &embed.offered[0];
        let limits = small.limits.as_ref().expect("limits");
        assert_eq!(limits.dimensions, Some(1536));
        assert!(limits.dimensions_adjustable);
        let chat = models_for(&models, "chat");
        assert!(chat.offered.iter().any(|m| m.id == "gpt-5-mini"));
        assert!(
            !chat
                .offered
                .iter()
                .any(|m| m.id.contains("embedding") || m.id.contains("tts"))
        );
        assert_eq!(
            chat.unreported
                .iter()
                .map(|m| m.id.as_str())
                .collect::<Vec<_>>(),
            ["some-new-model"],
            "an id the rule does not know is kept apart, and still accepted when typed"
        );
        let stt = models_for(&models, "speech_to_text");
        assert_eq!(stt.offered.len(), 2);
        let tts = models_for(&models, "text_to_speech");
        let styled = tts
            .offered
            .iter()
            .find(|m| m.id == "gpt-4o-mini-tts")
            .expect("styled");
        let plain = tts.offered.iter().find(|m| m.id == "tts-1").expect("plain");
        assert_eq!(styled.limits.as_ref().expect("limits").styles.len(), 4);
        let dated = tts
            .offered
            .iter()
            .find(|m| m.id == "gpt-4o-mini-tts-2025-12-15")
            .expect("a dated snapshot is a speech model too");
        assert_eq!(dated.limits.as_ref().expect("limits").styles.len(), 4);
        assert!(plain.limits.as_ref().expect("limits").styles.is_empty());
        assert!(
            styled.limits.as_ref().expect("limits").voices.is_empty()
                && plain.limits.as_ref().expect("limits").voices.is_empty(),
            "no voice is declared per model"
        );
    }

    #[test]
    fn openais_own_service_is_asked_with_the_newer_token_cap_and_no_temperature_for_a_reasoning_model()
     {
        let (http, asked) = Recorded::new(routes());
        let sdk = OpenAiSdk
            .open(
                OpenRequest::new(ADDRESS, "{}"),
                http.into_object(),
                &canoa::reach::NoReach,
            )
            .expect("opens");
        let mut request = ChatRequest::ask("gpt-5-mini", "hi");
        request.max_tokens = Some(96);
        request.temperature = Some(0.0);
        sdk.chat(request).expect("answered");
        let body =
            String::from_utf8(asked.requests()[0].body.clone().expect("a body").0).expect("text");
        assert!(body.contains("\"max_completion_tokens\":96"), "{body}");
        assert!(!body.contains("temperature"), "{body}");

        let (http, asked) =
            Recorded::new(vec![Route::new("POST", "/v1/chat/completions", 200, CHAT)]);
        let sdk = OpenAiSdk
            .open(
                OpenRequest::new("http://127.0.0.1:4000", "{}"),
                http.into_object(),
                &canoa::reach::NoReach,
            )
            .expect("opens");
        let mut request = ChatRequest::ask("local", "hi");
        request.max_tokens = Some(96);
        request.temperature = Some(0.0);
        sdk.chat(request).expect("answered");
        let body =
            String::from_utf8(asked.requests()[0].body.clone().expect("a body").0).expect("text");
        assert!(
            body.contains("\"max_tokens\":96") && body.contains("temperature"),
            "{body}"
        );
    }

    #[test]
    fn a_refused_key_is_an_error_that_says_to_sign_in_again() {
        let (http, _) = Recorded::new(vec![Route::new("GET", "/models", 401, "{\"error\":{}}")]);
        let sdk = OpenAiSdk
            .open(
                OpenRequest::new(ADDRESS, "{}"),
                http.into_object(),
                &canoa::reach::NoReach,
            )
            .expect("opens");
        let error = sdk.models().expect_err("refused");
        assert!(
            format!("{error}").contains(canoa::sdk::SIGNED_OUT_PREFIX),
            "{error}"
        );
    }
}
