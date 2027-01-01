use alloc::sync::Arc;
use core::sync::atomic::Ordering;

use batey_net::network::Network;
use serde_json::json;

use super::assist_stream::Streams;
use super::assist_voice::{speak, transcribe};
use super::{BAD_PARAMS, Caller, NOT_FOUND, REFUSED};
use crate::assist::testing::StandIn;
use crate::assist::{Assist, AudioFlow, Backend, Operation};
use crate::config::Config;

fn service(backends: Vec<Arc<StandIn>>, text: &str) -> Arc<Assist> {
    let config = Config::from_str_in(text, std::path::Path::new("")).expect("parses");
    Assist::new(
        backends
            .into_iter()
            .map(|each| each as Arc<dyn Backend>)
            .collect(),
        config.assist.operations.clone(),
        core::time::Duration::from_secs(60),
    )
}

#[test]
fn a_recording_in_base64_is_transcribed_by_the_first_backend_that_can() {
    let deaf = StandIn::new("deaf", &[Operation::Embed]);
    let ear = StandIn::new("ear", &[Operation::Transcribe, Operation::Speak]);
    *ear.says.lock().expect("lock") = "hello canoe".to_owned();
    let assist = service(vec![deaf, Arc::clone(&ear)], "");
    let audio = data_encoding::BASE64.encode(&[0_u8; 320]);
    let answer = transcribe(
        &assist,
        &canoa::network::current(),
        &json!({"audio": audio, "language": "en"}),
    )
    .expect("transcribed");
    assert_eq!(answer["text"], "hello canoe");
    assert_eq!(answer["backend"], "ear");
    assert_eq!(ear.asked.lock().expect("lock").as_slice(), ["320 bytes"]);
}

#[test]
fn a_text_is_spoken_and_its_sound_comes_back_in_base64() {
    let mouth = StandIn::new("mouth", &[Operation::Speak]);
    let assist = service(vec![mouth], "");
    let answer = speak(
        &assist,
        &canoa::network::current(),
        &Streams::default(),
        &Caller::Owner,
        &json!({"text": "ab"}),
    )
    .expect("spoken");
    assert_eq!(answer["backend"], "mouth");
    assert_eq!(answer["encoding"], "pcm_s16le");
    assert_eq!(answer["rate"], 22_050);
    assert_eq!(answer["channels"], 1);
    assert_eq!(
        data_encoding::BASE64
            .decode(answer["audio"].as_str().expect("audio").as_bytes())
            .expect("base64"),
        b"ab"
    );
}

#[test]
fn the_persons_order_and_a_named_backend_decide_who_serves_and_a_failure_falls_back() {
    let first = StandIn::new("first", &[Operation::Transcribe]);
    let second = StandIn::new("second", &[Operation::Transcribe]);
    *second.says.lock().expect("lock") = "second".to_owned();
    first.failing.store(true, Ordering::SeqCst);
    let assist = service(
        vec![Arc::clone(&first), second],
        "[assist.transcribe]\nuse = \"first\"\nfallback = [\"second\"]\n",
    );
    let audio = data_encoding::BASE64.encode(&[1_u8; 4]);
    let answer = transcribe(
        &assist,
        &canoa::network::current(),
        &json!({"audio": audio}),
    )
    .expect("falls back");
    assert_eq!(answer["backend"], "second");
    let named = transcribe(
        &assist,
        &canoa::network::current(),
        &json!({"audio": audio, "use": "nobody"}),
    )
    .expect_err("no such backend");
    assert_eq!(named.0, REFUSED);
    assert!(named.1.contains("nobody"), "{}", named.1);
}

#[test]
fn a_transcription_is_answered_by_the_backend_settings_chose_even_when_another_could() {
    let first = StandIn::new("first", &[Operation::Transcribe]);
    let second = StandIn::new("second", &[Operation::Transcribe]);
    *first.says.lock().expect("lock") = "first".to_owned();
    *second.says.lock().expect("lock") = "second".to_owned();
    let assist = service(
        vec![Arc::clone(&first), Arc::clone(&second)],
        "[assist.transcribe]\nuse = \"second\"\n",
    );
    let audio = data_encoding::BASE64.encode(&[1_u8; 4]);
    let answer = transcribe(
        &assist,
        &canoa::network::current(),
        &json!({"audio": audio}),
    )
    .expect("heard");
    assert_eq!(answer["backend"], "second");
    assert_eq!(answer["text"], "second");
    assert!(first.asked.lock().expect("lock").is_empty());
}

#[test]
fn audio_that_is_not_base64_is_refused_and_a_missing_member_is_named() {
    let assist = service(vec![StandIn::new("ear", &[Operation::Transcribe])], "");
    let network = canoa::network::current();
    let bad = transcribe(&assist, &network, &json!({"audio": "***"})).expect_err("refused");
    assert_eq!(bad.0, BAD_PARAMS);
    let missing = speak(
        &assist,
        &network,
        &Streams::default(),
        &Caller::Owner,
        &json!({}),
    )
    .expect_err("a text is needed");
    assert_eq!(missing.0, BAD_PARAMS);
    assert!(missing.1.contains("text"), "{}", missing.1);
}

/// A backend that makes its sound in two chunks and makes the second only once the test lets it.
struct Gated {
    second_made: Arc<core::sync::atomic::AtomicBool>,
    release: std::sync::mpsc::Receiver<()>,
}

struct GatedFlow {
    step: u8,
    second_made: Arc<core::sync::atomic::AtomicBool>,
    release: Option<std::sync::mpsc::Receiver<()>>,
}

impl AudioFlow for GatedFlow {
    fn next(&mut self) -> Result<Option<canoa::sdk::Audio>, String> {
        self.step += 1;
        match self.step {
            1 => Ok(Some(canoa::sdk::Audio::pcm(8_000, vec![1, 0]))),
            2 => {
                self.release
                    .as_ref()
                    .expect("kept")
                    .recv_timeout(core::time::Duration::from_secs(10))
                    .map_err(|_| "the test never let the second chunk be made".to_owned())?;
                self.second_made.store(true, Ordering::SeqCst);
                Ok(Some(canoa::sdk::Audio::pcm(8_000, vec![2, 0])))
            }
            _ => Ok(None),
        }
    }

    fn stop(&mut self) {
        self.step = 9;
    }
}

impl Backend for std::sync::Mutex<Option<Gated>> {
    fn id(&self) -> &str {
        "gated"
    }
    fn title(&self) -> &str {
        "Gated"
    }
    fn location(&self) -> &str {
        "in the test"
    }
    fn serves(&self, operation: Operation) -> bool {
        operation == Operation::Speak
    }
    fn streams(&self, operation: Operation) -> bool {
        operation == Operation::Speak
    }
    fn speak_stream(
        &self,
        _network: &Arc<Network>,
        _request: canoa::sdk::SpeakRequest,
        _timeout: core::time::Duration,
    ) -> Result<Box<dyn AudioFlow>, crate::assist::Failure> {
        let gated = self.lock().expect("lock").take().expect("started once");
        Ok(Box::new(GatedFlow {
            step: 0,
            second_made: gated.second_made,
            release: Some(gated.release),
        }))
    }
    fn serve(
        &self,
        _network: &Arc<Network>,
        _call: crate::assist::Call,
        _timeout: core::time::Duration,
    ) -> Result<crate::assist::Answer, crate::assist::Failure> {
        Err(crate::assist::Failure::new("only streams"))
    }
    fn models(
        &self,
        _network: &Arc<Network>,
    ) -> Result<coqui_acp_api::ModelListing, crate::assist::Failure> {
        Ok(coqui_acp_api::ModelListing::of(Vec::new()))
    }
}

#[test]
fn a_stream_answers_its_first_chunk_before_the_last_is_made_and_ends_when_told() {
    let (release, wait) = std::sync::mpsc::channel();
    let made = Arc::new(core::sync::atomic::AtomicBool::new(false));
    let gated = Arc::new(std::sync::Mutex::new(Some(Gated {
        second_made: Arc::clone(&made),
        release: wait,
    })));
    let assist = Assist::new(
        vec![gated as Arc<dyn Backend>],
        indexmap::IndexMap::new(),
        core::time::Duration::from_secs(60),
    );
    let streams = Streams::default();
    let network = canoa::network::current();
    let opened = speak(
        &assist,
        &network,
        &streams,
        &Caller::Owner,
        &json!({"text": "long text", "stream": true}),
    )
    .expect("started");
    assert_eq!(opened["backend"], "gated");
    let id = opened["stream"].as_str().expect("a stream").to_owned();

    let first = streams
        .call(&Caller::Owner, "assist/audio", &json!({"stream": id}))
        .expect("a chunk");
    assert_eq!(first["done"], false);
    assert_eq!(
        (first["rate"].clone(), first["encoding"].clone()),
        (json!(8_000), json!("pcm_s16le"))
    );
    assert_eq!(
        data_encoding::BASE64
            .decode(first["audio"].as_str().expect("audio").as_bytes())
            .expect("base64"),
        [1, 0]
    );
    assert!(
        !made.load(Ordering::SeqCst),
        "the first chunk is in the client's hands before the second is made"
    );

    release.send(()).expect("released");
    let second = streams
        .call(&Caller::Owner, "assist/audio", &json!({"stream": id}))
        .expect("a chunk");
    assert!(made.load(Ordering::SeqCst));
    assert_eq!(second["done"], false);
    let end = streams
        .call(&Caller::Owner, "assist/audio", &json!({"stream": id}))
        .expect("the end");
    assert_eq!(end["done"], true);
    let gone = streams
        .call(&Caller::Owner, "assist/audio", &json!({"stream": id}))
        .expect_err("a finished stream is gone");
    assert_eq!(gone.0, NOT_FOUND);
}

#[test]
fn a_stream_is_stopped_and_a_backend_that_makes_its_sound_whole_answers_one_chunk() {
    let mouth = StandIn::new("mouth", &[Operation::Speak]);
    let assist = service(vec![mouth], "");
    let streams = Streams::default();
    let network = canoa::network::current();
    let opened = speak(
        &assist,
        &network,
        &streams,
        &Caller::Owner,
        &json!({"text": "ab", "stream": true}),
    )
    .expect("started");
    let id = opened["stream"].as_str().expect("a stream").to_owned();
    let chunk = streams
        .call(&Caller::Owner, "assist/audio", &json!({"stream": id}))
        .expect("a chunk");
    assert_eq!(chunk["audio"], data_encoding::BASE64.encode(b"ab"));
    assert_eq!(chunk["done"], false);
    streams
        .call(&Caller::Owner, "assist/stop", &json!({"stream": id}))
        .expect("stopped");
    let gone = streams
        .call(&Caller::Owner, "assist/audio", &json!({"stream": id}))
        .expect_err("stopped");
    assert_eq!(gone.0, NOT_FOUND);
}
