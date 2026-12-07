use alloc::sync::Arc;
use core::sync::atomic::Ordering;

use canoa::network::Network;
use serde_json::json;

use super::assist_voice::{speak, transcribe};
use super::{BAD_PARAMS, REFUSED};
use crate::assist::testing::StandIn;
use crate::assist::{Assist, Backend, Operation};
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
        &Network::current(),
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
    let answer = speak(&assist, &Network::current(), &json!({"text": "ab"})).expect("spoken");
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
    let answer =
        transcribe(&assist, &Network::current(), &json!({"audio": audio})).expect("falls back");
    assert_eq!(answer["backend"], "second");
    let named = transcribe(
        &assist,
        &Network::current(),
        &json!({"audio": audio, "use": "nobody"}),
    )
    .expect_err("no such backend");
    assert_eq!(named.0, REFUSED);
    assert!(named.1.contains("nobody"), "{}", named.1);
}

#[test]
fn audio_that_is_not_base64_is_refused_and_a_missing_member_is_named() {
    let assist = service(vec![StandIn::new("ear", &[Operation::Transcribe])], "");
    let network = Network::current();
    let bad = transcribe(&assist, &network, &json!({"audio": "***"})).expect_err("refused");
    assert_eq!(bad.0, BAD_PARAMS);
    let missing = speak(&assist, &network, &json!({})).expect_err("a text is needed");
    assert_eq!(missing.0, BAD_PARAMS);
    assert!(missing.1.contains("text"), "{}", missing.1);
}
