//! Voice through `assist`: a stand-in `sdk_provider` that transcribes and speaks, the speech providers the host already has as
//! backends, and the person's `use` and `fallback` choosing between them.

use alloc::sync::Arc;
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use core::time::Duration;
use std::sync::Mutex;

use batey_net::network::Network;
use canoa::reach::HostReach;
use canoa::sdk::{
    Audio, AudioStream, Capability, LentHttp, OpenRequest, Sdk, SdkInfo, SdkProvider, SpeakChunk,
    SpeakReply, SpeakRequest, TranscribeReply, TranscribeRequest, capability, undeclared,
};
use canoa::speech::output::{
    OutputInfo, SayRequest, SpeechOutput, SpeechUtterance, VoiceList, VoiceQuery,
};
use canoa::speech::{
    AudioFormat, Heard, OpenRequest as ListenRequest, PCM_S16LE, SpeechInfo, SpeechProvider,
    SpeechSession, Transcript,
};
use coqui_acp_api::guatiao::Provider;
use coqui_acp_api::guatiao::library::{Object, ProviderError, Registry};
use coqui_acp_api::{ModelListing, ProcessSpawner};
use indexmap::IndexMap;

use super::sdk_backend::backends_of;
use super::voice::{ProviderSpeaker, ProviderTranscriber, Speaker, Transcriber, VoiceBackend};
use super::{Assist, Operation};
use crate::config::{AssistChoice, Config};

const LONG: Duration = Duration::from_secs(5);

/// The requests the stand-in `sdk_provider` was asked, so a test sees what crossed: the encoding, the rate, the bytes and the words.
static ASKED: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// A provider that is nothing but a client: it transcribes by counting bytes and speaks by turning each letter into a sample.
#[derive(Default, Debug, Clone, Copy, Provider)]
#[provider(SdkProvider, id = "voxel_sdk", crate = ::coqui_acp_api::guatiao)]
struct Voxel;

struct VoxelClient;

impl Sdk for VoxelClient {
    fn models(&self) -> Result<ModelListing, ProviderError> {
        Ok(ModelListing::of(Vec::new()))
    }

    fn chat(&self, _: canoa::sdk::ChatRequest) -> Result<canoa::sdk::ChatReply, ProviderError> {
        Err(undeclared("chat"))
    }

    fn embed(&self, _: canoa::sdk::EmbedRequest) -> Result<canoa::sdk::EmbedReply, ProviderError> {
        Err(undeclared("embed"))
    }

    fn rerank(
        &self,
        _: canoa::sdk::RerankRequest,
    ) -> Result<canoa::sdk::RerankReply, ProviderError> {
        Err(undeclared("rerank"))
    }

    fn transcribe(&self, request: TranscribeRequest) -> Result<TranscribeReply, ProviderError> {
        let audio = &request.audio;
        ASKED.lock().expect("lock").push(format!(
            "transcribe {} {} {} {:?} {:?}",
            audio.encoding,
            audio.rate,
            audio.data.0.len(),
            request.language,
            request.vocabulary
        ));
        Ok(TranscribeReply::new(format!(
            "heard {} bytes",
            audio.data.0.len()
        )))
    }

    fn speak(&self, request: SpeakRequest) -> Result<SpeakReply, ProviderError> {
        ASKED
            .lock()
            .expect("lock")
            .push(format!("speak {} {:?}", request.text, request.voice));
        Ok(SpeakReply::new(Audio::pcm(
            24_000,
            request.text.bytes().flat_map(|byte| [byte, 0]).collect(),
        )))
    }

    fn speak_stream(
        &self,
        request: SpeakRequest,
    ) -> Result<Object<dyn AudioStream>, ProviderError> {
        let mut rest: Vec<u8> = request.text.bytes().collect();
        rest.reverse();
        Ok(Letters {
            rest: Mutex::new(rest),
        }
        .into_object())
    }
}

/// A sound made one letter for each chunk, each made only when it is asked for.
struct Letters {
    rest: Mutex<Vec<u8>>,
}

impl AudioStream for Letters {
    fn next(&self) -> Result<SpeakChunk, ProviderError> {
        let Some(byte) = self.rest.lock().expect("lock").pop() else {
            return Ok(SpeakChunk::end());
        };
        ASKED
            .lock()
            .expect("lock")
            .push(format!("made {}", char::from(byte)));
        Ok(SpeakChunk::of(Audio::pcm(24_000, vec![byte, 0])))
    }

    fn stop(&self) -> Result<(), ProviderError> {
        self.rest.lock().expect("lock").clear();
        Ok(())
    }
}

impl SdkProvider for Voxel {
    fn describe(&self) -> Result<SdkInfo, ProviderError> {
        let mut info = SdkInfo::new("voxel", "Voxel");
        info.summary = "A stand-in that listens and speaks.".to_owned();
        info.location = "Nowhere: it answers in the test.".to_owned();
        info.capabilities = vec![
            Capability::new(capability::SPEECH_TO_TEXT),
            Capability::new(capability::TEXT_TO_SPEECH).streaming(),
        ];
        Ok(info)
    }

    fn open(
        &self,
        _request: OpenRequest,
        _http: Object<dyn LentHttp>,
        _reach: &dyn HostReach,
    ) -> Result<Object<dyn Sdk>, ProviderError> {
        Ok(VoxelClient.into_object())
    }
}

coqui_acp_api::guatiao::local_providers!(
    id = "canoa-standin-voxel",
    version = "0",
    providers = [Voxel]
);

fn registry() -> Arc<Registry> {
    let mut registry = Registry::new("canoa", "0");
    let loading = registry
        .register_local("voxel", library)
        .expect("registers");
    assert!(loading.loaded().is_some());
    Arc::new(registry)
}

fn network() -> Arc<Network> {
    canoa::network::current()
}

fn recording() -> TranscribeRequest {
    let mut request = TranscribeRequest::new(Audio::pcm(16_000, vec![1; 640]));
    request.language = Some("es".to_owned());
    request
}

/// A service over the backends of `canoa.cfg` text (the stand-in library's) and `extra`, with `[assist.*]` as the text says.
fn service(text: &str, extra: Vec<Arc<dyn super::Backend>>) -> Arc<Assist> {
    let config = Config::from_str_in(text, std::path::Path::new(".")).expect("a configuration");
    let mut backends = backends_of(&config, &[registry()], None);
    backends.extend(extra);
    Assist::new(
        backends,
        config.assist.operations.clone(),
        Duration::from_secs(60),
    )
}

const HEAR: &str = "[sdk.hear]\nprovider = \"voxel\"\naddress = \"http://127.0.0.1:1\"\n";

#[test]
fn an_sdk_provider_transcribes_and_speaks_through_assist() {
    let assist = service(HEAR, Vec::new());
    assert!(assist.can(Operation::Transcribe, "default"));
    assert!(assist.can(Operation::Speak, "default"));
    assert!(!assist.can(Operation::Embed, "default"));

    let done = assist
        .transcribe(&network(), "default", recording(), LONG)
        .expect("transcribed");
    assert_eq!(done.backend, "hear");
    assert_eq!(done.value.text, "heard 640 bytes");
    let mut said = SpeakRequest::new("ab");
    said.voice = Some("lena".to_owned());
    let done = assist
        .speak(&network(), "hear", said, LONG)
        .expect("spoken");
    assert_eq!(done.value.audio.encoding, "pcm_s16le");
    assert_eq!(done.value.audio.rate, 24_000);
    assert_eq!(done.value.audio.data.0, vec![b'a', 0, b'b', 0]);

    let asked = ASKED.lock().expect("lock").clone();
    assert!(
        asked
            .iter()
            .any(|each| each == "transcribe pcm_s16le 16000 640 Some(\"es\") []"),
        "{asked:?}"
    );
    assert!(
        asked.iter().any(|each| each == "speak ab Some(\"lena\")"),
        "{asked:?}"
    );
}

#[test]
fn a_table_that_narrows_what_a_server_does_leaves_the_voice_out() {
    let assist = service(
        &format!("{HEAR}capabilities = [\"text_to_speech\"]\n"),
        Vec::new(),
    );
    assert!(!assist.can(Operation::Transcribe, "default"));
    assert!(assist.can(Operation::Speak, "default"));
    let why = assist
        .transcribe(&network(), "default", recording(), LONG)
        .expect_err("nobody listens");
    assert!(why.contains("transcribe"), "{why}");
}

/// A transcriber that says what it was given, or fails.
struct Listener {
    fails: AtomicBool,
    heard: AtomicUsize,
}

impl Transcriber for Listener {
    fn transcribe(&self, request: &TranscribeRequest) -> Result<TranscribeReply, String> {
        self.heard.fetch_add(1, Ordering::SeqCst);
        if self.fails.load(Ordering::SeqCst) {
            return Err("the model is not installed".to_owned());
        }
        Ok(TranscribeReply::new(format!(
            "local {}",
            request.audio.data.0.len()
        )))
    }
}

fn listener(fails: bool) -> Arc<Listener> {
    Arc::new(Listener {
        fails: AtomicBool::new(fails),
        heard: AtomicUsize::new(0),
    })
}

fn voice_backend(id: &str, listen: Arc<Listener>) -> Arc<dyn super::Backend> {
    Arc::new(VoiceBackend::new(id, id, "on this computer").listening(listen))
}

fn choice(operation: &str, first: &str, fallback: &[&str]) -> IndexMap<String, AssistChoice> {
    let mut choices = IndexMap::new();
    choices.insert(
        operation.to_owned(),
        AssistChoice {
            choice: Some(first.to_owned()),
            fallback: fallback.iter().map(|id| (*id).to_owned()).collect(),
        },
    );
    choices
}

#[test]
fn when_the_first_backend_fails_the_next_one_transcribes() {
    let local = listener(true);
    let config = Config::from_str_in(HEAR, std::path::Path::new(".")).expect("a configuration");
    let mut backends = backends_of(&config, &[registry()], None);
    backends.push(voice_backend("whisper", Arc::clone(&local)));
    let assist = Assist::new(
        backends,
        choice("transcribe", "whisper", &["hear"]),
        Duration::from_secs(60),
    );
    let done = assist
        .transcribe(&network(), "default", recording(), LONG)
        .expect("the second one answers");
    assert_eq!(
        (done.backend.as_str(), done.value.text.as_str()),
        ("hear", "heard 640 bytes")
    );
    assert_eq!(local.heard.load(Ordering::SeqCst), 1);

    // The one that failed is left alone for a while; and with every backend failing the answer names each.
    let again = assist
        .transcribe(&network(), "default", recording(), LONG)
        .expect("still the second");
    assert_eq!(again.backend, "hear");
    assert_eq!(local.heard.load(Ordering::SeqCst), 1);
    let only = assist
        .transcribe(&network(), "whisper", recording(), LONG)
        .expect_err("asked alone while it is down");
    assert!(only.contains("whisper"), "{only}");
}

#[test]
fn the_person_orders_the_backends_and_the_first_that_works_serves() {
    let local = listener(false);
    let config = Config::from_str_in(HEAR, std::path::Path::new(".")).expect("a configuration");
    let mut backends = backends_of(&config, &[registry()], None);
    backends.push(voice_backend("whisper", Arc::clone(&local)));
    let assist = Assist::new(
        backends,
        choice("transcribe", "whisper", &["hear"]),
        Duration::from_secs(60),
    );
    let done = assist
        .transcribe(&network(), "default", recording(), LONG)
        .expect("transcribed");
    assert_eq!(
        (done.backend.as_str(), done.value.text.as_str()),
        ("whisper", "local 640")
    );
    assert_eq!(
        assist.first(Operation::Transcribe, "default").as_deref(),
        Some("whisper")
    );
    // The local one does not speak, so `speak` goes to the provider with no table of its own.
    assert_eq!(
        assist.first(Operation::Speak, "default").as_deref(),
        Some("hear")
    );
}

/// A speech provider as the host has them: it gives back the number of bytes it was pushed.
struct Counting;

struct Counted {
    bytes: Mutex<usize>,
    rate: u32,
}

impl SpeechSession for Counted {
    fn push(&self, audio: &[u8]) -> Result<Heard, ProviderError> {
        *self.bytes.lock().expect("lock") += audio.len();
        Ok(Heard::nothing())
    }

    fn finish(&self) -> Result<Transcript, ProviderError> {
        Ok(Transcript::new(format!(
            "{} bytes at {}",
            self.bytes.lock().expect("lock"),
            self.rate
        )))
    }

    fn cancel(&self) -> Result<(), ProviderError> {
        Ok(())
    }
}

impl SpeechProvider for Counting {
    fn describe(&self) -> Result<SpeechInfo, ProviderError> {
        Ok(SpeechInfo::new("Counting", vec![PCM_S16LE.to_owned()]))
    }

    fn open(
        &self,
        request: ListenRequest,
        _spawner: Object<dyn ProcessSpawner>,
        _reach: &dyn HostReach,
    ) -> Result<Object<dyn SpeechSession>, ProviderError> {
        Ok(Counted {
            bytes: Mutex::new(0),
            rate: request.format.rate,
        }
        .into_object())
    }
}

#[test]
fn a_speech_provider_the_host_has_is_a_transcriber_with_no_rewrite() {
    let transcriber = ProviderTranscriber::new(Arc::new(Counting), None);
    // More than one chunk goes in order.
    let big = TranscribeRequest::new(Audio::pcm(16_000, vec![0; 100_000]));
    let reply = transcriber.transcribe(&big).expect("heard");
    assert_eq!(reply.text, "100000 bytes at 16000");
    let mut wav = big;
    wav.audio = Audio::new("wav", 16_000, 1, vec![0; 10]);
    let why = transcriber.transcribe(&wav).expect_err("only pcm");
    assert!(why.contains("pcm_s16le") && why.contains("wav"), "{why}");

    let assist = Assist::new(
        vec![Arc::new(
            VoiceBackend::new("counting", "Counting", "on this computer")
                .listening(Arc::new(transcriber)),
        )],
        IndexMap::new(),
        Duration::from_secs(60),
    );
    let done = assist
        .transcribe(&network(), "default", recording(), LONG)
        .expect("through the service");
    assert_eq!(done.value.text, "640 bytes at 16000");
}

/// A voice as the host has them: the text's bytes, twice over, at 8 kHz.
struct Echo;

struct Echoed {
    sound: Mutex<Vec<u8>>,
}

impl SpeechUtterance for Echoed {
    fn format(&self) -> Result<AudioFormat, ProviderError> {
        Ok(AudioFormat::pcm(8_000))
    }

    fn read(&self, dst: &mut [u8], _timeout_ms: u64) -> Result<i64, ProviderError> {
        let mut sound = self.sound.lock().expect("lock");
        let count = dst.len().min(sound.len()).min(3);
        dst[..count].copy_from_slice(&sound[..count]);
        sound.drain(..count);
        Ok(i64::try_from(count).expect("a count"))
    }

    fn stop(&self) -> Result<(), ProviderError> {
        self.sound.lock().expect("lock").clear();
        Ok(())
    }
}

impl SpeechOutput for Echo {
    fn describe(&self) -> Result<OutputInfo, ProviderError> {
        Ok(OutputInfo::new("Echo", vec![PCM_S16LE.to_owned()]))
    }

    fn voices(
        &self,
        _query: VoiceQuery,
        _spawner: Object<dyn ProcessSpawner>,
        _content: Object<dyn canoa::content::ContentHost>,
        _reach: &dyn HostReach,
    ) -> Result<VoiceList, ProviderError> {
        Ok(VoiceList::new(Vec::new()))
    }

    fn say(
        &self,
        request: SayRequest,
        _spawner: Object<dyn ProcessSpawner>,
        _reach: &dyn HostReach,
    ) -> Result<Object<dyn SpeechUtterance>, ProviderError> {
        let sound = request.text.bytes().flat_map(|byte| [byte, byte]).collect();
        Ok(Echoed {
            sound: Mutex::new(sound),
        }
        .into_object())
    }
}

#[test]
fn a_voice_the_host_has_is_a_speaker_whose_audio_is_read_to_the_end() {
    let speaker = ProviderSpeaker::new(Arc::new(Echo), None);
    let reply = speaker.speak(&SpeakRequest::new("hey")).expect("spoken");
    assert_eq!(reply.audio.rate, 8_000);
    assert_eq!(reply.audio.encoding, "pcm_s16le");
    assert_eq!(reply.audio.data.0, b"hheeyy".to_vec());
    let why = speaker
        .speak(&SpeakRequest::new(""))
        .expect_err("no sound at all is not an answer");
    assert!(why.contains("no sound"), "{why}");
}

#[test]
fn a_voice_the_host_has_streams_its_audio_a_chunk_at_a_time() {
    let speaker = ProviderSpeaker::new(Arc::new(Echo), None);
    let mut flow = speaker.stream(&SpeakRequest::new("hey")).expect("started");
    // The utterance gives three bytes a read: the first chunk is there while the rest is still to be read.
    let first = flow.next().expect("a chunk").expect("not the end");
    assert_eq!((first.rate, first.data.0.as_slice()), (8_000, &b"hhe"[..]));
    let second = flow.next().expect("a chunk").expect("not the end");
    assert_eq!(second.data.0, b"eyy".to_vec());
    assert!(flow.next().expect("the end").is_none());

    let assist = Assist::new(
        vec![Arc::new(
            VoiceBackend::new("echo", "Echo", "on this computer").speaking(Arc::new(speaker)),
        )],
        IndexMap::new(),
        Duration::from_secs(60),
    );
    let mut done = assist
        .speak_stream(&network(), "default", &SpeakRequest::new("hey"), LONG)
        .expect("through the service");
    assert_eq!(done.backend, "echo");
    assert_eq!(
        done.value.next().expect("a chunk").expect("audio").data.0,
        b"hhe".to_vec()
    );
}

#[test]
fn a_provider_that_streams_hands_on_its_first_chunk_before_the_last_is_made() {
    let assist = service(HEAR, Vec::new());
    let mut done = assist
        .speak_stream(&network(), "hear", &SpeakRequest::new("q9z"), LONG)
        .expect("started");
    assert_eq!(done.backend, "hear");
    let first = done.value.next().expect("a chunk").expect("not the end");
    assert_eq!(first.data.0, vec![b'q', 0]);
    let made = ASKED.lock().expect("lock").clone();
    assert!(made.contains(&"made q".to_owned()), "{made:?}");
    assert!(
        !made.contains(&"made z".to_owned()),
        "the last letter is not made before the first chunk is read: {made:?}"
    );
    assert_eq!(
        done.value.next().expect("a chunk").expect("audio").data.0,
        vec![b'9', 0]
    );
    assert_eq!(
        done.value.next().expect("a chunk").expect("audio").data.0,
        vec![b'z', 0]
    );
    assert!(done.value.next().expect("the end").is_none());
}

#[test]
fn a_backend_that_does_not_stream_gives_its_whole_sound_as_one_chunk() {
    let mouth = super::testing::StandIn::new("mouth", &[Operation::Speak]);
    let assist = Assist::new(vec![mouth], IndexMap::new(), Duration::from_secs(60));
    let mut done = assist
        .speak_stream(&network(), "default", &SpeakRequest::new("ab"), LONG)
        .expect("started");
    assert_eq!(done.backend, "mouth");
    assert_eq!(
        done.value.next().expect("a chunk").expect("audio").data.0,
        b"ab".to_vec()
    );
    assert!(done.value.next().expect("the end").is_none());
}
