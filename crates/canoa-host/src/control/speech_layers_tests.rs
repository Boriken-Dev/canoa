//! The `[speech.NAME]` and `[say.NAME]` tables of every layer of canoa.cfg (the installed copy, the system's file, the person's own)
//! are listed and used together; a table of the same name in a higher layer replaces a lower one whole, `enabled = false` hides it,
//! and every write goes to the person's own file alone.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use canoa::sdk::{Audio, SpeakRequest, TranscribeRequest};
use serde_json::{Value, json};

use super::files::{Files, UploadLimits};
use super::say::Say;
use super::speech::Speech;
use super::speech_lend_tests::standin;
use super::speech_offers::Lend;
use super::*;
use crate::assist::Assist;
use crate::config::{Config, Layers};

const LONG: Duration = Duration::from_secs(10);

/// Three files of one host, lowest first, each holding what its text says.
struct Rig {
    root: PathBuf,
    installed: PathBuf,
    system: PathBuf,
    own: PathBuf,
}

impl Rig {
    fn new(name: &str, installed: &str, system: &str, own: &str) -> Self {
        static NEXT: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, core::sync::atomic::Ordering::SeqCst);
        let root = crate::test_isolation::temp_dir().join(format!(
            "canoa-voice-layers-{name}-{}-{n}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("a folder");
        let rig = Self {
            installed: root.join("installed.cfg"),
            system: root.join("system.cfg"),
            own: root.join("canoa.cfg"),
            root,
        };
        fs::write(&rig.installed, installed).expect("installed");
        fs::write(&rig.system, system).expect("system");
        fs::write(&rig.own, own).expect("own");
        rig
    }

    fn layers(&self) -> Layers {
        Layers::from_files(vec![
            self.installed.clone(),
            self.system.clone(),
            self.own.clone(),
        ])
    }

    fn files(&self) -> Files {
        Files::new(
            Some(self.root.clone()),
            Vec::new(),
            Some(self.own.clone()),
            None,
            UploadLimits::default(),
        )
        .with_store(Arc::new(crate::config_store::FileStore::of(&self.layers())))
    }

    /// The service of these files as they are now.
    fn assist(&self) -> Arc<Assist> {
        let layers = self.layers();
        let config = Config::load_layers(&layers).expect("canoa.cfg");
        Assist::of(&config, None).fresh(&config, Some((&layers, &self.root)), None)
    }

    fn bytes(&self) -> [Vec<u8>; 2] {
        [&self.installed, &self.system].map(|file| fs::read(file).expect("a file"))
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn backend_ids(assist: &Assist) -> Vec<String> {
    assist
        .backends()
        .iter()
        .map(|backend| backend.id().to_owned())
        .collect()
}

fn recording() -> TranscribeRequest {
    TranscribeRequest::new(Audio::pcm(16_000, vec![0; 32_000]))
}

fn recognizer(url: &str, extra: &str) -> String {
    format!(
        "provider = \"speech_endpoint\"\nurl = \"{url}/v1/audio/transcriptions\"\nmodel = \"m\"\n{extra}"
    )
}

fn voice(url: &str, extra: &str) -> String {
    format!("provider = \"speech_say_endpoint\"\nurl = \"{url}/v1/audio/speech\"\n{extra}")
}

#[test]
fn a_speech_table_of_the_installed_layer_and_a_say_table_of_the_system_layer_are_listed_and_used() {
    let (heard, received) = standin("200 OK", r#"{"text":" from the installed copy "}"#, |_| {});
    let rig = Rig::new(
        "use",
        &format!("[speech.office]\n{}", recognizer(&heard, "")),
        &format!("[say.hall]\n{}", voice(&heard, "models = [\"tts\"]\n")),
        "",
    );
    let assist = rig.assist();
    let ids = backend_ids(&assist);
    assert!(ids.contains(&"speech:office".to_owned()), "{ids:?}");
    assert!(ids.contains(&"say:hall".to_owned()), "{ids:?}");
    let done = assist
        .transcribe(
            &canoa::network::current(),
            "speech:office",
            recording(),
            LONG,
        )
        .expect("the installed copy's table serves");
    assert_eq!(done.value.text, "from the installed copy");
    assert!(received.recv_timeout(Duration::from_secs(5)).is_ok());
    // The voice of the system's file is a backend that speaks, though nothing listens at its address now.
    assert!(
        assist
            .speak(
                &canoa::network::current(),
                "say:hall",
                SpeakRequest::new("Hello."),
                LONG
            )
            .is_err()
    );
}

#[test]
fn a_table_of_the_persons_own_file_replaces_the_lower_one_whole_and_enabled_false_hides_it() {
    let (installed_end, installed_got) = standin("200 OK", r#"{"text":"installed"}"#, |_| {});
    let (own_end, own_got) = standin("200 OK", r#"{"text":"own"}"#, |_| {});
    let rig = Rig::new(
        "replace",
        &format!(
            "[speech.office]\n{}",
            recognizer(&installed_end, "api_key = \"installed-secret\"\n")
        ),
        &format!("[say.hall]\n{}", voice(&installed_end, "")),
        &format!("[speech.office]\n{}", recognizer(&own_end, "")),
    );
    let done = rig
        .assist()
        .transcribe(
            &canoa::network::current(),
            "speech:office",
            recording(),
            LONG,
        )
        .expect("transcribed");
    assert_eq!(done.value.text, "own", "the person's table replaces it");
    let head = own_got
        .recv_timeout(Duration::from_secs(5))
        .expect("the own address was asked")
        .head;
    assert!(
        !head.contains("installed-secret"),
        "no key of the lower table meets the person's: {head}"
    );
    assert!(
        installed_got.try_recv().is_err(),
        "the lower address was not asked"
    );

    // Off in the person's file, the lower voice is not offered.
    fs::write(&rig.own, "[say.hall]\nenabled = false\n").expect("own");
    let ids = backend_ids(&rig.assist());
    assert!(!ids.contains(&"say:hall".to_owned()), "{ids:?}");
    assert!(ids.contains(&"speech:office".to_owned()), "{ids:?}");
    fs::write(&rig.own, "[speech.office]\nenabled = false\n").expect("own");
    let ids = backend_ids(&rig.assist());
    assert!(!ids.contains(&"speech:office".to_owned()), "{ids:?}");
    assert!(ids.contains(&"say:hall".to_owned()), "{ids:?}");
}

#[test]
fn the_pages_list_each_table_with_the_layer_that_gives_it_and_never_a_secret_of_a_lower_file() {
    let rig = Rig::new(
        "listed",
        &format!(
            "[speech.office]\n{}",
            recognizer("http://127.0.0.1:9", "api_key = \"installed-secret\"\n")
        ),
        &format!("[say.hall]\n{}", voice("http://127.0.0.1:9", "")),
        &format!("[speech.mine]\n{}", recognizer("http://127.0.0.1:9", "")),
    );
    let files = rig.files();
    let layers = rig.layers();
    let lend = Lend::from(&layers, &rig.root, None);
    let listed = Speech::default()
        .call(
            &Caller::Owner,
            &files,
            &lend,
            "speech/providers",
            &json!({}),
        )
        .expect("providers");
    let text = listed.to_string();
    assert!(!text.contains("installed-secret"), "{text}");
    let rows = listed["providers"].as_array().expect("rows");
    let row = |name: &str| rows.iter().find(|row| row["name"] == name).cloned();
    let office = row("office").expect("the installed copy's table is listed");
    assert!(
        office["layer"]
            .as_str()
            .is_some_and(|layer| layer.contains("installed.cfg")),
        "{office}"
    );
    assert!(row("mine").expect("own")["layer"].is_null());
    let voices = Say::default()
        .call(
            &Caller::Owner,
            &files,
            &lend,
            None,
            "speech/voices",
            &json!({}),
        )
        .expect("voices");
    let hall = voices["providers"]
        .as_array()
        .expect("rows")
        .iter()
        .find(|row| row["name"] == "hall")
        .cloned()
        .expect("the system's voice is listed");
    assert!(
        hall["layer"]
            .as_str()
            .is_some_and(|layer| layer.contains("system.cfg")),
        "{hall}"
    );
    assert_eq!(hall["builtin"], false);
}

#[test]
fn a_write_reaches_the_persons_own_file_and_leaves_the_lower_files_as_they_were() {
    let rig = Rig::new(
        "write",
        &format!(
            "[speech.office]\n{}",
            recognizer("http://127.0.0.1:9", "api_key = \"installed-secret\"\n")
        ),
        &format!(
            "[say.hall]\n{}\n[say.annex]\n{}",
            voice("http://127.0.0.1:9", ""),
            voice("http://127.0.0.1:9", "")
        ),
        "",
    );
    let before = rig.bytes();
    let files = rig.files();
    let layers = rig.layers();
    let lend = Lend::from(&layers, &rig.root, None);
    let speech = Speech::default();
    let say = Say::default();

    // Saving a table of a lower layer's name writes the person's own, which replaces it.
    let saved = speech
        .call(
            &Caller::Owner,
            &files,
            &lend,
            "speech/configure",
            &json!({"name": "office", "provider": "speech_endpoint", "settings": {"url": "http://127.0.0.1:9/v1/audio/transcriptions", "model": "mine"}}),
        )
        .expect("saved");
    assert_eq!(saved["name"], "office", "{saved}");
    // Taking out a table only a lower layer gives turns it off in the person's file.
    say.call(
        &Caller::Owner,
        &files,
        &lend,
        None,
        "speech/say_configure",
        &json!({"name": "hall", "remove": true}),
    )
    .expect("turned off");

    assert_eq!(rig.bytes(), before, "a lower file is never written");
    let own = fs::read_to_string(&rig.own).expect("own");
    assert!(own.contains("model = \"mine\""), "{own}");
    assert!(
        own.contains("[say.hall]") && own.contains("enabled = false"),
        "{own}"
    );
    assert!(!own.contains("installed-secret"), "{own}");

    // What the pages list now: the person's table over the installed one, and the system's voice off but the other still there.
    let listed: Value = speech
        .call(
            &Caller::Owner,
            &files,
            &lend,
            "speech/providers",
            &json!({}),
        )
        .expect("providers");
    let office = listed["providers"]
        .as_array()
        .expect("rows")
        .iter()
        .find(|row| row["name"] == "office")
        .cloned()
        .expect("office");
    assert!(office["layer"].is_null(), "now the person's: {office}");
    assert_eq!(office["settings"]["model"], "mine");
    let voices = say
        .call(
            &Caller::Owner,
            &files,
            &lend,
            None,
            "speech/voices",
            &json!({}),
        )
        .expect("voices");
    let names: Vec<&str> = voices["providers"]
        .as_array()
        .expect("rows")
        .iter()
        .filter_map(|row| row["name"].as_str())
        .collect();
    assert!(
        names.contains(&"hall"),
        "turned off, it stays listed so it can be turned on: {names:?}"
    );
    assert!(names.contains(&"annex"), "{names:?}");
}

#[test]
fn a_lower_layers_relative_paths_are_taken_from_the_folder_of_its_own_file() {
    let rig = Rig::new("paths", "", "", "");
    let folder = rig.root.join("admin");
    fs::create_dir_all(&folder).expect("a folder");
    let installed = folder.join("installed.cfg");
    let table = "provider = \"speech_say_piper\"\nlibrary = \"voice.dll\"\nprogram = \"bin/piper\"\nvoices_dir = \"voices\"\n";
    fs::write(&installed, format!("[say.admin]\n{table}")).expect("installed");
    fs::write(&rig.own, format!("[say.mine]\n{table}[say.bare]\nprovider = \"speech_say_command\"\nprogram = \"espeak-ng\"\n"))
        .expect("own");
    let layers = Layers::from_files(vec![installed, rig.own.clone()]);
    let tables = crate::assist::voice_tables::tables_over(&layers, "say");
    let text = |name: &str, key: &str| {
        tables
            .iter()
            .find(|each| each.name == name)
            .and_then(|each| each.table.get(key))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    // The administrator's paths are beside the administrator's file; the person's own stay as written, for their own folder.
    assert_eq!(
        PathBuf::from(text("admin", "library")),
        std::path::absolute(folder.join("voice.dll")).expect("absolute")
    );
    assert_eq!(
        PathBuf::from(text("admin", "program")),
        std::path::absolute(folder.join("bin/piper")).expect("absolute")
    );
    assert_eq!(
        PathBuf::from(text("admin", "voices_dir")),
        std::path::absolute(folder.join("voices")).expect("absolute")
    );
    assert_eq!(text("mine", "library"), "voice.dll");
    // A program named with no folder is found on the path as ever.
    assert_eq!(text("bare", "program"), "espeak-ng");
}

fn rows_of(answer: &Value) -> Vec<Value> {
    answer["providers"].as_array().expect("rows").clone()
}

fn named(rows: &[Value], name: &str) -> Option<Value> {
    rows.iter().find(|row| row["name"] == name).cloned()
}

#[test]
fn a_table_of_another_layer_the_person_turned_off_is_listed_as_off_and_turned_on_again_without_writing_a_lower_file()
 {
    let rig = Rig::new(
        "off-on",
        &format!(
            "[speech.office]\n{}",
            recognizer("http://127.0.0.1:9", "api_key = \"installed-secret\"\n")
        ),
        &format!("[say.hall]\n{}", voice("http://127.0.0.1:9", "")),
        "[say.solo]\nprovider = \"speech_say_endpoint\"\nurl = \"http://127.0.0.1:9/v1/audio/speech\"\n",
    );
    let before = rig.bytes();
    let own_before = fs::read_to_string(&rig.own).expect("own");
    let files = rig.files();
    let layers = rig.layers();
    let lend = Lend::from(&layers, &rig.root, None);
    let speech = Speech::default();
    let say = Say::default();
    let ask_speech =
        |method: &str, params: Value| speech.call(&Caller::Owner, &files, &lend, method, &params);
    let ask_say = |method: &str, params: Value| {
        say.call(&Caller::Owner, &files, &lend, None, method, &params)
    };

    ask_speech(
        "speech/configure",
        json!({"name": "office", "remove": true}),
    )
    .expect("off");
    ask_say(
        "speech/say_configure",
        json!({"name": "hall", "remove": true}),
    )
    .expect("off");
    assert_eq!(
        fs::read_to_string(&rig.own)
            .expect("own")
            .matches("enabled = false")
            .count(),
        2
    );

    // Listed as off, with the layer that gives it and nothing that would start or reach it.
    let listed = ask_speech("speech/providers", json!({})).expect("providers");
    let office = named(&rows_of(&listed), "office").expect("office is still listed");
    assert_eq!(office["enabled"], false, "{office}");
    assert!(
        office["layer"]
            .as_str()
            .is_some_and(|layer| layer.contains("installed.cfg")),
        "{office}"
    );
    assert!(
        office.get("problem").is_none()
            && office
                .get("models")
                .is_none_or(|m| m.as_array().is_some_and(Vec::is_empty)),
        "{office}"
    );
    assert!(!listed.to_string().contains("installed-secret"));
    let voices = ask_say("speech/voices", json!({})).expect("voices");
    let hall = named(&rows_of(&voices), "hall").expect("hall is still listed");
    assert_eq!(hall["enabled"], false, "{hall}");
    assert!(
        hall.get("voices").is_none() && hall.get("problem").is_none(),
        "{hall}"
    );
    let one = ask_say("speech/voices", json!({"provider": "hall"})).expect("one");
    assert_eq!(rows_of(&one).len(), 1, "{one}");

    // It cannot be chosen: no backend, and a recording says it is off.
    let ids = backend_ids(&rig.assist());
    assert!(!ids.contains(&"speech:office".to_owned()), "{ids:?}");
    assert!(!ids.contains(&"say:hall".to_owned()), "{ids:?}");
    let refused = ask_speech("speech/open", json!({"provider": "office"})).expect_err("off");
    assert!(refused.1.contains("turned off"), "{refused:?}");

    // On again: the person's file is what it was, the lower files were never written.
    ask_speech(
        "speech/configure",
        json!({"name": "office", "enabled": true}),
    )
    .expect("on");
    ask_say(
        "speech/say_configure",
        json!({"name": "hall", "enabled": true}),
    )
    .expect("on");
    assert_eq!(fs::read_to_string(&rig.own).expect("own"), own_before);
    assert_eq!(rig.bytes(), before, "a lower file is never written");
    let listed = ask_speech("speech/providers", json!({})).expect("providers");
    let office = named(&rows_of(&listed), "office").expect("office");
    assert!(office.get("enabled").is_none(), "{office}");
    assert!(office["layer"].as_str().is_some(), "{office}");
    let ids = backend_ids(&rig.assist());
    assert!(ids.contains(&"speech:office".to_owned()), "{ids:?}");
    assert!(ids.contains(&"say:hall".to_owned()), "{ids:?}");

    // A person's own table that is off and has no lower one stays out of the list, as it always did.
    fs::write(&rig.own, "[say.solo]\nenabled = false\n").expect("own");
    let voices = ask_say("speech/voices", json!({})).expect("voices");
    assert!(named(&rows_of(&voices), "solo").is_none(), "{voices}");
}

#[test]
fn turning_on_a_table_that_says_more_than_off_removes_only_the_key() {
    let rig = Rig::new(
        "off-more",
        &format!("[speech.office]\n{}", recognizer("http://127.0.0.1:9", "")),
        "",
        &format!(
            "[speech.office]\nenabled = false\n{}",
            recognizer("http://127.0.0.1:9", "")
        ),
    );
    let files = rig.files();
    let layers = rig.layers();
    let lend = Lend::from(&layers, &rig.root, None);
    let speech = Speech::default();
    let listed = speech
        .call(
            &Caller::Owner,
            &files,
            &lend,
            "speech/providers",
            &json!({}),
        )
        .expect("providers");
    let office = named(&rows_of(&listed), "office").expect("listed");
    assert_eq!(office["enabled"], false, "{office}");
    speech
        .call(
            &Caller::Owner,
            &files,
            &lend,
            "speech/configure",
            &json!({"name": "office", "enabled": true}),
        )
        .expect("on");
    let own = fs::read_to_string(&rig.own).expect("own");
    assert!(!own.contains("enabled"), "{own}");
    assert!(
        own.contains("[speech.office]") && own.contains("model = \"m\""),
        "{own}"
    );
}
