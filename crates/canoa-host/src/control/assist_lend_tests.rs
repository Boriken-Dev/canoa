//! The voice tables that need the host's lending (an account's key, a Store's installed program, a service a Store type runs),
//! served through `assist/transcribe` and `assist/speak`.

use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use canoa::sdk::{Audio, SpeakRequest, TranscribeRequest};
use serde_json::json;

use super::Stores;
use super::assist_lend::{StoreVoices, VoiceReach};
use super::speech_lend_tests::{
    Home, enable, files, home, install_echo, keep_credential, standin, stores, talk_stores,
};
use super::speech_offers::Lend;
use super::speech_rows::ProviderTable;
use crate::assist::Assist;
use crate::config::Config;

const LONG: Duration = Duration::from_secs(10);

/// The assist service of the home's canoa.cfg as it is now, with `stores` as the host's Store.
fn assist_of(home: &Home, stores: Option<&Stores>) -> Arc<Assist> {
    let config = Config::load_layers(&home.layers).expect("canoa.cfg");
    let live = Assist::of(&config, None);
    live.fresh(&config, Some((&home.layers, &home.root)), stores)
}

fn append(home: &Home, text: &str) {
    let mut cfg = fs::read_to_string(&home.cfg).expect("canoa.cfg");
    cfg.push_str(text);
    fs::write(&home.cfg, cfg).expect("written");
}

fn recording() -> TranscribeRequest {
    TranscribeRequest::new(Audio::pcm(16_000, vec![0; 32_000]))
}

fn accounts() -> [(&'static str, &'static str, &'static str, &'static str); 1] {
    [("work", "codex", "openai-api-key", "")]
}

#[test]
fn an_account_speech_table_serves_through_assist_with_the_key_the_host_applies() {
    let (base, received) = standin("200 OK", r#"{"text":" heard it "}"#, |_| {});
    let home = home("assist-account", &accounts(), Some("sk-from-the-store"), "");
    append(
        &home,
        &format!(
            "\n[speech.cloud]\nprovider = \"speech_endpoint\"\nurl = \"{base}/v1/audio/transcriptions\"\nmodel = \"gpt-transcribe\"\naccount = \"work\"\n"
        ),
    );
    let assist = assist_of(&home, None);
    assert!(backend_ids(&assist).contains(&"speech:cloud".to_owned()));
    let done = assist
        .transcribe(
            &canoa::network::current(),
            "speech:cloud",
            recording(),
            LONG,
        )
        .expect("transcribed");
    assert_eq!(done.backend, "speech:cloud");
    assert_eq!(done.value.text, "heard it");
    let request = received
        .recv_timeout(Duration::from_secs(5))
        .expect("a request");
    assert!(
        request.head.contains("Bearer sk-from-the-store"),
        "{}",
        request.head
    );
    let cfg = fs::read_to_string(&home.cfg).expect("canoa.cfg");
    assert!(!cfg.contains("sk-from-the-store"), "{cfg}");
    let _ = fs::remove_dir_all(&home.root);
}

#[test]
fn a_refused_key_or_a_missing_account_falls_back_to_the_next_backend() {
    let (refusing, _first) = standin("401 Unauthorized", r#"{"error":"bad key"}"#, |_| {});
    let (accepting, _second) = standin("200 OK", r#"{"text":"second heard"}"#, |_| {});
    let home = home("assist-fallback", &accounts(), Some("sk-bad"), "");
    append(
        &home,
        &format!(
            "\n[assist.transcribe]\nuse = \"speech:cloud\"\nfallback = [\"speech:gone\", \"speech:local\"]\n\n\
             [speech.cloud]\nprovider = \"speech_endpoint\"\nurl = \"{refusing}/v1/audio/transcriptions\"\nmodel = \"m\"\naccount = \"work\"\n\n\
             [speech.gone]\nprovider = \"speech_endpoint\"\nurl = \"{refusing}/v1/audio/transcriptions\"\nmodel = \"m\"\naccount = \"removed\"\n\n\
             [speech.local]\nprovider = \"speech_endpoint\"\nurl = \"{accepting}/v1/audio/transcriptions\"\nmodel = \"m\"\naccount = \"work\"\n"
        ),
    );
    let assist = assist_of(&home, None);
    let done = assist
        .transcribe(&canoa::network::current(), "default", recording(), LONG)
        .expect("the next backend serves");
    assert_eq!(done.backend, "speech:local");
    assert_eq!(done.value.text, "second heard");
    let alone = assist
        .transcribe(&canoa::network::current(), "speech:gone", recording(), LONG)
        .expect_err("its account is gone");
    assert!(alone.contains("removed"), "{alone}");
    let _ = fs::remove_dir_all(&home.root);
}

#[test]
fn a_store_service_table_serves_through_assist_and_without_the_service_the_next_backend_does() {
    let (base, received) = standin(
        "200 OK",
        r#"{"id":"x","text":" the quick brown fox "}"#,
        |_| {},
    );
    let home = home("assist-service", &[], None, "");
    append(
        &home,
        &format!(
            "\n[assist.transcribe]\nuse = \"speech:foundry\"\nfallback = [\"speech:backup\"]\n\n\
             [speech.foundry]\nprovider = \"speech_endpoint\"\nmodel = \"openai-whisper-tiny-generic-cpu\"\nservice = \"foundry\"\nservice_address = \"{base}\"\noffer = \"foundry\"\n"
        ),
    );
    let held = stores(Some(home.root.clone()));
    let assist = assist_of(&home, Some(&held));
    let done = assist
        .transcribe(&canoa::network::current(), "default", recording(), LONG)
        .expect("transcribed");
    assert_eq!(done.backend, "speech:foundry");
    assert_eq!(done.value.text, "the quick brown fox");
    let request = received
        .recv_timeout(Duration::from_secs(5))
        .expect("a request");
    assert!(request.head.starts_with("POST /v1/audio/transcriptions"));

    // Without a Store there is no service to call: that table fails and the next backend answers.
    let (backup, _third) = standin("200 OK", r#"{"text":"backup"}"#, |_| {});
    let text = fs::read_to_string(&home.cfg)
        .expect("canoa.cfg")
        .replace(&format!("service_address = \"{base}\"\n"), "");
    fs::write(&home.cfg, text).expect("written");
    append(
        &home,
        &format!(
            "\n[speech.backup]\nprovider = \"speech_endpoint\"\nurl = \"{backup}/v1/audio/transcriptions\"\nmodel = \"m\"\n"
        ),
    );
    let assist = assist_of(&home, Some(&held));
    let done = assist
        .transcribe(&canoa::network::current(), "default", recording(), LONG)
        .expect("falls back");
    assert_eq!(
        done.backend, "speech:backup",
        "no Foundry service runs here"
    );
    let _ = fs::remove_dir_all(&home.root);
}

#[test]
fn a_program_the_store_installed_transcribes_through_assist_and_a_missing_one_falls_back() {
    let home = home("assist-program", &[], None, "");
    let files = files(&home);
    let (held, programs, root) = talk_stores("assist-program-stores");
    install_echo(&programs);
    let lend = Lend::from(&home.layers, &home.root, Some(&held));
    enable(
        &files,
        &lend,
        &json!({"offer": "talk", "name": "dictation"}),
    )
    .expect("enabled");
    let (backup, _fourth) = standin("200 OK", r#"{"text":"backup"}"#, |_| {});
    let missing = home.root.join("nowhere").join("whisper");
    append(
        &home,
        &format!(
            "\n[speech.lost]\nprovider = \"speech_command\"\nprogram = {}\noffer = \"talk\"\n\n\
             [speech.backup]\nprovider = \"speech_endpoint\"\nurl = \"{backup}/v1/audio/transcriptions\"\nmodel = \"m\"\n\n\
             [assist.transcribe]\nuse = \"speech:lost\"\nfallback = [\"speech:dictation\"]\n",
            serde_json::to_string(&missing.to_string_lossy()).expect("text"),
        ),
    );
    let assist = assist_of(&home, Some(&held));
    assert!(backend_ids(&assist).contains(&"speech:dictation".to_owned()));
    // The table the Store's install wrote runs the installed program; the one whose program is gone is passed over.
    let done = assist
        .transcribe(&canoa::network::current(), "default", recording(), LONG)
        .expect("served");
    assert_eq!(done.backend, "speech:dictation");
    let lost = assist
        .transcribe(&canoa::network::current(), "speech:lost", recording(), LONG)
        .expect_err("the program is not installed");
    assert!(!lost.is_empty());
    for path in [&home.root, &root] {
        let _ = fs::remove_dir_all(path);
    }
}

#[test]
fn an_account_voice_table_speaks_through_assist_with_the_hosts_key() {
    let (base, received) = standin("200 OK", "pcm12345", |_| {});
    let home = home("assist-say-account", &accounts(), Some("tok-voice"), "");
    append(
        &home,
        &format!(
            "\n[say.cloud]\nprovider = \"speech_say_endpoint\"\nurl = \"{base}/v1/audio/speech\"\nmodels = [\"tts\"]\nvoices = [\"sol\"]\naccount = \"work\"\n"
        ),
    );
    let assist = assist_of(&home, None);
    let mut request = SpeakRequest::new("Hola.");
    request.voice = Some("sol".to_owned());
    request.model = Some("tts".to_owned());
    let done = assist
        .speak(&canoa::network::current(), "say:cloud", request, LONG)
        .expect("spoken");
    assert_eq!(done.backend, "say:cloud");
    assert_eq!(done.value.audio.data.0, b"pcm12345");
    let request = received
        .recv_timeout(Duration::from_secs(5))
        .expect("a request");
    assert!(
        request.head.contains("Bearer tok-voice"),
        "{}",
        request.head
    );
    assert!(String::from_utf8_lossy(&request.body).contains("Hola."));
    let cfg = fs::read_to_string(&home.cfg).expect("canoa.cfg");
    assert!(!cfg.contains("tok-voice"), "{cfg}");
    let _ = fs::remove_dir_all(&home.root);
}

#[test]
fn a_voice_whose_key_is_gone_falls_back_to_the_next_voice() {
    let (base, _received) = standin("200 OK", "pcm", |_| {});
    let home = home("assist-say-fallback", &accounts(), None, "");
    keep_credential(&home.root, "work", "api_key", "tok");
    append(
        &home,
        &format!(
            "\n[assist.speak]\nuse = \"say:orphan\"\nfallback = [\"say:cloud\"]\n\n\
             [say.orphan]\nprovider = \"speech_say_endpoint\"\nurl = \"{base}/v1/audio/speech\"\naccount = \"removed\"\n\n\
             [say.cloud]\nprovider = \"speech_say_endpoint\"\nurl = \"{base}/v1/audio/speech\"\naccount = \"work\"\n"
        ),
    );
    let assist = assist_of(&home, None);
    let done = assist
        .speak(
            &canoa::network::current(),
            "default",
            SpeakRequest::new("a"),
            LONG,
        )
        .expect("falls back");
    assert_eq!(done.backend, "say:cloud");
    let _ = fs::remove_dir_all(&home.root);
}

fn backend_ids(assist: &Assist) -> Vec<String> {
    assist
        .backends()
        .iter()
        .map(|backend| backend.id().to_owned())
        .collect()
}

#[test]
fn piper_speaks_through_assist_and_a_missing_install_falls_back() {
    let root = crate::test_isolation::temp_dir()
        .join(format!("canoa-assist-piper-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).expect("folder");
    // The table the Store's installed Piper makes: its program and the voices beside it.
    let program = super::say_tests::piper_copy(&root);
    let voices = program
        .parent()
        .and_then(Path::parent)
        .expect("copy")
        .join("voices");
    let home = home("assist-piper", &[], None, "");
    let quoted = |path: &Path| serde_json::to_string(&path.to_string_lossy()).expect("text");
    append(
        &home,
        &format!(
            "
[assist.speak]
use = \"say:lost\"
fallback = [\"say:piper\"]

             [say.piper]
provider = \"speech_say_piper\"
program = {}
voices_dir = {}

             [say.lost]
provider = \"speech_say_piper\"
program = {}
voices_dir = {}
",
            quoted(&program),
            quoted(&voices),
            quoted(&root.join("none").join("piper")),
            quoted(&voices),
        ),
    );
    let assist = assist_of(&home, None);
    let mut request = SpeakRequest::new("Hello. Goodbye.");
    request.voice = Some("en_US-ljspeech-medium".to_owned());
    let done = assist
        .speak(&canoa::network::current(), "default", request, LONG)
        .expect("spoken");
    assert_eq!(done.backend, "say:piper");
    assert_eq!(done.value.audio.rate, 16_000);
    assert!(!done.value.audio.data.0.is_empty());
    for path in [&root, &home.root] {
        let _ = fs::remove_dir_all(path);
    }
}

/// The Store's voice of one type, whose program is put in place after the service was made.
struct LateVoice(std::sync::Mutex<Option<ProviderTable>>);

impl StoreVoices for LateVoice {
    fn names(&self) -> Vec<String> {
        vec!["piper".to_owned()]
    }

    fn installed(&self, _name: &str) -> bool {
        self.0.lock().expect("lock").is_some()
    }

    fn table(&self, _name: &str) -> Option<ProviderTable> {
        self.0.lock().expect("lock").clone()
    }
}

#[test]
fn a_voice_the_store_installs_after_the_service_was_made_is_spoken_with_at_the_next_request() {
    let root =
        crate::test_isolation::temp_dir().join(format!("canoa-assist-late-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).expect("folder");
    let program = super::say_tests::piper_copy(&root);
    let voices = program
        .parent()
        .and_then(Path::parent)
        .expect("copy")
        .join("voices");
    let home = home("assist-late", &[], None, "");
    let late = Arc::new(LateVoice(std::sync::Mutex::new(None)));
    let reach = VoiceReach::new(&home.layers, &home.root, None)
        .with_store_voices(Arc::clone(&late) as Arc<dyn StoreVoices>);
    let assist = Assist::new(
        crate::assist::voice_tables::backends_from(&home.layers, &reach),
        indexmap::IndexMap::new(),
        Duration::from_secs(60),
    );
    let ask = |assist: &Assist| {
        let mut request = SpeakRequest::new("Hello. Goodbye.");
        request.voice = Some("en_US-ljspeech-medium".to_owned());
        assist.speak(&canoa::network::current(), "say:piper", request, LONG)
    };
    // Nothing installed when the service was made, so the Store's voice does not serve.
    ask(&assist).expect_err("an uninstalled voice is not asked");
    // The program is installed afterwards: the service already made speaks with it.
    let mut settings = serde_json::Map::new();
    settings.insert("program".to_owned(), json!(program.to_string_lossy()));
    settings.insert("voices_dir".to_owned(), json!(voices.to_string_lossy()));
    *late.0.lock().expect("lock") = Some(ProviderTable {
        provider: Some("speech_say_piper".to_owned()),
        settings,
        ..ProviderTable::default()
    });
    let done = ask(&assist).expect("spoken with the voice installed since");
    assert_eq!(done.backend, "say:piper");
    assert!(!done.value.audio.data.0.is_empty());
    for path in [&root, &home.root] {
        let _ = fs::remove_dir_all(path);
    }
}
