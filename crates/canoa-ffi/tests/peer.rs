//! The application's peer key against real hosts: a proof of a `serve` job's key and a sealed ACP turn, a PIN pairing against
//! `pair`, and what the key does for secrets. Every byte crosses a WebSocket this test carries itself, as the application does;
//! the hosts are jobs of this library, each on a home of its own, and nothing reaches a real service or the person's folders.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use canoa_ffi::exports::{
    STATUS_ENDED, STATUS_NO_ENTRY, STATUS_OK, STATUS_REFUSED, STATUS_UNKNOWN_PEER,
    canoa_ffi_job_free, canoa_ffi_job_read, canoa_ffi_job_start, canoa_ffi_job_stop,
    canoa_ffi_text_free,
};
use coqui_transport::Channel as _;
use coqui_transport_web::Dialer as _;
use coqui_transport_web::websocket::{self, Frames};
use coqui_transport_web::{Kind, Limits};
use serde_json::{Value, json};

mod common;
use common::peer::{self, Handles};

/// How long a host may take to say what a test waits for: it starts a process, which a loaded machine runs slowly.
const WAIT: Duration = Duration::from_secs(90);
/// How long a message from the host may take once it is up.
const MESSAGE: Duration = Duration::from_secs(30);

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        common::memory_credentials();
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "canoa-ffi-peer-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a directory");
        Self(dir)
    }

    fn home(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    fn names(&self, home: &str) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(self.home(home))
            .expect("the home exists")
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn example(name: &str) -> PathBuf {
    let tests = std::env::current_exe().expect("the test knows where it is");
    let profile = tests
        .ancestors()
        .skip(1)
        .find(|dir| dir.join("examples").is_dir())
        .expect("a test binary is under target/<profile>");
    let path = profile
        .join("examples")
        .join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    assert!(
        path.exists(),
        "build the examples first: cargo build -p canoa-host -p canoa-ffi --examples ({})",
        path.display()
    );
    path
}

/// A job: a `canoa` command of this library, with what it has printed so far.
struct Job {
    number: u64,
    out: Vec<String>,
    exit: Option<i64>,
}

impl Job {
    fn start(args: Value, home: &Path) -> Self {
        let request = json!({
            "args": args,
            "home": home,
            "holder": "a test",
            "program": example("child_entry"),
            "program_args": [canoa_ffi::jobs::CHILD_FLAG],
        })
        .to_string();
        let mut number = 0_u64;
        // SAFETY: both point at what lives across the call.
        let status =
            unsafe { canoa_ffi_job_start(request.as_ptr(), request.len(), &raw mut number) };
        assert_eq!(status, STATUS_OK, "{request}");
        Self {
            number,
            out: Vec::new(),
            exit: None,
        }
    }

    fn read(&mut self) {
        let (mut text, mut len) = (core::ptr::null_mut(), 0_usize);
        // SAFETY: both point at locals that live across the call.
        let status = unsafe { canoa_ffi_job_read(self.number, &raw mut text, &raw mut len) };
        assert_eq!(status, STATUS_OK);
        // SAFETY: the library just gave this text of this length.
        let value: Value =
            serde_json::from_slice(unsafe { core::slice::from_raw_parts(text, len) })
                .expect("the text is JSON");
        // SAFETY: as it was given, once.
        unsafe { canoa_ffi_text_free(text, len) };
        self.out.extend(
            value["out"]
                .as_array()
                .expect("a list")
                .iter()
                .map(|line| line.as_str().expect("text").to_owned()),
        );
        self.exit = value["exit"].as_i64().or(self.exit);
    }

    /// The first line `found` takes, parsed as JSON, waiting for it to be printed.
    fn line(&mut self, what: &str, found: impl Fn(&Value) -> bool) -> Value {
        let deadline = Instant::now() + WAIT;
        loop {
            self.read();
            let seen = self
                .out
                .iter()
                .filter_map(|line| serde_json::from_str::<Value>(line).ok())
                .find(&found);
            if let Some(line) = seen {
                return line;
            }
            assert!(
                Instant::now() < deadline && self.exit.is_none(),
                "waiting for {what}: {:?} (exit {:?})",
                self.out,
                self.exit
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Runs to its end, and what it printed.
    fn finish(mut self) -> (i64, Vec<String>) {
        let deadline = Instant::now() + WAIT;
        while self.exit.is_none() {
            self.read();
            assert!(Instant::now() < deadline, "its end: {:?}", self.out);
            std::thread::sleep(Duration::from_millis(20));
        }
        (self.exit.expect("ended"), core::mem::take(&mut self.out))
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        let _ = canoa_ffi_job_stop(self.number);
        let _ = canoa_ffi_job_free(self.number);
    }
}

/// A `serve` job with one scripted agent on loopback, on `home`, and what it printed for the entry.
fn serve(scratch: &Scratch, home: &str) -> (Job, String, String) {
    let config = scratch.0.join(format!("{home}.cfg"));
    std::fs::write(
        &config,
        format!(
            "[host.agents.Scripted]\nprogram = {}\nargs = [\"--scripted\"]\nlisten = \"127.0.0.1:0\"\n",
            serde_json::to_string(&example("stdio_agent").to_string_lossy()).expect("quoted")
        ),
    )
    .expect("written");
    // No `--method`: a fresh home gets the default, which is the method the application proves by.
    let mut job = Job::start(
        json!(["serve", "--until-stdin-closes", "--config", config]),
        &scratch.home(home),
    );
    let entry = job.line("the entry", |line| line["name"] == "Scripted");
    job.line("ready", |line| line["ready"] == true);
    let url = entry["url"].as_str().expect("a url").to_owned();
    let peer = entry["peer"].as_str().expect("a peer id").to_owned();
    assert_eq!(entry["method"], "noise", "a fresh home proves by Noise");
    (job, url, peer)
}

fn dial(url: &str) -> websocket::Channel {
    let url = url::Url::parse(url).expect("a url");
    let mut limits = Limits::default();
    limits.max_message = 1 << 20;
    websocket::Dialer::builder()
        .frames(Frames::Binary)
        .limits(limits)
        .build()
        .expect("a dialer")
        .dial(Kind::WebSocket, &url, WAIT)
        .expect("dialed")
}

/// Sends what the run has to send, then hands it the host's next message, until `done` says it is over or a step refuses.
/// Returns the last step's status.
fn drive(channel: &websocket::Channel, run: u64, done: impl Fn(u64) -> bool) -> i32 {
    assert_eq!(peer::step(run, None), STATUS_OK);
    loop {
        let finished = done(run);
        for message in peer::take_all(run) {
            // A pairing's last record is a close the host, which has what it needed, may already have stopped listening for.
            let sent = channel.send(&message);
            assert!(sent.is_ok() || finished, "sent: {sent:?}");
        }
        if finished {
            return STATUS_OK;
        }
        let Ok(Some(received)) = channel.receive(Some(MESSAGE)) else {
            return STATUS_ENDED;
        };
        let status = peer::step(run, Some(&received));
        if status != STATUS_OK {
            // What a refused run still has to send is the host's to be told.
            for message in peer::take_all(run) {
                let _ = channel.send(&message);
            }
            return status;
        }
    }
}

fn accept(scratch: &Scratch, home: &str, peer_id: &str) {
    let (status, out) = Job::start(json!(["accept", peer_id]), &scratch.home(home)).finish();
    assert_eq!(status, 0, "{out:?}");
}

/// A sealed ACP `initialize` over a session, answered with the agent's `protocolVersion`.
fn initialize(channel: &websocket::Channel, session: u64) -> Value {
    let request = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {"protocolVersion": 1, "clientCapabilities": {}},
    })
    .to_string();
    let (status, record) = peer::seal(session, request.as_bytes());
    assert_eq!(status, STATUS_OK);
    channel.send(&record.expect("a record")).expect("sent");
    let deadline = Instant::now() + MESSAGE;
    loop {
        let received = channel
            .receive(Some(MESSAGE))
            .expect("the host answers")
            .expect("the host did not close");
        let (status, message) = peer::open(session, &received);
        assert_eq!(status, STATUS_OK);
        let Some(message) = message else { continue };
        let value: Value = serde_json::from_slice(&message).expect("JSON");
        if value["id"] == 1 {
            return value;
        }
        assert!(Instant::now() < deadline, "no answer to initialize");
    }
}

#[test]
fn a_proof_of_a_serving_hosts_key_runs_a_sealed_turn_and_binds_secrets_to_that_host_only() {
    let scratch = Scratch::new();
    let mut held = Handles::default();
    let (host, url, host_id) = serve(&scratch, "a");
    let key = held.hold(peer::key(&scratch.home("b")));
    let (status, mine) = peer::id(key);
    assert_eq!(status, STATUS_OK);
    let mine = mine.expect("an id");
    assert!(mine.starts_with("sha256:"), "{mine}");

    // The host has not accepted this key: the proof is the application's side, so it ends before the host decides, and the
    // host then ends the link without serving an agent.
    {
        let channel = dial(&url);
        let (status, run) = peer::prove(key, &host_id);
        assert_eq!(status, STATUS_OK);
        held.hold(run);
        let status = drive(&channel, run, |run| peer::proved(run).1.is_some());
        assert_eq!(status, STATUS_OK);
        let (status, session, _) = peer::session(run);
        assert_eq!(status, STATUS_OK);
        held.hold(session);
        let request =
            br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":1}}"#;
        let (_, record) = peer::seal(session, request);
        let _ = channel.send(&record.expect("a record"));
        let answered = matches!(channel.receive(Some(MESSAGE)), Ok(Some(_)));
        assert!(!answered, "an unaccepted key is served nothing");
        channel.close();
    }

    accept(&scratch, "a", &mine);

    let channel = dial(&url);
    let (status, run) = peer::prove(key, &host_id);
    assert_eq!(status, STATUS_OK);
    held.hold(run);
    assert_eq!(
        peer::session(run).0,
        STATUS_NO_ENTRY,
        "no session before the proof ends"
    );
    assert_eq!(
        drive(&channel, run, |run| peer::proved(run).1.is_some()),
        STATUS_OK
    );
    assert_eq!(peer::proved(run), (STATUS_OK, Some(host_id.clone())));
    assert_eq!(peer::failure(run), (STATUS_OK, None));
    let (status, session, host_spki) = peer::session(run);
    assert_eq!(status, STATUS_OK);
    held.hold(session);
    assert_eq!(
        peer::session(run).0,
        STATUS_NO_ENTRY,
        "a session is taken once"
    );

    let answer = initialize(&channel, session);
    assert!(answer["result"]["protocolVersion"].is_number(), "{answer}");

    // The host's key, read where the host keeps it, is the one the proof proved.
    let host_key = canoa_host::Home::at(scratch.home("a"))
        .noise_identity()
        .expect("the host's key");
    let cabuya::auth::Identity::Noise(host_noise) = &host_key else {
        panic!("a Noise key");
    };
    assert_eq!(&host_spki, host_noise.spki_der());
    let host_point = &host_spki[12..];

    // The secret binding: this key's agreement with the proved host's point is the one the host's key makes with this key's.
    let mine_key = canoa_host::Home::at(scratch.home("b"))
        .noise_identity()
        .expect("this app's key");
    let cabuya::auth::Identity::Noise(mine_noise) = &mine_key else {
        panic!("a Noise key");
    };
    let from_host = canoa_host::noise_agreement(&host_key).expect("agrees");
    let expected = from_host(mine_noise.public_key()).expect("a point");
    let (status, shared) = peer::agree(key, host_point);
    assert_eq!(status, STATUS_OK);
    assert_eq!(shared, expected);

    // No other point: not this key's own, and not one nobody proved.
    for point in [mine_noise.public_key().as_slice(), &[9_u8; 32]] {
        let (status, out) = peer::agree(key, point);
        assert_eq!(status, STATUS_REFUSED);
        assert_eq!(out, [0; 32], "a refusal leaves zeros");
    }
    // A key of another home has proved nothing.
    let other = held.hold(peer::key(&scratch.home("d")));
    assert_eq!(peer::agree(other, host_point).0, STATUS_REFUSED);

    // The peer's close ends the session for reading.
    let (status, record) = peer::close(session);
    assert_eq!(status, STATUS_OK);
    channel.send(&record.expect("a record")).expect("sent");
    channel.close();

    // The key's home holds the one file, and nothing says which method it records.
    assert_eq!(scratch.names("b"), ["identity-noise"]);
    drop(held);
    drop(host);
}

#[test]
fn a_proof_pinned_to_another_key_is_refused_and_says_why() {
    let scratch = Scratch::new();
    let mut held = Handles::default();
    let (_host, url, _) = serve(&scratch, "a");
    let key = held.hold(peer::key(&scratch.home("b")));
    let (_, mine) = peer::id(key);
    let channel = dial(&url);
    // The pin is this key's own id, which the host's is not.
    let (status, run) = peer::prove(key, &mine.expect("an id"));
    assert_eq!(status, STATUS_OK);
    held.hold(run);
    assert_eq!(
        drive(&channel, run, |run| peer::proved(run).1.is_some()),
        STATUS_REFUSED
    );
    let (status, why) = peer::failure(run);
    assert_eq!(status, STATUS_OK);
    assert!(why.is_some_and(|why| !why.is_empty()));
    assert_eq!(
        peer::step(run, Some(b"more")),
        STATUS_REFUSED,
        "a refused run takes nothing more"
    );
    assert_eq!(peer::session(run).0, STATUS_NO_ENTRY);
    assert_eq!(peer::proved(run), (STATUS_OK, None));
    channel.close();
}

#[test]
fn a_pairing_by_the_pin_makes_the_host_list_this_key_as_accepted() {
    let scratch = Scratch::new();
    let mut held = Handles::default();
    let mut pairing = Job::start(
        json!([
            "pair",
            "--listen",
            "127.0.0.1:0",
            "--method",
            "noise",
            "--until-stdin-closes"
        ]),
        &scratch.home("c"),
    );
    // The PIN line is the signal: a probe of its port would count as a try.
    let line = pairing.line("the PIN", |line| line["pin"].is_string());
    let (pin, url, host_id) = (
        line["pin"].as_str().expect("a PIN").to_owned(),
        line["url"].as_str().expect("a url").to_owned(),
        line["peer"].as_str().expect("an id").to_owned(),
    );
    let key = held.hold(peer::key(&scratch.home("b")));
    let (_, mine) = peer::id(key);
    let mine = mine.expect("an id");

    let channel = dial(&url);
    let (status, run) = peer::pair(key, &pin);
    assert_eq!(status, STATUS_OK);
    held.hold(run);
    let status = drive(&channel, run, |run| peer::proved(run).1.is_some());
    assert_eq!(status, STATUS_OK, "{:?}", peer::failure(run));
    // What a pairing learns is the host's id, and no session comes of it.
    assert_eq!(peer::proved(run), (STATUS_OK, Some(host_id)));
    assert_eq!(peer::session(run).0, STATUS_NO_ENTRY);
    channel.close();
    let (status, out) = pairing.finish();
    assert_eq!(status, 0, "{out:?}");
    assert!(out.iter().any(|line| line.contains("paired")), "{out:?}");

    let (status, out) =
        Job::start(json!(["peers", "--format", "json"]), &scratch.home("c")).finish();
    assert_eq!(status, 0, "{out:?}");
    let listed: Vec<Value> = out
        .iter()
        .map(|line| serde_json::from_str(line).expect("one JSON object a line"))
        .collect();
    let ours = listed
        .iter()
        .find(|entry| entry["peer"] == mine.as_str())
        .unwrap_or_else(|| panic!("{mine} is listed: {listed:?}"));
    assert_eq!(ours["state"], "accepted", "{ours}");
    assert_eq!(scratch.names("b"), ["identity-noise"]);
}

#[test]
fn a_wrong_pin_is_refused_with_the_hosts_reason() {
    let scratch = Scratch::new();
    let mut held = Handles::default();
    let mut pairing = Job::start(
        json!([
            "pair",
            "--listen",
            "127.0.0.1:0",
            "--method",
            "noise",
            "--until-stdin-closes"
        ]),
        &scratch.home("c"),
    );
    let line = pairing.line("the PIN", |line| line["pin"].is_string());
    let pin = line["pin"].as_str().expect("a PIN");
    let wrong: String = pin
        .chars()
        .map(|digit| if digit == '1' { '2' } else { '1' })
        .collect();
    assert_ne!(wrong, pin);
    let key = held.hold(peer::key(&scratch.home("b")));
    let channel = dial(line["url"].as_str().expect("a url"));
    let (status, run) = peer::pair(key, &wrong);
    assert_eq!(status, STATUS_OK);
    held.hold(run);
    let status = drive(&channel, run, |run| peer::proved(run).1.is_some());
    assert_eq!(status, STATUS_REFUSED);
    let (_, why) = peer::failure(run);
    assert_eq!(why.as_deref(), Some("The pairing was refused: wrong-code"));
    assert_eq!(peer::proved(run), (STATUS_OK, None));
    channel.close();
    let (status, _) = pairing.finish();
    assert_eq!(status, 1, "one wrong try ends the pairing");
}

#[test]
fn a_freed_handle_is_gone_for_good() {
    let scratch = Scratch::new();
    let key = peer::key(&scratch.home("b"));
    assert_eq!(peer::free(key), STATUS_OK);
    assert_eq!(peer::free(key), STATUS_UNKNOWN_PEER);
    assert_eq!(peer::id(key).0, STATUS_UNKNOWN_PEER);
    assert_eq!(peer::agree(key, &[1; 32]).0, STATUS_UNKNOWN_PEER);
    // A new key is a new number, never the old one again.
    let again = peer::key(&scratch.home("b"));
    assert_ne!(again, key);
    assert_eq!(peer::id(again).0, STATUS_OK);
    assert_eq!(peer::free(again), STATUS_OK);
}
