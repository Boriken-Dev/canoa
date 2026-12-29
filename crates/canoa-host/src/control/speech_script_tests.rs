//! The `speech_command` provider that ships in the host as a script, run through the `speech_provider` kind against a stand-in
//! program, and the tables of canoa.cfg that name a library or a source of their own.
#![allow(
    clippy::err_expect,
    reason = "the object a recording opens is not Debug, which expect_err needs"
)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use canoa::speech::{AudioFormat, OPUS, OpenRequest, SpeechProvider, SpeechSession, VoiceProfile};
use coqui_acp_api::ProcessSpawner as _;
use coqui_acp_api::guatiao::Status;
use coqui_acp_api::guatiao::library::Object;
use serde_json::{Value, json};

use crate::speech_scripts;

fn standin() -> String {
    let exe = std::env::current_exe().expect("test path");
    let debug = exe
        .ancestors()
        .skip(1)
        .find(|dir| dir.join("examples").is_dir())
        .expect("a test binary is under target/<profile>");
    let path = debug
        .join("examples")
        .join(format!("speech_standin{}", std::env::consts::EXE_SUFFIX));
    assert!(
        path.is_file(),
        "build the examples first: cargo build -p canoa-host --examples"
    );
    path.to_string_lossy().into_owned()
}

fn spawner() -> Object<dyn coqui_acp_api::ProcessSpawner> {
    coqui_acp_harness::LocalSpawner::new().into_object()
}

/// The provider `speech_command`, built from `settings` through the registry the host keeps its scripts in.
fn built(settings: &Value) -> Result<Arc<dyn SpeechProvider>, String> {
    let registry = speech_scripts::bundled()?;
    let found = speech_scripts::described::<dyn SpeechProvider>(&registry)
        .into_iter()
        .find(|each| each.id == "speech_command")
        .ok_or("the host offers no speech_command")?;
    let offer = registry
        .offer::<dyn SpeechProvider>(&found.key)
        .ok_or("gone")?
        .map_err(|_| "not a speech provider".to_owned())?;
    let value = speech_scripts::to_guatiao(settings)?;
    let made = offer
        .instantiate(&value)
        .map_err(|error| error.to_string())?;
    Ok(Arc::new(made))
}

fn command(args: &[&str]) -> Arc<dyn SpeechProvider> {
    built(&json!({"program": standin(), "args": args})).expect("a provider")
}

fn pcm_second() -> Vec<u8> {
    vec![0_u8; 32_000]
}

fn open_with(
    provider: &Arc<dyn SpeechProvider>,
    request: OpenRequest,
) -> Object<dyn SpeechSession> {
    provider
        .open(request, spawner(), &crate::reach::host())
        .expect("the recording opens")
}

fn open(provider: &Arc<dyn SpeechProvider>) -> Object<dyn SpeechSession> {
    open_with(provider, OpenRequest::new(AudioFormat::pcm(16_000)))
}

#[test]
fn a_command_answers_its_text_for_any_audio() {
    let session = open(&command(&["fixed"]));
    for _ in 0..3 {
        session.push(&pcm_second()).expect("a chunk is taken");
    }
    assert_eq!(
        session.finish().expect("answers").text,
        "the quick brown fox"
    );
}

#[test]
fn a_command_gets_a_wav_stream_or_the_samples_alone() {
    let wav = open(&command(&["echo", "a", "b"]));
    wav.push(&pcm_second()).expect("taken");
    assert_eq!(
        wav.finish().expect("answers").text,
        "a b bytes=32044 riff=true"
    );

    let samples = built(&json!({"program": standin(), "args": ["echo"], "input": "pcm"}))
        .expect("a provider");
    let session = open(&samples);
    session.push(&pcm_second()).expect("taken");
    assert_eq!(
        session.finish().expect("answers").text,
        "bytes=32000 riff=false"
    );
}

#[test]
fn a_command_is_told_the_hints_in_its_arguments_and_its_environment() {
    let mut request = OpenRequest::new(AudioFormat::pcm(16_000));
    request.hints.language = Some("es".to_owned());
    request.hints.vocabulary = vec!["Canoa".to_owned(), "Guatiao".to_owned()];
    let mut profile = VoiceProfile::default();
    profile.voice = Some("female".to_owned());
    request.hints.profile = Some(profile);
    let session = open_with(&command(&["env"]), request.clone());
    assert_eq!(
        session.finish().expect("answers").text,
        "LANGUAGE=es;VOCABULARY=Canoa, Guatiao;ACCENT=;VOICE=female"
    );
    let session = open_with(
        &command(&["echo", "{language}/{rate}/{channels}/{voice}"]),
        request,
    );
    assert!(
        session
            .finish()
            .expect("answers")
            .text
            .starts_with("es/16000/1/female bytes=44")
    );
}

#[test]
fn a_language_code_is_the_primary_subtag_and_a_fallback_stands_in_for_a_language_nobody_said() {
    let mut said = OpenRequest::new(AudioFormat::pcm(16_000));
    said.hints.language = Some("es-PR".to_owned());
    let session = open_with(&command(&["echo", "{language_code|auto}"]), said);
    assert!(session.finish().expect("answers").text.starts_with("es "));

    let unsaid = OpenRequest::new(AudioFormat::pcm(16_000));
    let session = open_with(&command(&["echo", "{language_code|auto}"]), unsaid);
    assert!(session.finish().expect("answers").text.starts_with("auto "));
}

#[test]
fn a_name_that_is_not_one_and_an_open_brace_are_left_as_written() {
    let session = open(&command(&["echo", "{nope|x}", "{language", "{}", "plain"]));
    assert!(
        session
            .finish()
            .expect("answers")
            .text
            .starts_with("{nope|x} {language {} plain bytes=")
    );
}

#[test]
fn a_command_that_shows_text_while_the_person_speaks_answers_partials() {
    let provider = built(&json!({"program": standin(), "args": ["grow"], "partials": true}))
        .expect("a provider");
    assert!(provider.describe().expect("described").partials);
    let session = open(&provider);
    let deadline = Instant::now() + Duration::from_secs(120);
    // What a push answers is the text when it changed since the last, so the first push may be the one that has it.
    let mut shown = session.push(&pcm_second()).expect("taken").partial;
    let partial = loop {
        if let Some(text) = shown.take() {
            break text;
        }
        assert!(Instant::now() < deadline, "no partial text came");
        std::thread::sleep(Duration::from_millis(20));
        shown = session.push(&[]).expect("taken").partial;
    };
    let last = session.finish().expect("answers");
    assert!(last.text.ends_with("32044"), "{}", last.text);
    // The program prints how much it has read at each read, so what was shown while speaking is the start of the final text.
    assert!(last.text.starts_with(&partial), "{partial} / {}", last.text);
}

#[test]
fn a_command_that_fails_says_why() {
    let session = open(&command(&["fail"]));
    let said = session
        .finish()
        .err()
        .expect("the command failed")
        .message
        .to_string();
    assert!(
        said.contains("exited with 3") && said.contains("boom"),
        "{said}"
    );
}

#[test]
fn a_command_that_cannot_start_is_refused_at_open() {
    let request = OpenRequest::new(AudioFormat::pcm(16_000));
    let provider = built(&json!({"program": "a-program-that-is-not-here"})).expect("a provider");
    let error = provider
        .open(request.clone(), spawner(), &crate::reach::host())
        .err()
        .expect("refused");
    assert!(error.message.to_string().contains("could not start"));
    let blank = built(&json!({"program": " "})).expect("a provider");
    assert!(
        blank
            .open(request, spawner(), &crate::reach::host())
            .is_err()
    );
}

#[test]
fn a_command_that_does_not_finish_is_stopped() {
    let provider = built(&json!({"program": standin(), "args": ["hang"], "timeout_seconds": 1}))
        .expect("a provider");
    let session = open(&provider);
    let started = Instant::now();
    let error = session.finish().err().expect("it did not finish");
    assert!(error.message.to_string().contains("did not finish"));
    assert!(started.elapsed() < Duration::from_secs(10));
}

#[test]
fn a_cancelled_recording_ends_its_program() {
    let session = open(&command(&["hang"]));
    let started = Instant::now();
    session.cancel().expect("cancelled");
    assert!(
        session.finish().is_err(),
        "a cancelled recording answers nothing"
    );
    assert!(started.elapsed() < Duration::from_secs(10));
}

/// A recording that waits for its program to end, a stand-in that leaves a byte in `beat` every 50 ms for ten minutes unless it
/// is ended first.
fn waiting_for_a_program(beat: &std::path::Path) -> Arc<Object<dyn SpeechSession>> {
    let provider = built(&json!({
        "program": standin(),
        "args": ["beat", beat.to_string_lossy()],
        "timeout_seconds": 600,
    }))
    .expect("a provider");
    Arc::new(open(&provider))
}

fn beats(beat: &std::path::Path) -> u64 {
    std::fs::metadata(beat).map_or(0, |meta| meta.len())
}

#[test]
fn a_cancel_reaches_a_recording_whose_finish_waits_and_ends_its_program() {
    let beat = std::env::temp_dir().join(format!("canoa-speech-beat-{}", std::process::id()));
    let _ = std::fs::remove_file(&beat);
    let session = waiting_for_a_program(&beat);
    let finishing = {
        let session = Arc::clone(&session);
        std::thread::spawn(move || {
            let error = session
                .finish()
                .err()
                .expect("a cancelled recording answers nothing");
            error.message.to_string()
        })
    };
    // The program runs, and `finish` is waiting for it to end.
    let until = Instant::now() + Duration::from_secs(120);
    while beats(&beat) < 3 {
        assert!(Instant::now() < until, "the program never started");
        std::thread::sleep(Duration::from_millis(20));
    }
    std::thread::sleep(Duration::from_millis(200));

    // Another provider's calls are answered while that one waits: a call into the script engine and a whole recording. Had they
    // waited behind it, it would have ended first, since nothing but the cancel below ends it before its own long time to finish.
    let other = command(&["fixed"]);
    other.describe().expect("described");
    let recording = open(&other);
    recording.push(&pcm_second()).expect("taken");
    assert_eq!(
        recording.finish().expect("answers").text,
        "the quick brown fox"
    );
    assert!(!finishing.is_finished(), "the calls waited for the finish");

    // And a cancel of the waiting one reaches it, which is what it says it ended for.
    session.cancel().expect("cancelled");
    let said = finishing.join().expect("the finish ended");
    assert!(said.contains("cancelled"), "{said}");
    std::thread::sleep(Duration::from_millis(300));
    let kept = beats(&beat);
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(beats(&beat), kept, "the program went on after the cancel");
    let _ = std::fs::remove_file(&beat);
}

/// Whether this is a process the test `name` has to itself, where the process's CPU time is that test's work and nothing else's. In
/// any other process, runs the test again in one and checks that it passed there.
fn in_a_process_of_its_own(name: &str) -> bool {
    const OWN: &str = "CANOA_TEST_OWN_PROCESS";
    if std::env::var_os(OWN).is_some_and(|own| own == name) {
        return true;
    }
    let module = module_path!()
        .split_once("::")
        .map_or("", |(_, within)| within);
    let ran = std::process::Command::new(std::env::current_exe().expect("this test's program"))
        .args(["--exact", &format!("{module}::{name}"), "--nocapture"])
        .env(OWN, name)
        .output()
        .expect("the test runs again");
    let said = String::from_utf8_lossy(&ran.stdout);
    assert!(
        ran.status.success() && said.contains("test result: ok. 1 passed"),
        "{said}\n{}",
        String::from_utf8_lossy(&ran.stderr)
    );
    false
}

/// What the recording of `command` answers, held to the work reading it may cost. The script engine runs one call at a time, so
/// reading a long answer holds every other speech call: the engine's own decoding of 4 MiB takes well under a second of CPU, a
/// script's, a byte at a time, 4 s and more.
fn answered_cheaply(mode: &str) -> canoa::speech::Transcript {
    let session = open(&command(&[mode]));
    let used = crate::usage_splice::own_cpu_ms;
    let before = used().expect("this process's CPU time");
    let answer = session.finish().expect("answers");
    let spent = used().expect("this process's CPU time") - before;
    println!("reading the answer took {spent} ms of CPU");
    assert!(spent < 3_000, "reading the answer took {spent} ms of CPU");
    answer
}

#[test]
fn a_command_s_output_is_kept_only_up_to_a_bound() {
    if !in_a_process_of_its_own("a_command_s_output_is_kept_only_up_to_a_bound") {
        return;
    }
    let answer = answered_cheaply("flood");
    assert_eq!(answer.text.len(), 4 << 20);
    assert!(answer.front_matter.to_string().contains("output_truncated"));
}

#[test]
fn a_command_s_long_text_that_is_not_ascii_is_read_with_little_work() {
    if !in_a_process_of_its_own("a_command_s_long_text_that_is_not_ascii_is_read_with_little_work")
    {
        return;
    }
    let answer = answered_cheaply("flood_utf8");
    // 4 MiB is 419 430 whole units of ñ, 日, 😀 and a, then ñ and the first two bytes of 日, which read as one replacement.
    assert!(answer.text.starts_with("ñ日😀a"));
    assert_eq!(answer.text.chars().count(), 419_430 * 4 + 2);
    assert!(answer.text.ends_with(char::REPLACEMENT_CHARACTER));
}

#[test]
fn a_command_s_text_that_is_not_ascii_is_read_whole() {
    let session = open(&command(&["echo", "ñandú", "日本語", "😀"]));
    assert!(
        session
            .finish()
            .expect("answers")
            .text
            .starts_with("ñandú 日本語 😀 bytes=")
    );
}

#[test]
fn a_command_refuses_a_format_it_does_not_read_and_says_which_it_does() {
    let request = OpenRequest::new(AudioFormat::new(OPUS, 48_000));
    let error = command(&["fixed"])
        .open(request, spawner(), &crate::reach::host())
        .err()
        .expect("refused");
    assert_eq!(error.status, Status::GUATIAO_ERR_UNSUPPORTED);
    assert!(error.message.to_string().contains("pcm_s16le"));
}

#[test]
fn a_command_describes_itself_and_what_it_uses() {
    let info = command(&["fixed"]).describe().expect("described");
    assert_eq!(info.title, "Command");
    assert_eq!(info.encodings, ["pcm_s16le"]);
    assert!(info.hints.contains(&"profile".to_owned()) && !info.partials);
}

#[test]
fn settings_the_schema_does_not_name_are_refused_and_a_program_is_needed() {
    assert!(built(&json!({"program": "x", "nonsense": 1})).is_err());
    assert!(built(&json!({})).is_err());
}

#[test]
fn the_kind_is_offered_with_its_schema_and_form_for_a_settings_screen_to_draw() {
    let registry = speech_scripts::bundled().expect("registry");
    let all = speech_scripts::described::<dyn SpeechProvider>(&registry);
    let command = all
        .iter()
        .find(|each| each.id == "speech_command")
        .expect("offered");
    assert_eq!(command.title, "Command");
    assert_eq!(
        command.description,
        "Runs a program that reads audio and writes text"
    );
    let schema = command.schema.doc().expect("a schema");
    assert_eq!(schema.required(), ["program"]);
    let input = schema.property("input").expect("input");
    assert_eq!(
        crate::forms::json_of(input.extra("default").expect("a default")),
        Ok(json!("wav"))
    );
    assert_eq!(
        command.form.json()["fields"]["program"]["placeholder"],
        "whisper-cli"
    );
}
