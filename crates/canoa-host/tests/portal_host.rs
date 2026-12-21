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
use std::process::{Command, Stdio};
use std::time::Duration;

use canoa_host::pipe::{PipeName, Stream};
use coqui_transport::{Channel, Failure};
use coqui_transport_pipe::ReadTimeout as _;
use serde_json::{Value, json};
use support::{Host, Scratch, cwd, example, host_binary, host_command, quoted, with_pipe_link};

/// A group this test's user is in, which a host for a portal needs to be told may have one.
fn my_group() -> String {
    // The primary group is one name, so a name with a space in it stays whole.
    let out = Command::new("id").arg("-gn").output().expect("id runs");
    String::from_utf8_lossy(&out.stdout).trim_end().to_owned()
}

fn my_uid() -> u32 {
    rustix::process::geteuid().as_raw()
}

/// `--portal-min-uid 1` unless `words` set it: the default floor, 1000, is where Linux numbers its people, and an ordinary account
/// on macOS starts at 501, so a test's own user would otherwise be refused before the thing the test is about.
fn with_floor(mut words: Vec<String>) -> Vec<String> {
    if !words.iter().any(|word| word == "--portal-min-uid") {
        words.extend(["--portal-min-uid".to_owned(), "1".to_owned()]);
    }
    words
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
    let args: Vec<String> = with_floor(args.iter().map(|word| (*word).to_owned()).collect());
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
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
    refused_with(user, &with_floor(words))
}

/// As [`refused_portal`] with exactly these groups named.
fn refused_portal_in(user: &str, groups: &[&str]) -> (Option<i32>, bool) {
    let words: Vec<String> = groups
        .iter()
        .flat_map(|group| ["--portal-group".to_owned(), (*group).to_owned()])
        .collect();
    refused_with(user, &with_floor(words))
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
        "--portal-min-uid",
        "1",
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

/// A key for the link in a file of its own, and the host run in a namespace with a link on loopback: the host, the folder of its
/// sockets, the address of the link, the key and the key's file.
fn linked_host(
    tag: &str,
    more: &[&str],
) -> (
    Host,
    std::path::PathBuf,
    std::net::SocketAddr,
    canoa_host::portal_link::LinkKey,
    std::path::PathBuf,
) {
    let key = canoa_host::portal_link::LinkKey::random().expect("a key");
    let file = std::env::temp_dir().join(format!("canoa-link-key-{}-{tag}", std::process::id()));
    std::fs::write(&file, format!("{}\n", key.to_hex())).expect("a key file");
    let mut args = vec![
        "--portal-namespace",
        "--portal-link",
        "tcp:127.0.0.1:0",
        "--portal-link-key",
        file.to_str().expect("utf-8"),
    ];
    args.extend_from_slice(more);
    let (host, dir) = portal_host_with(my_uid(), &args);
    // The entries the host serves are counted by the helper that started it; the link's line comes after the last of them.
    let address = (0..16)
        .find_map(|_| {
            let line: Value = serde_json::from_str(&host.next_line()).expect("a line of JSON");
            line["portal_link"].as_str().map(str::to_owned)
        })
        .expect("the host says where its link is")
        .parse()
        .expect("an address");
    (host, dir, address, key, file)
}

/// A channel lent to a body that wants to own one, so that what a test runs over a link's stream can close it as it would its own.
struct Lent<'a>(&'a dyn Channel);

impl Channel for Lent<'_> {
    fn send(&self, message: &[u8]) -> Result<(), Failure> {
        self.0.send(message)
    }

    fn receive(&self, timeout: Option<Duration>) -> Result<Option<Vec<u8>>, Failure> {
        self.0.receive(timeout)
    }

    fn close(&self) {
        self.0.close();
    }

    fn is_closed(&self) -> bool {
        self.0.is_closed()
    }
}

/// Runs `body` on `target` of the host over the link, proved with `key`, as the portal's relay does.
fn over_link<R>(
    address: std::net::SocketAddr,
    key: &canoa_host::portal_link::LinkKey,
    target: &canoa_host::portal_link::Target,
    body: impl FnOnce(&dyn Channel) -> R,
) -> Result<R, String> {
    canoa_host::portal_link::through(
        address,
        key,
        target,
        4 * 1024 * 1024,
        Duration::from_secs(10),
        body,
    )
    .map_err(|error| error.to_string())
}

/// One request to a target of the host over the link, proved with `key`: a line of JSON, answered with a line of JSON.
fn ask_over(
    address: std::net::SocketAddr,
    key: &canoa_host::portal_link::LinkKey,
    target: &canoa_host::portal_link::Target,
    request: &Value,
) -> Result<Value, String> {
    let answer = over_link(address, key, target, |channel| -> Result<String, String> {
        channel
            .send(format!("{request}\n").as_bytes())
            .map_err(|failure| failure.to_string())?;
        let mut answer = Vec::new();
        while let Some(more) = channel
            .receive(Some(Duration::from_secs(5)))
            .map_err(|failure| failure.to_string())?
        {
            answer.extend_from_slice(&more);
        }
        String::from_utf8(answer).map_err(|error| error.to_string())
    })??;
    serde_json::from_str(answer.trim()).map_err(|error| format!("{error}: {answer:?}"))
}

#[test]
#[cfg_attr(
    not(target_os = "linux"),
    ignore = "--portal-namespace reads /proc/self/uid_map, which only Linux has"
)]
fn a_host_in_a_namespace_serves_its_sockets_over_the_link_to_a_caller_that_proves_the_key() {
    use canoa_host::portal_link::{LinkKey, Target};
    let (host, _dir, address, key, file) = linked_host("serve", &[]);
    let index = ask_over(
        address,
        &key,
        &Target::Introduction,
        &json!({"op": "index"}),
    )
    .expect("the introduction socket answers over the link");
    assert_eq!(index["peer"], host.peer.to_string().as_str(), "{index}");
    let report = ask_over(
        address,
        &key,
        &Target::Introduction,
        &json!({"op": "activity"}),
    )
    .expect("and says what holds the host");
    assert_eq!(report["busy"], false, "{report}");
    // Another key is turned away before a request is read.
    let other = LinkKey::random().expect("a key");
    let started = std::time::Instant::now();
    let refused = ask_over(
        address,
        &other,
        &Target::Introduction,
        &json!({"op": "index"}),
    )
    .expect_err("another key is refused");
    assert!(
        refused.contains("did not prove it holds the link's key"),
        "{refused}"
    );
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "refused after {:?}",
        started.elapsed()
    );
    // A browser's key is introduced through the link, and then runs a turn on an entry through it, as the portal's relay does.
    let browser = support::key();
    let entry = Target::Entry("fixture".to_owned());
    let waiting = over_link(address, &key, &entry, |channel| {
        support::with_channel(Lent(channel), &browser, host.peer, |rpc| rpc.initialize())
    })
    .expect("the host proved itself");
    assert!(!matches!(waiting, Ok(Ok(_))), "{waiting:?}");
    let accepted = ask_over(
        address,
        &key,
        &Target::Introduction,
        &json!({"op": "accept", "peer": browser.peer_id().to_string()}),
    )
    .expect("answered");
    assert_eq!(accepted["ok"], true, "{accepted}");
    let work = cwd(&host.scratch);
    let text = over_link(address, &key, &entry, |channel| {
        support::with_channel(Lent(channel), &browser, host.peer, |rpc| {
            rpc.initialize()?;
            let session = rpc.request("session/new", json!({"cwd": work, "mcpServers": []}))?;
            rpc.prompt(session["sessionId"].as_str().expect("an id"), "hello")
        })
    })
    .expect("the host proved itself")
    .expect("an introduced key is served over the link")
    .expect("the turn ends");
    assert_eq!(text, "echo: hello");
    std::fs::remove_file(file).expect("cleaned");
}

#[test]
#[cfg_attr(
    not(target_os = "linux"),
    ignore = "--portal-namespace reads /proc/self/uid_map, which only Linux has"
)]
fn a_host_in_a_namespace_refuses_a_link_it_cannot_prove_and_a_user_that_is_not_its_own() {
    let scratch = Scratch::new();
    let key = scratch.0.join("link.key");
    let key_name = key.to_str().expect("utf-8").to_owned();
    let run = |extra: &[&str]| {
        let dir = scratch.0.join("run");
        std::fs::create_dir_all(&dir).expect("a folder");
        let config = scratch.0.join("canoa.cfg");
        std::fs::write(&config, "").expect("a file");
        let uid = my_uid().to_string();
        let output = Command::new(host_binary())
            .args(["serve", "--allow-empty", "--config"])
            .arg(&config)
            .arg("--portal")
            .arg(&dir)
            .args(["--portal-user", &uid, "--portal-namespace"])
            .args(extra)
            .env("AGENTIC_PEER_HOME", scratch.0.join("home"))
            .env("USER", "run")
            .stdin(Stdio::null())
            .output()
            .expect("runs");
        (output.status.code(), dir.join("portal.sock").exists())
    };
    let link = || {
        run(&[
            "--portal-link",
            "tcp:127.0.0.1:0",
            "--portal-link-key",
            &key_name,
        ])
    };
    // No file, a file that is not a key, a key that is short: nothing is bound.
    assert_eq!(link(), (Some(2), false), "no key file");
    std::fs::write(&key, "not a key\n").expect("written");
    assert_eq!(link(), (Some(2), false), "a file that is not a key");
    std::fs::write(&key, "abcd\n").expect("written");
    assert_eq!(link(), (Some(2), false), "a key that is short");
    // A link that is not an address.
    assert_eq!(
        run(&["--portal-link", "7870", "--portal-link-key", &key_name]),
        (Some(2), false)
    );
    // A link without the namespace is a usage error of the command line itself.
    let output = Command::new(host_binary())
        .args(["serve", "--allow-empty", "--portal"])
        .arg(scratch.0.join("run"))
        .args([
            "--portal-user",
            &my_uid().to_string(),
            "--portal-link",
            "tcp:0",
        ])
        .stdin(Stdio::null())
        .output()
        .expect("runs");
    assert_eq!(output.status.code(), Some(2));
    // The lowest id applies to the id outside: this account is below one it names.
    assert_eq!(run(&["--portal-min-uid", "4000000"]), (Some(2), false));
    // The portal's user is the user the host runs as, here: another id is refused.
    let other = my_uid() + 1;
    let uid = other.to_string();
    let config = scratch.0.join("canoa.cfg");
    let output = Command::new(host_binary())
        .args(["serve", "--allow-empty", "--config"])
        .arg(&config)
        .arg("--portal")
        .arg(scratch.0.join("run"))
        .args(["--portal-user", &uid, "--portal-namespace"])
        .env("AGENTIC_PEER_HOME", scratch.0.join("home"))
        .env("USER", "run")
        .stdin(Stdio::null())
        .output()
        .expect("runs");
    assert_eq!(output.status.code(), Some(2));
}

/// Runs `canoa ARGS` as root of a user namespace of its own (`unshare --user --map-root-user`): the system then maps user id 0
/// inside to this test's user outside, which is what a container's runtime does for a person.
fn in_namespace(args: &[&std::ffi::OsStr], env: &[(&str, &str)]) -> std::process::Child {
    let mut command = Command::new("unshare");
    command
        .args(["--user", "--map-root-user", "--"])
        .arg(host_binary())
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (name, value) in env {
        command.env(name, value);
    }
    command.spawn().expect("unshare runs")
}

/// How a host run in a namespace went: whether it said it was ready, the status it ended with (none when it was still running and
/// was ended), and what it said on standard error.
type Outcome = (bool, Option<i32>, String);

/// Waits for the child to say it is ready, or to end, and ends it.
fn ready_or_ended(mut child: std::process::Child) -> Outcome {
    use std::io::BufRead as _;
    let stdout = child.stdout.take().expect("its output");
    let (lines, received) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in std::io::BufReader::new(stdout).lines() {
            let Ok(line) = line else { return };
            if lines.send(line).is_err() {
                return;
            }
        }
    });
    let until = std::time::Instant::now() + Duration::from_secs(20);
    let mut ready = false;
    while std::time::Instant::now() < until {
        if let Ok(line) = received.recv_timeout(Duration::from_millis(100))
            && line.contains("\"ready\"")
        {
            ready = true;
            break;
        }
        if child.try_wait().expect("status").is_some() {
            break;
        }
    }
    let _ = child.kill();
    let status = child.wait().expect("ended");
    let mut said = String::new();
    if let Some(mut errors) = child.stderr.take() {
        let _ = std::io::Read::read_to_string(&mut errors, &mut said);
    }
    (ready, status.code(), said)
}

#[test]
#[ignore = "needs unprivileged user namespaces: `unshare --user --map-root-user true` must work"]
fn root_of_a_real_user_namespace_may_run_a_host_for_a_portal_and_root_of_none_may_not() {
    let usable = Command::new("unshare")
        .args(["--user", "--map-root-user", "true"])
        .status()
        .is_ok_and(|status| status.success());
    assert!(
        usable,
        "this machine gives a user no namespace of their own"
    );
    let scratch = Scratch::new();
    let dir = scratch.0.join("run");
    std::fs::create_dir_all(&dir).expect("a folder");
    let config = scratch.0.join("canoa.cfg");
    std::fs::write(&config, "").expect("a file");
    let home = scratch.0.join("home");
    let serve = |extra: &[&str]| {
        let mut args: Vec<&std::ffi::OsStr> = vec![
            "serve".as_ref(),
            "--allow-empty".as_ref(),
            "--config".as_ref(),
            config.as_os_str(),
            "--portal".as_ref(),
            dir.as_os_str(),
            "--portal-user".as_ref(),
            "0".as_ref(),
        ];
        args.extend(extra.iter().map(std::ffi::OsStr::new));
        in_namespace(
            &args,
            &[
                ("USER", "run"),
                ("AGENTIC_PEER_HOME", home.to_str().expect("utf-8")),
            ],
        )
    };
    // Without --portal-namespace root is root, as it always was, whatever maps it.
    let (ready, status, said) = ready_or_ended(serve(&[]));
    assert!(!ready && status == Some(2), "{status:?} {said}");
    assert!(said.contains("must not run as root"), "{said}");
    // With it, root inside that is this test's user outside is accepted: the account check is passed. What stops this host after that
    // is the folder of its sockets: the one id this namespace maps leaves every folder above it another user's, which a container's
    // own file system does not.
    let outer = my_uid();
    assert!(outer >= 1000, "run as an ordinary user");
    let (ready, status, said) = ready_or_ended(serve(&["--portal-namespace"]));
    assert!(!ready && status == Some(1), "{status:?} {said}");
    assert!(said.contains("could not listen"), "{said}");
    assert!(!said.contains("--portal"), "{said}");
    // The rules of the id apply to the id outside: one below the lowest named is refused.
    let above = (outer + 1).to_string();
    let (ready, status, said) =
        ready_or_ended(serve(&["--portal-namespace", "--portal-min-uid", &above]));
    assert!(!ready && status == Some(2), "{status:?} {said}");
    assert!(said.contains("below --portal-min-uid"), "{said}");
}

#[test]
#[ignore = "needs unprivileged user namespaces: `unshare --user --map-root-user true` must work"]
fn the_entry_point_makes_the_persons_files_and_runs_the_host_as_them() {
    let usable = Command::new("unshare")
        .args(["--user", "--map-root-user", "true"])
        .status()
        .is_ok_and(|status| status.success());
    assert!(
        usable,
        "this machine gives a user no namespace of their own"
    );
    if my_uid() < 1000 {
        return;
    }
    let scratch = Scratch::new();
    let (run, etc, home_root) = (
        scratch.0.join("run"),
        scratch.0.join("etc"),
        scratch.0.join("homes"),
    );
    let config = scratch.0.join("canoa.cfg");
    std::fs::write(&config, "").expect("a file");
    let peer_home = scratch.0.join("peer");
    let user_dir = run.join("alice");
    let args: Vec<&std::ffi::OsStr> = vec![
        "container-entry".as_ref(),
        "--user".as_ref(),
        "alice".as_ref(),
        "--run-dir".as_ref(),
        run.as_os_str(),
        "--etc-dir".as_ref(),
        etc.as_os_str(),
        "--home-root".as_ref(),
        home_root.as_os_str(),
        "--".as_ref(),
        "serve".as_ref(),
        "--allow-empty".as_ref(),
        "--config".as_ref(),
        config.as_os_str(),
        "--portal".as_ref(),
        user_dir.as_os_str(),
        "--portal-user".as_ref(),
        "0".as_ref(),
        "--portal-namespace".as_ref(),
    ];
    let child = in_namespace(
        &args,
        &[("AGENTIC_PEER_HOME", peer_home.to_str().expect("utf-8"))],
    );
    // The host passed the namespace rules, so its folder is the one the entry point made and named for the person it set as USER, and
    // it ran as them (it is stopped, as above, by the folders above its sockets, which this namespace does not own).
    let (ready, status, said) = ready_or_ended(child);
    assert!(!ready && status == Some(1), "{status:?} {said}");
    assert!(said.contains("could not listen"), "{said}");
    assert!(!said.contains("--portal"), "{said}");
    let passwd = std::fs::read_to_string(etc.join("passwd")).expect("passwd was written");
    assert!(passwd.starts_with("alice:x:0:0:alice:"), "{passwd}");
    assert!(user_dir.is_dir());
    assert!(home_root.join("alice").is_dir());
    // A name that is not a name stops it before anything is written.
    let bad = in_namespace(
        &[
            "container-entry".as_ref(),
            "--user".as_ref(),
            "a:b".as_ref(),
            "--".as_ref(),
            "check".as_ref(),
        ],
        &[],
    );
    let (ready, status, said) = ready_or_ended(bad);
    assert!(!ready && status == Some(2), "{status:?} {said}");
}

/// One request of the control channel as `key`: the answer, or `{"error": ...}`.
fn control_call(
    host: &Host,
    dir: &std::path::Path,
    key: &cabuya::auth::Identity,
    method: &str,
) -> Value {
    let control = format!("unix:{}", dir.join("control.sock").display());
    with_pipe_link(&control, key, host.peer, |rpc| {
        match rpc.request(method, json!({})) {
            Ok(result) => json!({"result": result}),
            Err(error) => json!({"error": error}),
        }
    })
    .expect("the key reaches the control channel")
}

#[test]
fn a_key_the_portal_introduces_is_the_persons_own_device_on_that_persons_host_only() {
    let (alice, alice_dir) = portal_host(my_uid());
    let (bob, bob_dir) = portal_host(my_uid());
    let listen = alice.url("fixture").to_owned();
    let key = support::key();
    let id = key.peer_id().to_string();
    let _ = with_pipe_link(&listen, &key, alice.peer, |rpc| rpc.initialize());
    let accepted = ask(&alice_dir, &json!({"op": "accept", "peer": id})).expect("answered");
    assert_eq!(accepted["ok"], true, "{accepted}");

    // The person signed in to the portal, so the page's key is served what the app is, the methods only the person may call too.
    for method in ["history/stores", "telemetry/status", "host/own"] {
        let served = control_call(&alice, &alice_dir, &key, method);
        assert_ne!(served["error"]["code"], -32001, "{method}: {served}");
    }
    assert!(
        std::fs::read_to_string(alice.home().join("own_keys.json"))
            .expect("the mark is a record in the home")
            .contains(&id)
    );

    // Another person's host has not accepted that key, which is the only way to be served there, and holds no mark of it.
    let elsewhere = with_pipe_link(
        &format!("unix:{}", bob_dir.join("control.sock").display()),
        &key,
        bob.peer,
        |rpc| rpc.request("history/stores", json!({})),
    );
    assert!(!matches!(elsewhere, Ok(Ok(_))), "{elsewhere:?}");
    assert!(!bob.home().join("own_keys.json").exists());
    // Even where the key waits, introducing it to one host marks nothing on the other.
    assert!(
        !std::fs::read_to_string(bob.home().join("own_keys.json"))
            .is_ok_and(|text| text.contains(&id))
    );

    // Removing the key removes the mark.
    let revoked = ask(&alice_dir, &json!({"op": "revoke", "peer": id})).expect("answered");
    assert_eq!(revoked["ok"], true);
    assert!(
        !std::fs::read_to_string(alice.home().join("own_keys.json"))
            .unwrap_or_default()
            .contains(&id)
    );
}

#[test]
fn any_account_admission_names_no_group_and_still_refuses_what_it_must() {
    let words = |more: &[&str]| -> Vec<String> {
        with_floor(more.iter().map(|word| (*word).to_owned()).collect())
    };
    // An unknown mode is refused by clap, naming the value.
    let scratch = Scratch::new();
    let output = host_command()
        .args(["serve", "--allow-empty", "--portal"])
        .arg(scratch.0.join("run"))
        .args(["--portal-user", "1", "--portal-admit", "everyone"])
        .stdin(Stdio::null())
        .output()
        .expect("runs");
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("everyone"));
    // The default mode with no group is refused; `any` gets past the group rule and meets the other rules.
    assert_eq!(refused_with("run", &words(&[])), (Some(2), false));
    assert_eq!(
        refused_with("someone-else", &words(&["--portal-admit", "any"])),
        (Some(2), false)
    );
    assert_eq!(
        refused_with(
            "run",
            &words(&["--portal-admit", "any", "--portal-min-uid", "4000000"])
        ),
        (Some(2), false)
    );
}
