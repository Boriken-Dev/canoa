//! The built `canoa serve --portal`: a host whose every entry and whose control channel are on sockets, reached only by the
//! portal's user, with a socket that introduces a browser's key.
#![cfg(unix)]
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

mod support;

use std::io::{Read, Write};
use std::os::unix::fs::MetadataExt as _;
use std::process::{Command, Stdio};
use std::time::Duration;

use canoa_host::pipe::{PipeName, Stream};
use coqui_transport_pipe::ReadTimeout as _;
use serde_json::{Value, json};
use support::{Host, Scratch, cwd, example, host_command, quoted, with_pipe_link};

/// A group this test's user is in, which a host for a portal needs to be told may have one.
fn my_group() -> String {
    let out = Command::new("id").arg("-Gn").output().expect("id runs");
    String::from_utf8_lossy(&out.stdout)
        .split_whitespace()
        .next()
        .expect("a group")
        .to_owned()
}

fn my_uid() -> u32 {
    std::fs::metadata("/proc/self").expect("proc").uid()
}

/// A host for a portal run by user `uid`, with an entry whose own file asks for a TCP address, and the directory of its sockets.
fn portal_host(uid: u32) -> (Host, std::path::PathBuf) {
    portal_host_with(uid, &[])
}

/// As [`portal_host`], with more arguments to `serve`.
fn portal_host_with(uid: u32, more: &[&str]) -> (Host, std::path::PathBuf) {
    let scratch = Scratch::new();
    let dir = scratch.0.join("run");
    std::fs::create_dir_all(&dir).expect("the folder the unit makes");
    let config = format!(
        "[host.agents.fixture]\nprogram = {}\nlisten = \"127.0.0.1:0\"\n",
        quoted(&example("stdio_agent", false).to_string_lossy()),
    );
    let uid = uid.to_string();
    let group = my_group();
    let mut args = vec![
        "--portal",
        dir.to_str().expect("utf-8"),
        "--portal-user",
        &uid,
        "--portal-group",
        &group,
    ];
    args.extend_from_slice(more);
    // One line for the entry, one for the control channel and one for each of the host's own sources (Claude, Codex, Antigravity,
    // Grok and Pi), which a host for a portal serves on sockets too.
    // The account's name is the last part of the folder, as the unit makes it.
    let host = Host::start_in_with(scratch, &config, 7, &args, &[("USER", "run".into())]);
    (host, dir)
}

/// One request to the introduction socket: a line of JSON, answered with a line of JSON.
fn ask(dir: &std::path::Path, request: &Value) -> Result<Value, String> {
    let name = PipeName::at(dir.join("portal.sock")).map_err(|error| error.to_string())?;
    let stream = Stream::connect(&name).map_err(|error| error.to_string())?;
    let mut stream = &stream;
    stream
        .write_all(format!("{request}\n").as_bytes())
        .map_err(|error| error.to_string())?;
    let mut answer = String::new();
    stream
        .read_to_string(&mut answer)
        .map_err(|error| error.to_string())?;
    serde_json::from_str(answer.trim()).map_err(|error| format!("{error}: {answer:?}"))
}

#[test]
fn every_entry_and_the_control_channel_are_on_sockets_whatever_the_file_asks() {
    let (host, dir) = portal_host(my_uid());
    let socket = dir.join("entries").join("fixture.sock");
    assert_eq!(host.url("fixture"), format!("unix:{}", socket.display()));
    assert!(
        host.urls.values().all(|url| url.starts_with("unix:")),
        "{:?}",
        host.urls
    );
    assert!(socket.exists());
    assert!(dir.join("control.sock").exists());
    assert!(dir.join("portal.sock").exists());
    let index = ask(&dir, &json!({"op": "index"})).expect("the introduction socket answers");
    assert_eq!(index["peer"], host.peer.to_string().as_str());
    let entries = index["entries"].as_array().expect("entries");
    assert!(entries.iter().any(|entry| entry["name"] == "fixture"));
    assert!(
        entries.iter().all(|entry| entry.get("url").is_none()),
        "{index}"
    );
    assert!(entries.iter().any(|entry| entry["kind"] == "control"));
    // The host's own sources are entries like the others: a program the Store installs is one the page can start.
    for name in ["Claude", "Codex"] {
        let one = entries
            .iter()
            .find(|entry| entry["name"] == name)
            .expect(name);
        assert!(one.get("local").is_none(), "{one}");
        assert!(host.url(name).starts_with("unix:"), "{name}");
    }
}

#[test]
fn a_key_that_waits_is_accepted_through_the_introduction_socket_and_then_runs_a_turn_and_the_control_channel()
 {
    let (host, dir) = portal_host(my_uid());
    let listen = host.url("fixture").to_owned();
    let control = format!("unix:{}", dir.join("control.sock").display());
    let key = support::key();
    // Introduced before it has connected: nothing is waiting, so nothing is accepted.
    let early = ask(
        &dir,
        &json!({"op": "accept", "peer": key.peer_id().to_string()}),
    )
    .expect("answered");
    assert!(early.get("error").is_some(), "{early}");
    let refused = with_pipe_link(&listen, &key, host.peer, |rpc| rpc.initialize());
    assert!(!matches!(refused, Ok(Ok(_))), "{refused:?}");
    let accepted = ask(
        &dir,
        &json!({"op": "accept", "peer": key.peer_id().to_string()}),
    )
    .expect("answered");
    assert_eq!(accepted["ok"], true, "{accepted}");
    let work = cwd(&host.scratch);
    let text = with_pipe_link(&listen, &key, host.peer, |rpc| {
        rpc.initialize()?;
        let session = rpc.request("session/new", json!({"cwd": work, "mcpServers": []}))?;
        rpc.prompt(session["sessionId"].as_str().expect("an id"), "hello")
    })
    .expect("an introduced key is served")
    .expect("the turn ends");
    assert_eq!(text, "echo: hello");
    // On the control channel every paired key is the user's own browser: it holds the page grants, with no entry for it in canoa.cfg.
    let ledger = with_pipe_link(&control, &key, host.peer, |rpc| {
        rpc.request("ledger/list", json!({}))
    })
    .expect("the key reaches the control channel");
    assert!(ledger.is_ok(), "{ledger:?}");
    let folders = with_pipe_link(&control, &key, host.peer, |rpc| {
        rpc.request("fs/list", json!({}))
    })
    .expect("the key reaches the control channel");
    assert!(folders.is_ok(), "{folders:?}");
    let revoked = ask(
        &dir,
        &json!({"op": "revoke", "peer": key.peer_id().to_string()}),
    )
    .expect("answered");
    assert_eq!(revoked["ok"], true);
    let after = with_pipe_link(&listen, &key, host.peer, |rpc| rpc.initialize());
    assert!(!matches!(after, Ok(Ok(_))), "{after:?}");
}

#[test]
fn a_connection_from_any_user_but_the_portals_is_closed_before_a_byte_is_read() {
    // The host takes the portal to be user 0, or user 1 when this test is root: the connection here is from another user.
    let other = if my_uid() == 0 { 1 } else { 0 };
    let (host, dir) = portal_host(other);
    for path in [
        dir.join("portal.sock"),
        dir.join("entries").join("fixture.sock"),
        dir.join("control.sock"),
    ] {
        let name = PipeName::at(&path).expect("a name");
        let stream = Stream::connect(&name).expect("the socket's mode lets any user connect");
        let mut stream = &stream;
        let _ = stream.write_all(b"{\"op\":\"index\"}\n");
        let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
        let mut answer = Vec::new();
        let _ = stream.read_to_end(&mut answer);
        assert!(
            answer.is_empty(),
            "{path:?} answered another user: {answer:?}"
        );
    }
    let key = support::key();
    let listen = host.url("fixture").to_owned();
    let refused = with_pipe_link(&listen, &key, host.peer, |rpc| rpc.initialize());
    assert!(!matches!(refused, Ok(Ok(_))), "{refused:?}");
    // And what that user did not ask for is not done: the key never became waiting, so it could not have been accepted.
    let listed = host.command(&["peers", "--format", "json"]);
    assert!(!String::from_utf8_lossy(&listed.stdout).contains(&key.peer_id().to_string()));
}

/// Runs `serve --portal` on a folder the test made, with the given `USER` and extra arguments; the status it ends with.
fn refused_portal(user: &str, extra: &[&str]) -> (Option<i32>, bool) {
    let mut words = vec!["--portal-group".to_owned(), my_group()];
    words.extend(extra.iter().map(|word| (*word).to_owned()));
    refused_with(user, &words)
}

/// As [`refused_portal`] with exactly these groups named.
fn refused_portal_in(user: &str, groups: &[&str]) -> (Option<i32>, bool) {
    let words: Vec<String> = groups
        .iter()
        .flat_map(|group| ["--portal-group".to_owned(), (*group).to_owned()])
        .collect();
    refused_with(user, &words)
}

fn refused_with(user: &str, extra: &[String]) -> (Option<i32>, bool) {
    let scratch = Scratch::new();
    let dir = scratch.0.join("run");
    std::fs::create_dir_all(&dir).expect("a folder");
    let config = scratch.0.join("canoa.cfg");
    std::fs::write(&config, "").expect("a file");
    let uid = my_uid().to_string();
    let output = host_command()
        .args(["serve", "--allow-empty", "--config"])
        .arg(&config)
        .arg("--portal")
        .arg(&dir)
        .args(["--portal-user", &uid])
        .args(extra)
        .env("AGENTIC_PEER_HOME", scratch.0.join("home"))
        .env("USER", user)
        .stdin(Stdio::null())
        .output()
        .expect("runs");
    (output.status.code(), dir.join("portal.sock").exists())
}

#[test]
fn a_host_for_a_portal_refuses_an_account_that_is_not_the_one_whose_folder_it_is() {
    // Another name than the folder's, and a user id below the lowest one allowed: nothing is bound.
    assert_eq!(refused_portal("someone-else", &[]), (Some(2), false));
    assert_eq!(
        refused_portal("run", &["--portal-min-uid", "4000000"]),
        (Some(2), false)
    );
    // An account in none of the groups named is refused, and so is no group named at all: not just anyone is given a host.
    assert_eq!(
        refused_portal_in("run", &["no-such-group-canoa"]),
        (Some(2), false)
    );
    assert_eq!(refused_portal_in("run", &[]), (Some(2), false));
    if my_uid() == 0 {
        assert_eq!(refused_portal("run", &[]), (Some(2), false), "root");
    }
}

#[test]
fn a_portal_user_that_is_not_an_account_is_a_usage_error_and_binds_nothing() {
    let scratch = Scratch::new();
    let config = scratch.0.join("canoa.cfg");
    std::fs::write(&config, "").expect("a file");
    let output = host_command()
        .args(["serve", "--allow-empty", "--config"])
        .arg(&config)
        .args(["--portal"])
        .arg(scratch.0.join("run"))
        .args(["--portal-user", "canoa-no-such-account"])
        .env("AGENTIC_PEER_HOME", scratch.0.join("home"))
        .stdin(Stdio::null())
        .output()
        .expect("runs");
    assert_eq!(
        output.status.code(),
        Some(2),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!scratch.0.join("run").join("portal.sock").exists());
}

#[test]
fn a_host_for_a_portal_starts_for_a_person_who_has_no_canoa_cfg_and_the_first_setting_creates_it() {
    let scratch = Scratch::new();
    let dir = scratch.0.join("run");
    std::fs::create_dir_all(&dir).expect("the folder the unit makes");
    // Neither the installed file nor the person's own is there, and none is named: the unit's own command line.
    let installed = scratch.0.join("installed");
    std::fs::create_dir_all(&installed).expect("a folder");
    let own = scratch.0.join("xdg").join("Canoa").join("canoa.cfg");
    let uid = my_uid().to_string();
    let group = my_group();
    let args = [
        "--portal",
        dir.to_str().expect("utf-8"),
        "--portal-user",
        &uid,
        "--portal-group",
        &group,
    ];
    let env = [
        ("USER", "run".into()),
        ("HOME", scratch.0.join("home-dir").into()),
        ("XDG_CONFIG_HOME", scratch.0.join("xdg").into()),
        ("CANOA_INSTALLED_DIR", installed.into()),
        ("CANOA_CONFIG", "".into()),
    ];
    // Only the control channel: there is no entry.
    let host = Host::start_unconfigured(scratch, 1, &args, &env);
    assert!(!own.exists());
    let key = support::key();
    host.pair(&key);
    let control = format!("unix:{}", dir.join("control.sock").display());
    let before = with_pipe_link(&control, &key, host.peer, |rpc| {
        rpc.request("config/get", json!({"section": "appearance"}))
    })
    .expect("the key reaches the control channel")
    .expect("it answers");
    assert!(before["value"].is_null(), "{before}");
    with_pipe_link(&control, &key, host.peer, |rpc| {
        rpc.request(
            "config/set",
            json!({"section": "appearance", "value": {"accent": "teal"}}),
        )
    })
    .expect("the key reaches the control channel")
    .expect("the setting is written");
    let written = std::fs::read_to_string(&own).expect("the first setting creates the file");
    assert!(written.contains("accent"), "{written}");
}

/// The host's own report of what holds it, over the introduction socket.
fn activity(dir: &std::path::Path) -> Value {
    ask(dir, &json!({"op": "activity"})).expect("the introduction socket answers")
}

/// Waits until `wanted` says so of the host's report, up to ten seconds; the last report.
fn until_activity(dir: &std::path::Path, wanted: impl Fn(&Value) -> bool) -> Value {
    let until = std::time::Instant::now() + Duration::from_secs(10);
    loop {
        let now = activity(dir);
        if wanted(&now) || std::time::Instant::now() >= until {
            return now;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Pairs `key` with the host, as the portal does: the key connects and waits, then the introduction socket accepts it.
fn introduce(host: &Host, dir: &std::path::Path, key: &cabuya::auth::Identity) {
    let listen = host.url("fixture").to_owned();
    let _ = with_pipe_link(&listen, key, host.peer, |rpc| rpc.initialize());
    let accepted = ask(
        dir,
        &json!({"op": "accept", "peer": key.peer_id().to_string()}),
    )
    .expect("answered");
    assert_eq!(accepted["ok"], true, "{accepted}");
}

#[test]
fn a_host_says_it_is_idle_until_a_key_is_connected_and_idle_again_when_it_goes() {
    let (host, dir) = portal_host(my_uid());
    let idle = until_activity(&dir, |report| report["busy"] == false);
    assert_eq!(idle["busy"], false, "{idle}");
    assert!(
        idle["reasons"].as_array().is_some_and(Vec::is_empty),
        "{idle}"
    );
    let key = support::key();
    introduce(&host, &dir, &key);
    let listen = host.url("fixture").to_owned();
    let held = with_pipe_link(&listen, &key, host.peer, |rpc| {
        rpc.initialize().expect("initialized");
        until_activity(&dir, |report| report["busy"] == true)
    })
    .expect("an introduced key is served");
    assert_eq!(held["busy"], true, "{held}");
    assert!(
        held["reasons"]
            .as_array()
            .expect("reasons")
            .iter()
            .any(|reason| reason["kind"] == "connection" && reason["detail"] == "fixture"),
        "{held}"
    );
    let after = until_activity(&dir, |report| report["busy"] == false);
    assert_eq!(after["busy"], false, "a link that ended lets go: {after}");
}

#[test]
fn a_host_told_to_end_when_idle_ends_with_status_0_and_not_while_a_key_is_connected() {
    let (mut host, dir) = portal_host_with(my_uid(), &["--portal-idle", "3"]);
    let key = support::key();
    // Introducing the key is a use of the host, so the three seconds count from there.
    introduce(&host, &dir, &key);
    let listen = host.url("fixture").to_owned();
    let still = with_pipe_link(&listen, &key, host.peer, |rpc| {
        rpc.initialize().expect("initialized");
        // Longer than the idle time: a connected key is something the host is doing.
        std::thread::sleep(Duration::from_millis(5000));
        activity(&dir)["busy"] == true
    })
    .expect("served");
    assert!(still, "the host was busy with a key connected");
    let status = host
        .ended_within(Duration::from_secs(20))
        .expect("the host ends by itself once nothing holds it");
    assert!(status.success(), "it ends as it was asked to: {status:?}");
}
