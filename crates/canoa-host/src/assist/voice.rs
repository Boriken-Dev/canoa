//! Voice as backends of `transcribe` and `speak`: the speech providers the host already has (a `speech_provider` that turns a
//! recording into text, a `speech_output` that makes the sound of a text) wrapped, not rewritten, so the one service that chooses
//! backends for the host's model work chooses them for voice too, with the person's `use` and `fallback`.
//!
//! A [`Transcriber`] and a [`Speaker`] each do one whole request; what is behind one (whisper.cpp or Candle through a Store model,
//! an endpoint, a command, the operating system's voice, an account's speech service) is the provider's own. [`VoiceBackend`] puts
//! up to one of each behind a single backend id.

use alloc::sync::Arc;
use core::time::Duration;

use batey_net::network::Network;
use canoa::sdk::{Audio, SpeakReply, SpeakRequest, TranscribeReply, TranscribeRequest};
use canoa::speech::output::{READ_TIMED_OUT, SayRequest, SpeechOutput, SpeechUtterance};
use canoa::speech::{AudioFormat, OpenRequest, PCM_S16LE, SpeechProvider};
use coqui_acp_api::guatiao::library::{Object, Registry};
use coqui_acp_api::{ModelInfo, ModelListing, ProcessSpawner as _};

use super::{Answer, AudioFlow, Backend, Call, Failure, Operation};

/// The most audio one chunk of a recording carries on its way to a provider.
const CHUNK: usize = 32 * 1024;

/// Turns one whole recording into text.
pub(crate) trait Transcriber: Send + Sync {
    /// The text of `request`'s recording.
    ///
    /// # Errors
    ///
    /// Why it could not, in words for the person.
    fn transcribe(&self, request: &TranscribeRequest) -> Result<TranscribeReply, String>;
}

/// Makes the whole sound of one text.
pub(crate) trait Speaker: Send + Sync {
    /// The audio of `request`'s text.
    ///
    /// # Errors
    ///
    /// Why it could not, in words for the person.
    fn speak(&self, request: &SpeakRequest) -> Result<SpeakReply, String>;

    /// The sound of `request`'s text as it is made, a chunk at a time.
    ///
    /// # Errors
    ///
    /// Why it could not start, in words for the person.
    fn stream(&self, request: &SpeakRequest) -> Result<Box<dyn AudioFlow>, String>;
}

fn spawner() -> coqui_acp_api::guatiao::library::Object<dyn coqui_acp_api::ProcessSpawner> {
    // The host's own spawner starts any program, as it does for every program it runs for the person.
    coqui_acp_harness::LocalSpawner::new().into_object()
}

/// A `speech_provider` as a [`Transcriber`]: one session for one recording, the audio pushed in chunks, then `finish`.
pub(crate) struct ProviderTranscriber {
    provider: Arc<dyn SpeechProvider>,
    /// The code the provider runs in, kept loaded for as long as this lives.
    _code: Option<Arc<Registry>>,
}

impl ProviderTranscriber {
    /// A transcriber over `provider`; `code` is the registry that has to stay loaded.
    pub(crate) fn new(provider: Arc<dyn SpeechProvider>, code: Option<Arc<Registry>>) -> Self {
        Self {
            provider,
            _code: code,
        }
    }
}

impl Transcriber for ProviderTranscriber {
    fn transcribe(&self, request: &TranscribeRequest) -> Result<TranscribeReply, String> {
        let audio = &request.audio;
        if audio.encoding != PCM_S16LE {
            return Err(format!(
                "this speech provider is given {PCM_S16LE}, not {}",
                audio.encoding
            ));
        }
        let mut format = AudioFormat::new(PCM_S16LE, audio.rate);
        format.channels = audio.channels.max(1);
        let mut open = OpenRequest::new(format);
        open.hints.language.clone_from(&request.language);
        open.hints.vocabulary.clone_from(&request.vocabulary);
        let session = self
            .provider
            .open(open, spawner(), &crate::reach::host())
            .map_err(|error| error.to_string())?;
        for part in audio.data.0.chunks(CHUNK) {
            if let Err(error) = session.push(part) {
                let _ = session.cancel();
                return Err(error.to_string());
            }
        }
        let transcript = session.finish().map_err(|error| error.to_string())?;
        Ok(TranscribeReply::new(transcript.text))
    }
}

/// A `speech_output` as a [`Speaker`]: the utterance read until it ends.
pub(crate) struct ProviderSpeaker {
    provider: Arc<dyn SpeechOutput>,
    _code: Option<Arc<Registry>>,
}

impl ProviderSpeaker {
    /// A speaker over `provider`; `code` is the registry that has to stay loaded.
    pub(crate) fn new(provider: Arc<dyn SpeechOutput>, code: Option<Arc<Registry>>) -> Self {
        Self {
            provider,
            _code: code,
        }
    }
}

/// How long one read of an utterance waits for sound before it asks again.
const READ_WAIT_MS: u64 = 500;

/// An utterance read a chunk at a time.
struct UtteranceFlow {
    utterance: Object<dyn SpeechUtterance>,
    format: AudioFormat,
    _code: Option<Arc<Registry>>,
}

impl AudioFlow for UtteranceFlow {
    fn next(&mut self) -> Result<Option<Audio>, String> {
        let mut chunk = vec![0_u8; 16 * 1024];
        loop {
            match self.utterance.read(&mut chunk, READ_WAIT_MS) {
                Ok(0) => return Ok(None),
                Ok(READ_TIMED_OUT) => {}
                Ok(count) => {
                    let count = usize::try_from(count).unwrap_or(0).min(chunk.len());
                    chunk.truncate(count);
                    return Ok(Some(Audio::new(
                        self.format.encoding.clone(),
                        self.format.rate,
                        self.format.channels,
                        chunk,
                    )));
                }
                Err(error) => {
                    let _ = self.utterance.stop();
                    return Err(error.to_string());
                }
            }
        }
    }

    fn stop(&mut self) {
        let _ = self.utterance.stop();
    }
}

impl ProviderSpeaker {
    fn utter(
        &self,
        request: &SpeakRequest,
    ) -> Result<(Object<dyn SpeechUtterance>, AudioFormat), String> {
        let mut say = SayRequest::new(&request.text);
        say.voice.clone_from(&request.voice);
        say.model.clone_from(&request.model);
        say.style.clone_from(&request.style);
        say.speed = request.speed;
        say.language.clone_from(&request.language);
        let utterance = self
            .provider
            .say(say, spawner(), &crate::reach::host())
            .map_err(|error| error.to_string())?;
        let format = utterance.format().map_err(|error| error.to_string())?;
        Ok((utterance, format))
    }
}

impl Speaker for ProviderSpeaker {
    fn stream(&self, request: &SpeakRequest) -> Result<Box<dyn AudioFlow>, String> {
        let (utterance, format) = self.utter(request)?;
        Ok(Box::new(UtteranceFlow {
            utterance,
            format,
            _code: self._code.clone(),
        }))
    }

    fn speak(&self, request: &SpeakRequest) -> Result<SpeakReply, String> {
        let (utterance, format) = self.utter(request)?;
        let mut sound = Vec::new();
        let mut chunk = vec![0_u8; 16 * 1024];
        loop {
            match utterance.read(&mut chunk, READ_WAIT_MS) {
                Ok(0) => break,
                Ok(READ_TIMED_OUT) => {}
                Ok(count) => {
                    let count = usize::try_from(count).unwrap_or(0).min(chunk.len());
                    sound.extend_from_slice(&chunk[..count]);
                }
                Err(error) => {
                    let _ = utterance.stop();
                    return Err(error.to_string());
                }
            }
        }
        if sound.is_empty() {
            return Err("the voice made no sound".to_owned());
        }
        Ok(SpeakReply::new(Audio::new(
            format.encoding,
            format.rate,
            format.channels,
            sound,
        )))
    }
}

/// A backend that listens, speaks or both, made of speech providers the host already has.
pub(crate) struct VoiceBackend {
    id: String,
    title: String,
    location: String,
    listen: Option<Arc<dyn Transcriber>>,
    say: Option<Arc<dyn Speaker>>,
    /// Asked each time the backend is listed for a request: false leaves it out, as a voice whose program is not installed now.
    present: Option<Arc<dyn Fn() -> bool + Send + Sync>>,
}

impl VoiceBackend {
    /// A backend `id` called `title`, whose text or audio goes `location`, with nothing it does yet.
    pub(crate) fn new(
        id: impl Into<String>,
        title: impl Into<String>,
        location: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            location: location.into(),
            listen: None,
            say: None,
            present: None,
        }
    }

    /// This backend serves only while `present` says so, asked every time: what it needs may be installed after the host started.
    #[must_use]
    pub(crate) fn only_when(mut self, present: Arc<dyn Fn() -> bool + Send + Sync>) -> Self {
        self.present = Some(present);
        self
    }

    /// This backend also transcribes, with `listen`.
    #[must_use]
    pub(crate) fn listening(mut self, listen: Arc<dyn Transcriber>) -> Self {
        self.listen = Some(listen);
        self
    }

    /// This backend also speaks, with `say`.
    #[must_use]
    pub(crate) fn speaking(mut self, say: Arc<dyn Speaker>) -> Self {
        self.say = Some(say);
        self
    }
}

impl Backend for VoiceBackend {
    fn id(&self) -> &str {
        &self.id
    }

    fn title(&self) -> &str {
        &self.title
    }

    fn location(&self) -> &str {
        &self.location
    }

    fn kind(&self) -> &'static str {
        "speech"
    }

    fn serves(&self, operation: Operation) -> bool {
        if self.present.as_ref().is_some_and(|present| !present()) {
            return false;
        }
        match operation {
            Operation::Transcribe => self.listen.is_some(),
            Operation::Speak => self.say.is_some(),
            _ => false,
        }
    }

    fn streams(&self, operation: Operation) -> bool {
        operation == Operation::Speak && self.say.is_some()
    }

    fn speak_stream(
        &self,
        _network: &Arc<Network>,
        request: SpeakRequest,
        _timeout: Duration,
    ) -> Result<Box<dyn AudioFlow>, Failure> {
        self.say
            .as_ref()
            .ok_or_else(|| Failure::new("it does not speak"))?
            .stream(&request)
            .map_err(Failure::new)
    }

    fn serve(
        &self,
        _network: &Arc<Network>,
        call: Call,
        _timeout: Duration,
    ) -> Result<Answer, Failure> {
        match call {
            Call::Transcribe(request) => self
                .listen
                .as_ref()
                .ok_or_else(|| Failure::new("it does not transcribe"))?
                .transcribe(&request)
                .map(Answer::Transcribe),
            Call::Speak(request) => self
                .say
                .as_ref()
                .ok_or_else(|| Failure::new("it does not speak"))?
                .speak(&request)
                .map(Answer::Speak),
            _ => Err("it does neither chat, embedding nor ranking".to_owned()),
        }
        .map_err(Failure::new)
    }

    fn models(&self, _network: &Arc<Network>) -> Result<ModelListing, Failure> {
        // A provider keeps its models in its own settings; the choices the person makes there are not listed through the service.
        Ok(ModelListing::of(Vec::<ModelInfo>::new()))
    }
}
