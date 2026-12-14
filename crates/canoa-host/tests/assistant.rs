//! The assistant (`[host.assistant]`): `assistant/info` and `assistant/open` of the control channel, over real links to the real
//! `serve` with the fixture agent. The session is made once, answered again while it runs, found again after the host restarts
//! through the log a shared entry keeps, and made anew when that log is gone.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

mod linked;
mod support;

use std::time::{Duration, Instant};

use canoa_host::Link;
use linked::{Hosted, ask, entry};
use serde_json::{Value, json};
use support::{Scratch, quoted};

/// The entry of these tests: shared, and its agent answers `session/load`, so a session can be taken up again after a restart.
const SHARED: &str = "shared = true\nargs = [\"--reopens\"]";
/// The same, ended for being idle after a second by any session that is not the assistant's.
const SHORT_IDLE: &str = "shared = true\nargs = [\"--reopens\"]\nshared_idle_seconds = 1";

/// A host serving the shared fixture entry with `table` as `[host.assistant]` (nothing when it is empty), and `more` appended.
fn host_in(scratch: Scratch, table: &str, more: &str) -> Hosted {
    host_with(scratch, SHARED, table, more)
}

fn host_with(scratch: Scratch, shared: &str, table: &str, more: &str) -> Hosted {
    Hosted::start_in_setup(
        scratch,
        |dir| {
            let folder = quoted(&dir.join("assistant-folder").to_string_lossy());
            let mut text = entry("fixture", shared);
            text.push_str("[profiles.calm]\nmodel = \"small\"\n");
            text.push_str(more);
            if !table.is_empty() {
                text.push_str(&format!(
                    "[host.assistant]\n{}\n",
                    table.replace("FOLDER", &folder)
                ));
            }
            text
        },
        &[],
    )
}

fn host(table: &str, more: &str) -> Hosted {
    host_in(Scratch::new(), table, more)
}

fn call(link: &Link, id: u64, method: &str, params: Value) -> Result<Value, (i64, String)> {
    match ask(link, id, method, params) {
        Ok((result, _)) => Ok(result),
        Err(text) => {
            let code = text
                .split("\"code\":")
                .nth(1)
                .and_then(|rest| rest.split([',', '}']).next())
                .and_then(|code| code.trim().parse().ok())
                .unwrap_or(0);
            Err((code, text))
        }
    }
}

/// Waits until the shared session `session` is listed as running.
fn running(link: &Link, session: &str) -> bool {
    let until = Instant::now() + Duration::from_secs(30);
    let mut id = 1000;
    while Instant::now() < until {
        id += 1;
        let listed = call(link, id, "sessions/running", json!({})).expect("listed");
        if listed["sessions"]
            .as_array()
            .is_some_and(|rows| rows.iter().any(|row| row["session"] == session))
        {
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}

fn logs_kept(scratch: &Scratch) -> Vec<std::path::PathBuf> {
    std::fs::read_dir(scratch.0.join("home").join("shared_sessions"))
        .map(|files| files.flatten().map(|file| file.path()).collect())
        .unwrap_or_default()
}

/// Says one thing in the session as a client of the entry would, so that its log holds an update (a session nobody has spoken in
/// has none to load from).
fn talk(host: &Hosted, session: &str) {
    let client = host.local.open("fixture").expect("the entry");
    ask(
        &client,
        1,
        "initialize",
        json!({"protocolVersion": 1, "clientCapabilities": {}}),
    )
    .expect("initialized");
    let folder = host.scratch.0.join("assistant-folder");
    ask(
        &client,
        2,
        "session/load",
        json!({"sessionId": session, "cwd": folder.to_string_lossy(), "mcpServers": []}),
    )
    .expect("the session loads");
    ask(
        &client,
        3,
        "session/prompt",
        json!({"sessionId": session, "prompt": [{"type": "text", "text": "hello"}]}),
    )
    .expect("a turn");
}

/// Stops `host` and gives back the folder it ran in, to start another on.
fn stopped(host: Hosted) -> Scratch {
    host.stop();
    let Hosted { ended, scratch, .. } = host;
    let _ = ended.join();
    scratch
}

#[test]
fn a_host_with_no_assistant_says_so_and_names_the_table_to_add() {
    let host = host("", "");
    let link = host.local.open("@control").expect("the control channel");
    let info = call(&link, 1, "assistant/info", json!({})).expect("answered");
    assert_eq!(
        info,
        json!({"configured": false, "source": null, "preset": null})
    );
    let (code, text) = call(&link, 2, "assistant/open", json!({})).expect_err("refused");
    assert_eq!(code, -32002, "{text}");
    assert!(text.contains("[host.assistant]"), "{text}");
    host.stop();
}

#[test]
fn the_session_is_made_once_and_answered_again_while_it_runs() {
    let host = host(
        "entry = \"fixture\"\npreset = \"calm\"\nfolder = FOLDER",
        "",
    );
    let link = host.local.open("@control").expect("the control channel");
    let info = call(&link, 1, "assistant/info", json!({})).expect("answered");
    assert_eq!(
        info,
        json!({"configured": true, "source": "fixture", "preset": "calm"})
    );

    let first = call(&link, 2, "assistant/open", json!({})).expect("opened");
    assert_eq!(first["created"], true, "{first}");
    assert_eq!(first["source"], "fixture", "{first}");
    assert_eq!(first["preset"], "calm", "{first}");
    let folder = host.scratch.0.join("assistant-folder");
    assert_eq!(first["cwd"], folder.to_string_lossy().as_ref(), "{first}");
    let session = first["session_id"].as_str().expect("an id").to_owned();
    assert!(!session.is_empty());
    assert!(
        host.scratch.0.join("assistant-folder").is_dir(),
        "its folder is made"
    );
    assert!(running(&link, &session), "the session stays with the host");

    let again = call(&link, 3, "assistant/open", json!({})).expect("opened");
    assert_eq!(again["created"], false, "{again}");
    assert_eq!(again["session_id"], session, "{again}");
    assert_eq!(again["cwd"], first["cwd"], "{again}");

    let kept = std::fs::read_to_string(host.scratch.0.join("home").join("assistant.json"))
        .expect("assistant.json is kept in the home");
    assert!(kept.contains(&session), "{kept}");
    host.stop();
}

#[test]
fn two_opens_at_once_make_one_session() {
    let host = host("entry = \"fixture\"\nfolder = FOLDER", "");
    let answers: Vec<Value> = std::thread::scope(|scope| {
        let asking: Vec<_> = (0..2)
            .map(|_| {
                scope.spawn(|| {
                    let link = host.local.open("@control").expect("the control channel");
                    call(&link, 1, "assistant/open", json!({})).expect("opened")
                })
            })
            .collect();
        asking
            .into_iter()
            .map(|asked| asked.join().expect("answered"))
            .collect()
    });
    assert_eq!(
        answers[0]["session_id"], answers[1]["session_id"],
        "{answers:?}"
    );
    let created = answers
        .iter()
        .filter(|answer| answer["created"] == true)
        .count();
    assert_eq!(created, 1, "{answers:?}");
    host.stop();
}

#[test]
fn the_host_does_not_end_the_session_for_being_idle() {
    let host = host_with(
        Scratch::new(),
        SHORT_IDLE,
        "entry = \"fixture\"
folder = FOLDER",
        "",
    );
    let link = host.local.open("@control").expect("the control channel");
    let made = call(&link, 1, "assistant/open", json!({})).expect("opened");
    let session = made["session_id"].as_str().expect("an id").to_owned();
    assert!(running(&link, &session));
    // Nobody is attached; any other shared session of this entry would be ended after a second.
    std::thread::sleep(Duration::from_secs(4));
    assert!(
        running(&link, &session),
        "the assistant's session is still running"
    );
    let again = call(&link, 2, "assistant/open", json!({})).expect("opened");
    assert_eq!(again["created"], false, "{again}");
    assert_eq!(again["session_id"], session, "{again}");
    host.stop();
}

#[test]
fn an_ended_session_is_loaded_again_from_its_log_with_the_same_id() {
    let table = "entry = \"fixture\"
folder = FOLDER";
    let host = host_with(Scratch::new(), SHORT_IDLE, table, "");
    let link = host.local.open("@control").expect("the control channel");
    let made = call(&link, 1, "assistant/open", json!({})).expect("opened");
    assert_eq!(made["created"], true, "{made}");
    let session = made["session_id"].as_str().expect("an id").to_owned();
    assert!(running(&link, &session));
    talk(&host, &session);
    assert_eq!(logs_kept(&host.scratch).len(), 1, "the log is on disk");
    drop(link);

    let scratch = stopped(host);
    assert_eq!(
        logs_kept(&scratch).len(),
        1,
        "a host stopping leaves the log"
    );
    // Longer than the entry's idle time: the log of any other session would be taken for old.
    std::thread::sleep(Duration::from_secs(2));
    let host = host_with(scratch, SHORT_IDLE, table, "");
    let link = host.local.open("@control").expect("the control channel");
    let found = call(&link, 1, "assistant/open", json!({})).expect("opened");
    assert_eq!(found["created"], false, "{found}");
    assert_eq!(found["session_id"], session, "{found}");
    assert!(running(&link, &session), "it was loaded again, so it runs");
    host.stop();
}

#[test]
fn a_session_whose_log_is_gone_is_made_anew() {
    let table = "entry = \"fixture\"\nfolder = FOLDER";
    let host = host(table, "");
    let link = host.local.open("@control").expect("the control channel");
    let made = call(&link, 1, "assistant/open", json!({})).expect("opened");
    let old = made["session_id"].as_str().expect("an id").to_owned();
    assert!(running(&link, &old));
    talk(&host, &old);
    drop(link);

    let scratch = stopped(host);
    assert_eq!(logs_kept(&scratch).len(), 1, "there was a log to lose");
    for log in logs_kept(&scratch) {
        std::fs::remove_file(log).expect("the log removed");
    }
    let host = host_in(scratch, table, "");
    let link = host.local.open("@control").expect("the control channel");
    let anew = call(&link, 1, "assistant/open", json!({})).expect("opened");
    assert_eq!(anew["created"], true, "{anew}");
    // The fixture agent names every session alike, so what shows it is new is that it was made, not loaded.
    assert!(running(&link, anew["session_id"].as_str().expect("an id")));
    host.stop();
}

#[test]
fn a_role_gives_the_member_that_starts_the_session() {
    let host = host(
        "role = \"helper\"\nfolder = FOLDER",
        "[host.roles.helper]\nmembers = [{ agent = \"fixture\" }]\n",
    );
    let link = host.local.open("@control").expect("the control channel");
    let info = call(&link, 1, "assistant/info", json!({})).expect("answered");
    assert_eq!(
        info,
        json!({"configured": true, "source": "helper", "preset": null})
    );
    let made = call(&link, 2, "assistant/open", json!({})).expect("opened");
    assert_eq!(made["created"], true, "{made}");
    assert_eq!(made["source"], "helper", "{made}");
    assert_eq!(made["preset"], Value::Null, "{made}");
    let session = made["session_id"].as_str().expect("an id");
    assert!(running(&link, session));
    host.stop();
}
