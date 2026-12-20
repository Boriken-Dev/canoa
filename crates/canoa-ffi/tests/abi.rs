//! The C ABI as a foreign caller uses it: every pointer checked, every job a number, and `serve` holding its home while it
//! runs and giving it back when stopped.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use canoa_ffi::exports::{
    ABI_VERSION, STATUS_BAD_ARGUMENT, STATUS_BUSY, STATUS_ENDED, STATUS_NO_ENTRY, STATUS_OK,
    STATUS_REFUSED, STATUS_UNKNOWN_JOB, STATUS_UNKNOWN_LINK, STATUS_UNKNOWN_PEER, canoa_ffi_abi,
    canoa_ffi_job_free, canoa_ffi_job_read, canoa_ffi_job_start, canoa_ffi_job_stop,
    canoa_ffi_link_close, canoa_ffi_link_open, canoa_ffi_link_read, canoa_ffi_link_send,
    canoa_ffi_peer_agree, canoa_ffi_peer_close, canoa_ffi_peer_failure, canoa_ffi_peer_free,
    canoa_ffi_peer_id, canoa_ffi_peer_key, canoa_ffi_peer_open, canoa_ffi_peer_pair,
    canoa_ffi_peer_prove, canoa_ffi_peer_proved, canoa_ffi_peer_seal, canoa_ffi_peer_session,
    canoa_ffi_peer_spki, canoa_ffi_peer_step, canoa_ffi_peer_take, canoa_ffi_text_free,
};
use serde_json::{Value, json};

mod common;
use common::peer;

/// How long a job may take to say what a test waits for: it starts a host process, which a loaded machine runs slowly.
const WAIT: Duration = Duration::from_secs(90);

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        common::memory_credentials();
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "canoa-ffi-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a directory");
        Self(dir)
    }

    /// An empty canoa.cfg, for a host with nothing to serve.
    fn config(&self) -> PathBuf {
        let path = self.0.join("canoa.cfg");
        std::fs::write(&path, "").expect("written");
        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn start(request: &Value) -> u64 {
    let text = request.to_string();
    let mut job = u64::MAX;
    // SAFETY: both point at what lives across the call.
    let status = unsafe { canoa_ffi_job_start(text.as_ptr(), text.len(), &raw mut job) };
    assert_eq!(status, STATUS_OK, "{request}");
    assert_ne!(job, 0);
    job
}

fn read(job: u64) -> Value {
    let (mut text, mut len) = (core::ptr::null_mut(), 0_usize);
    // SAFETY: both point at locals that live across the call.
    let status = unsafe { canoa_ffi_job_read(job, &raw mut text, &raw mut len) };
    assert_eq!(status, STATUS_OK);
    // SAFETY: the library just gave this text of this length.
    let value = serde_json::from_slice(unsafe { core::slice::from_raw_parts(text, len) })
        .expect("the text is JSON");
    // SAFETY: as it was given, once.
    unsafe { canoa_ffi_text_free(text, len) };
    value
}

/// What a job said, up to the end of whatever `done` is waiting for.
fn until(job: u64, what: &str, done: impl Fn(&[String], &[String], Option<i64>) -> bool) -> Said {
    let mut said = Said::default();
    let deadline = Instant::now() + WAIT;
    loop {
        let value = read(job);
        for (key, into) in [("out", &mut said.out), ("err", &mut said.err)] {
            into.extend(
                value[key]
                    .as_array()
                    .expect("a list")
                    .iter()
                    .map(|line| line.as_str().expect("text").to_owned()),
            );
        }
        said.exit = value["exit"].as_i64();
        if done(&said.out, &said.err, said.exit) {
            return said;
        }
        assert!(Instant::now() < deadline, "waiting for {what}: {said:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[derive(Debug, Default)]
struct Said {
    out: Vec<String>,
    err: Vec<String>,
    exit: Option<i64>,
}

fn to_end(job: u64) -> Said {
    until(job, "its end", |_, _, exit| exit.is_some())
}

fn serve(config: &Path, home: &Path, holder: &str) -> u64 {
    start(&json!({
        "args": ["serve", "--allow-empty", "--until-stdin-closes", "--config", config],
        "home": home,
        "holder": holder,
        "program": child_entry(),
        "program_args": [canoa_ffi::jobs::CHILD_FLAG],
    }))
}

#[test]
fn it_says_its_version() {
    assert_eq!(canoa_ffi_abi(), ABI_VERSION);
}

#[test]
fn a_null_or_aliased_pointer_is_refused_and_the_out_parameter_is_written_first() {
    let mut job = 9_u64;
    // SAFETY: a null request is what is being refused; `job` lives across the call.
    let status = unsafe { canoa_ffi_job_start(core::ptr::null(), 0, &raw mut job) };
    assert_eq!(status, STATUS_BAD_ARGUMENT);
    assert_eq!(job, 0, "written first");

    // SAFETY: a null out-parameter is what is being refused.
    let status = unsafe { canoa_ffi_job_start(b"{}".as_ptr(), 2, core::ptr::null_mut()) };
    assert_eq!(status, STATUS_BAD_ARGUMENT);

    let mut len = 9_usize;
    // SAFETY: a null out-parameter is what is being refused; `len` lives across the call.
    let status = unsafe { canoa_ffi_job_read(1, core::ptr::null_mut(), &raw mut len) };
    assert_eq!(status, STATUS_BAD_ARGUMENT);

    let mut both = [0_usize; 1];
    let alias = both.as_mut_ptr();
    // SAFETY: the two name one word, which is what is being refused.
    let status = unsafe { canoa_ffi_job_read(1, alias.cast(), alias) };
    assert_eq!(status, STATUS_BAD_ARGUMENT);

    let misaligned = both
        .as_mut_ptr()
        .cast::<u8>()
        .wrapping_add(1)
        .cast::<usize>();
    let mut text = core::ptr::null_mut();
    // SAFETY: a misaligned pointer is what is being refused; it is never written through.
    let status = unsafe { canoa_ffi_job_read(1, &raw mut text, misaligned) };
    assert_eq!(status, STATUS_BAD_ARGUMENT);

    // SAFETY: null frees nothing.
    unsafe { canoa_ffi_text_free(core::ptr::null_mut(), 0) };
}

#[test]
fn a_request_it_cannot_read_is_refused() {
    for request in [
        &b"not json"[..],
        b"{}",
        br#"{"args":"serve"}"#,
        br#"{"args":[],"unknown":1}"#,
        br#"{"args":[],"program_args":["x"]}"#,
        b"\xff\xfe",
    ] {
        let mut job = 9_u64;
        // SAFETY: both point at what lives across the call.
        let status = unsafe { canoa_ffi_job_start(request.as_ptr(), request.len(), &raw mut job) };
        assert_eq!(status, STATUS_BAD_ARGUMENT, "{request:?}");
        assert_eq!(job, 0);
    }
}

#[test]
fn a_number_that_names_no_job_is_said_so() {
    let (mut text, mut len) = (core::ptr::null_mut(), 9_usize);
    // SAFETY: both point at locals that live across the call.
    let status = unsafe { canoa_ffi_job_read(u64::MAX, &raw mut text, &raw mut len) };
    assert_eq!(status, STATUS_UNKNOWN_JOB);
    assert!(text.is_null());
    assert_eq!(len, 0);
    assert_eq!(canoa_ffi_job_stop(u64::MAX), STATUS_UNKNOWN_JOB);
    assert_eq!(canoa_ffi_job_free(u64::MAX), STATUS_UNKNOWN_JOB);
    assert_eq!(canoa_ffi_job_free(0), STATUS_UNKNOWN_JOB);
}

#[test]
fn a_job_freed_is_gone_for_good() {
    let scratch = Scratch::new();
    let job = start(&json!({"args": ["peers", "--format", "json"], "home": scratch.0}));
    assert_eq!(to_end(job).exit, Some(0));
    assert_eq!(canoa_ffi_job_free(job), STATUS_OK);
    assert_eq!(canoa_ffi_job_free(job), STATUS_UNKNOWN_JOB);
    assert_eq!(canoa_ffi_job_stop(job), STATUS_UNKNOWN_JOB);
}

/// The job that asks a source's choices needs no session: an entry whose program is not on the machine says so, with no
/// models.
#[test]
fn a_job_asks_a_sources_choices_with_no_session() {
    let scratch = Scratch::new();
    let config = scratch.0.join("canoa.cfg");
    std::fs::write(
        &config,
        "[host.agents.Plain]
program = \"canoa-test-no-such-agent\"
args = [\"acp\"]
",
    )
    .expect("written");
    let job = start(&json!({
        "args": ["options", "Plain", "--entry", "--config", config, "--format", "json"],
        "home": scratch.0,
    }));
    let said = to_end(job);
    assert_eq!(said.exit, Some(0), "{said:?}");
    let choices: Value = serde_json::from_str(&said.out[0]).expect("one JSON object");
    assert_eq!(choices["known"], false);
    assert_eq!(choices["unknown_kind"], "not_installed", "{choices}");
    assert_eq!(choices["models"], json!([]));
    assert_eq!(canoa_ffi_job_free(job), STATUS_OK);
}

#[test]
fn a_wrong_command_line_ends_with_status_2_and_says_why() {
    let job = start(&json!({"args": ["no-such-command"]}));
    let said = to_end(job);
    assert_eq!(said.exit, Some(2));
    assert!(said.err.iter().any(|line| line.contains("no-such-command")));
    assert_eq!(canoa_ffi_job_free(job), STATUS_OK);
}

#[test]
fn serving_holds_the_home_and_a_second_host_says_who_until_the_first_stops() {
    let scratch = Scratch::new();
    let (config, home) = (scratch.config(), scratch.0.join("home"));
    let first = serve(&config, &home, "CanoaUI");
    let said = until(first, "it to be up", |out, _, _| !out.is_empty());
    let ready: Value = serde_json::from_str(&said.out[0]).expect("one JSON object");
    assert_eq!(ready["ready"], true);
    assert!(ready["peer"].is_string());

    let second = serve(&config, &home, "another");
    let refused = to_end(second);
    assert_eq!(refused.exit, Some(3), "{refused:?}");
    let last = refused
        .err
        .iter()
        .find(|line| line.starts_with("canoa: "))
        .expect("it says why");
    assert!(last.contains("CanoaUI"), "{last}");
    assert!(last.contains(&std::process::id().to_string()), "{last}");
    assert_eq!(canoa_ffi_job_free(second), STATUS_OK);

    assert_eq!(canoa_ffi_job_stop(first), STATUS_OK);
    assert_eq!(to_end(first).exit, Some(0));
    assert_eq!(
        canoa_ffi_job_stop(first),
        STATUS_OK,
        "stopping twice is fine"
    );
    assert_eq!(canoa_ffi_job_free(first), STATUS_OK);

    // Its end says everything is given up, so a next one starts at once.
    let next = serve(&config, &home, "CanoaUI");
    until(next, "the next to be up", |out, _, _| !out.is_empty());
    assert_eq!(canoa_ffi_job_free(next), STATUS_OK, "freeing stops it");
    let deadline = Instant::now() + WAIT;
    loop {
        let again = serve(&config, &home, "last");
        let said = until(again, "it to start or refuse", |out, _, exit| {
            !out.is_empty() || exit.is_some()
        });
        let up = !said.out.is_empty();
        assert_eq!(canoa_ffi_job_free(again), STATUS_OK);
        if up {
            break;
        }
        assert!(Instant::now() < deadline, "the home was not given up");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn stopping_before_the_host_is_up_still_stops_it() {
    let scratch = Scratch::new();
    let (config, home) = (scratch.config(), scratch.0.join("home"));
    let job = serve(&config, &home, "CanoaUI");
    assert_eq!(canoa_ffi_job_stop(job), STATUS_OK);
    assert_eq!(to_end(job).exit, Some(0));
    assert_eq!(canoa_ffi_job_free(job), STATUS_OK);
}

/// `provider`, `tool`, `agent` and `launch` change the process they run in, its directory, its standard input and its end,
/// so in an application's process they are refused: they run only as a process of their own.
#[test]
fn a_hosts_own_command_is_refused_as_a_job() {
    let scratch = Scratch::new();
    let before = std::env::current_dir().expect("a directory");
    for args in [
        json!([
            "provider",
            "--library",
            "none",
            "--provider",
            "p",
            "--directory",
            scratch.0
        ]),
        json!(["launch", "--", "none"]),
        json!(["tool", "--name", "t", "--spec", "{}"]),
        json!(["agent", "claude", "--executable", "none"]),
        json!(["mcp-bridge"]),
    ] {
        let job = start(&json!({"args": args, "home": scratch.0}));
        let said = to_end(job);
        assert_eq!(said.exit, Some(2), "{args}: {said:?}");
        assert_eq!(canoa_ffi_job_free(job), STATUS_OK);
    }
    assert_eq!(std::env::current_dir().expect("a directory"), before);
}

/// The bridge library's commands print and read the process's own streams, or run until stopped, or end the process: an
/// application's process runs none of them as a job.
#[test]
fn the_bridge_librarys_commands_are_refused_as_a_job() {
    let scratch = Scratch::new();
    for args in [
        json!(["discover", "--seconds", "0"]),
        json!(["pair", "--join", "ws://127.0.0.1:1"]),
        json!(["serve", "--program", "--no-peer-proof", "--", "none"]),
        json!(["dial", "ws://127.0.0.1:1", "--no-peer-proof", "--", "none"]),
        json!([
            "forward",
            "ws://127.0.0.1:1",
            "--paired",
            "--local",
            "127.0.0.1:1=127.0.0.1:2"
        ]),
    ] {
        let job = start(&json!({"args": args, "home": scratch.0}));
        let said = to_end(job);
        assert_eq!(said.exit, Some(2), "{args}: {said:?}");
        assert_eq!(canoa_ffi_job_free(job), STATUS_OK);
    }
}

/// An application that leaves `SIGPIPE` as the system gives it would end the first time the host writes to an agent that has
/// died: hosting sets it aside.
#[cfg(unix)]
#[test]
fn hosting_sets_broken_pipes_aside() {
    let scratch = Scratch::new();
    let probe = child_entry().with_file_name("signal_probe");
    let said = Command::new(probe)
        .arg(&scratch.0)
        .output()
        .expect("it runs");
    assert!(said.status.success(), "{said:?}");
    assert_eq!(String::from_utf8_lossy(&said.stdout).trim(), "ignored=true");
}

fn child_entry() -> PathBuf {
    let tests = std::env::current_exe().expect("the test knows where it is");
    let profile = tests
        .ancestors()
        .skip(1)
        .find(|dir| dir.join("examples").is_dir())
        .expect("a test binary is under target/<profile>");
    profile
        .join("examples")
        .join(format!("child_entry{}", std::env::consts::EXE_SUFFIX))
}

#[test]
fn as_a_hosts_own_command_it_runs_what_a_host_starts_and_nothing_else() {
    let refused = Command::new(child_entry())
        .args([canoa_ffi::jobs::CHILD_FLAG, "peers"])
        .output()
        .expect("it runs");
    assert_eq!(refused.status.code(), Some(2), "{refused:?}");

    let wrong = Command::new(child_entry())
        .args([
            canoa_ffi::jobs::CHILD_FLAG,
            "tool",
            "--name",
            "t",
            "--spec",
            "{}",
        ])
        .output()
        .expect("it runs");
    assert_eq!(wrong.status.code(), Some(2), "{wrong:?}");

    let mut launch = Command::new(child_entry())
        .args([canoa_ffi::jobs::CHILD_FLAG, "launch", "--"])
        .arg(child_entry())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("it starts");
    launch
        .stdin
        .take()
        .expect("its input")
        .write_all(b"{\"canoa_host_launch\":1,\"env\":[[\"CANOA_FFI_TEST_VALUE\",\"given\"]]}\n")
        .expect("written");
    let ended = launch.wait_with_output().expect("it ends");
    assert_eq!(ended.status.code(), Some(7), "{ended:?}");
    assert_eq!(String::from_utf8_lossy(&ended.stdout).trim(), "given");
}

/// A browser starts the application as a native messaging host with the extension's origin alone; the entry file runs the relay
/// then, as it runs a host command for the flag, and opens nothing.
#[test]
fn started_by_a_browser_it_is_the_relay_and_answers_native_messages() {
    let scratch = Scratch::new();
    let mut relay = Command::new(child_entry())
        .arg("chrome-extension://lpppofcphpjkedfnpbpabhmiamaicaed/")
        .env("AGENTIC_PEER_HOME", scratch.0.join("home"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("it starts");
    let request = br#"{"op":"hello"}"#;
    let mut input = relay.stdin.take().expect("its input");
    input
        .write_all(&u32::try_from(request.len()).expect("short").to_ne_bytes())
        .and_then(|()| input.write_all(request))
        .expect("written");
    let mut output = relay.stdout.take().expect("its output");
    let mut length = [0_u8; 4];
    std::io::Read::read_exact(&mut output, &mut length).expect("a reply");
    let mut body = vec![0; u32::from_ne_bytes(length) as usize];
    std::io::Read::read_exact(&mut output, &mut body).expect("its body");
    let reply: Value = serde_json::from_slice(&body).expect("JSON");
    assert_eq!(reply["reply"], "hello", "{reply}");
    assert_eq!(reply["running"], false, "{reply}");
    drop(input);
    let ended = relay.wait().expect("it ends when the browser's input does");
    assert!(ended.success(), "{ended:?}");
}

/// The list of files allowed to hold `unsafe`: the review surface stays as narrow as this says.
#[test]
fn unsafe_code_stays_in_the_files_named_here() {
    let allowed = ["exports.rs", "platform.rs"];
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    for entry in std::fs::read_dir(&source).expect("the source") {
        let path = entry.expect("an entry").path();
        let text = std::fs::read_to_string(&path).expect("read");
        let name = path.file_name().expect("a name").to_string_lossy();
        // A word in a comment or an attribute is not code: what counts is the keyword opening a block, a function or an
        // attribute's argument.
        let holds = [
            "unsafe {",
            "unsafe extern",
            "unsafe(no_mangle)",
            "unsafe(link_section",
        ]
        .iter()
        .any(|form| text.contains(form));
        assert_eq!(holds, allowed.contains(&&*name), "{name}");
    }
}

#[test]
fn accounts_are_listed_and_a_sign_in_that_needs_a_typed_secret_is_refused_as_a_job() {
    let scratch = Scratch::new();
    let (config, home) = (scratch.0.join("canoa.cfg"), scratch.0.join("home"));
    std::fs::write(
        &config,
        "[secrets]\naccounts = \"file\"\n[host.agents.c]\nharness = \"claude\"\nexecutable = \"no-such-claude-for-the-test\"\n[host.accounts.work]\nkind = \"harness-login\"\nid = \"0b7d\"\n",
    )
    .expect("written");
    let listed = to_end(start(&json!({
        "args": ["accounts", "list", "--format", "json", "--config", config],
        "home": home,
    })));
    assert_eq!(listed.exit, Some(0), "{listed:?}");
    let account: Value = serde_json::from_str(&listed.out[0]).expect("a JSON line");
    assert_eq!(
        (account["name"].as_str(), account["id"].as_str()),
        (Some("work"), Some("0b7d"))
    );

    // The application has no way to hand a secret in sealed yet, so a method that asks for one is refused, and no
    // credential is taken from anywhere else.
    let added = to_end(start(&json!({
        "args": ["accounts", "add", "second", "--provider", "anthropic_accounts", "--method", "api-key", "--format", "json",
            "--until-stdin-closes", "--config", config],
        "home": home,
    })));
    assert_ne!(added.exit, Some(0), "{added:?}");
    assert!(
        std::fs::read_to_string(&config)
            .expect("canoa.cfg")
            .contains("[host.accounts.work]")
            && !std::fs::read_to_string(&config)
                .expect("canoa.cfg")
                .contains("second"),
        "no account was added"
    );
}
fn open_link(job: u64, entry: &str) -> Result<u64, i32> {
    let mut link = u64::MAX;
    // SAFETY: both point at what lives across the call.
    let status = unsafe { canoa_ffi_link_open(job, entry.as_ptr(), entry.len(), 0, &raw mut link) };
    if status == STATUS_OK {
        assert_ne!(link, 0);
        Ok(link)
    } else {
        assert_eq!(link, 0, "written first");
        Err(status)
    }
}

fn send_on(link: u64, message: &Value) -> i32 {
    let text = message.to_string();
    // SAFETY: the text lives across the call.
    unsafe { canoa_ffi_link_send(link, text.as_ptr(), text.len()) }
}

fn read_link(link: u64) -> Value {
    let (mut text, mut len) = (core::ptr::null_mut(), 0_usize);
    // SAFETY: both point at locals that live across the call.
    let status = unsafe { canoa_ffi_link_read(link, &raw mut text, &raw mut len) };
    assert_eq!(status, STATUS_OK);
    // SAFETY: the library just gave this text of this length.
    let value = serde_json::from_slice(unsafe { core::slice::from_raw_parts(text, len) })
        .expect("the text is JSON");
    // SAFETY: as it was given, once.
    unsafe { canoa_ffi_text_free(text, len) };
    value
}

/// The first message on `link` answering request `id`, parsed.
fn answer_on(link: u64, id: u64) -> Value {
    let deadline = Instant::now() + WAIT;
    loop {
        let read = read_link(link);
        for message in read["messages"].as_array().expect("a list") {
            let message: Value =
                serde_json::from_str(message.as_str().expect("text")).expect("ACP");
            if message["id"] == id && message.get("method").is_none() {
                return message;
            }
        }
        assert!(Instant::now() < deadline, "no answer to {id}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn stdio_agent() -> PathBuf {
    let tests = std::env::current_exe().expect("the test knows where it is");
    let profile = tests
        .ancestors()
        .skip(1)
        .find(|dir| dir.join("examples").is_dir())
        .expect("a test binary is under target/<profile>");
    profile
        .join("examples")
        .join(format!("stdio_agent{}", std::env::consts::EXE_SUFFIX))
}

/// Whether process `pid` is running, asked of the system's own tools.
fn process_runs(pid: u64) -> bool {
    if cfg!(windows) {
        let listed = Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/NH"])
            .output()
            .expect("tasklist runs");
        String::from_utf8_lossy(&listed.stdout).contains(&pid.to_string())
    } else {
        Command::new("kill")
            .args(["-0", &pid.to_string()])
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    }
}

#[test]
fn a_link_refuses_what_it_cannot_open_and_says_which() {
    let mut link = 9_u64;
    // SAFETY: a null entry is what is being refused; `link` lives across the call.
    assert_eq!(
        unsafe { canoa_ffi_link_open(1, core::ptr::null(), 0, 0, &raw mut link) },
        STATUS_BAD_ARGUMENT
    );
    assert_eq!(link, 0, "written first");
    // SAFETY: a null out-parameter is what is being refused.
    assert_eq!(
        unsafe { canoa_ffi_link_open(1, b"x".as_ptr(), 1, 0, core::ptr::null_mut()) },
        STATUS_BAD_ARGUMENT
    );
    assert_eq!(open_link(u64::MAX, "x"), Err(STATUS_UNKNOWN_JOB));
    let bad = [0xff_u8, 0xfe];
    // SAFETY: both point at what lives across the call; text that is not UTF-8 is what is being refused.
    assert_eq!(
        unsafe { canoa_ffi_link_open(1, bad.as_ptr(), bad.len(), 0, &raw mut link) },
        STATUS_BAD_ARGUMENT
    );
    assert_eq!(canoa_ffi_link_close(u64::MAX), STATUS_UNKNOWN_LINK);
    assert_eq!(send_on(u64::MAX, &json!({})), STATUS_UNKNOWN_LINK);
    // SAFETY: a null message is what is being refused.
    assert_eq!(
        unsafe { canoa_ffi_link_send(1, core::ptr::null(), 0) },
        STATUS_BAD_ARGUMENT
    );
    let (mut text, mut len) = (core::ptr::null_mut(), 9_usize);
    // SAFETY: both point at locals that live across the call.
    let status = unsafe { canoa_ffi_link_read(u64::MAX, &raw mut text, &raw mut len) };
    assert_eq!(status, STATUS_UNKNOWN_LINK);
    assert!(text.is_null());
    assert_eq!(len, 0);

    // A host that serves nothing has no entry to open.
    let scratch = Scratch::new();
    let job = serve(&scratch.config(), &scratch.0.join("home"), "a test");
    until(job, "the host to be ready", |out, _, _| {
        out.iter().any(|line| line.contains("ready"))
    });
    assert_eq!(open_link(job, "none"), Err(STATUS_NO_ENTRY));
    assert_eq!(canoa_ffi_job_stop(job), STATUS_OK);
    assert_eq!(to_end(job).exit, Some(0));
    assert_eq!(canoa_ffi_job_free(job), STATUS_OK);
}

#[test]
fn a_link_runs_a_session_on_an_entry_with_no_proof_and_closing_it_ends_the_agent() {
    let agent = stdio_agent();
    assert!(
        agent.exists(),
        "build the examples first: cargo build -p canoa-host --examples"
    );
    let scratch = Scratch::new();
    let config = scratch.0.join("canoa.cfg");
    let quoted = serde_json::to_string(&agent.to_string_lossy()).expect("quoted");
    std::fs::write(
        &config,
        format!("[host.agents.fixture]\nprogram = {quoted}\nlisten = \"127.0.0.1:0\"\n"),
    )
    .expect("written");
    let job = serve(&config, &scratch.0.join("home"), "a test");
    until(job, "the host to be ready", |out, _, _| {
        out.iter().any(|line| line.contains("ready"))
    });
    let link = open_link(job, "fixture").expect("a link");

    let initialize = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize",
        "params": {"protocolVersion": 1, "clientCapabilities": {}}});
    assert_eq!(send_on(link, &initialize), STATUS_OK);
    assert!(answer_on(link, 1).get("result").is_some());
    let dir = scratch.0.to_string_lossy().into_owned();
    let new = json!({"jsonrpc": "2.0", "id": 2, "method": "session/new",
        "params": {"cwd": dir, "mcpServers": []}});
    assert_eq!(send_on(link, &new), STATUS_OK);
    let session = answer_on(link, 2);
    assert!(session["result"]["sessionId"].is_string(), "{session}");
    let ask = json!({"jsonrpc": "2.0", "id": 3, "method": "_fixture/pid", "params": {}});
    assert_eq!(send_on(link, &ask), STATUS_OK);
    let pid = answer_on(link, 3)["result"]["pid"].as_u64().expect("a pid");

    assert_eq!(canoa_ffi_link_close(link), STATUS_OK);
    assert_eq!(canoa_ffi_link_close(link), STATUS_UNKNOWN_LINK);
    assert_eq!(send_on(link, &json!({})), STATUS_UNKNOWN_LINK);
    let deadline = Instant::now() + WAIT;
    while process_runs(pid) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(!process_runs(pid), "the agent outlived its link");

    // Stopping the host ends a link still open: it reads closed, and a send is told it ended.
    let second = open_link(job, "fixture").expect("another link");
    assert_eq!(canoa_ffi_job_stop(job), STATUS_OK);
    assert_eq!(to_end(job).exit, Some(0));
    let deadline = Instant::now() + WAIT;
    while !read_link(second)["closed"].as_bool().unwrap_or(false) {
        assert!(Instant::now() < deadline, "the link never read closed");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(send_on(second, &json!({})), STATUS_ENDED);
    assert_eq!(canoa_ffi_link_close(second), STATUS_OK);
    assert_eq!(canoa_ffi_job_free(job), STATUS_OK);
}

/// One prompt on `link`, and what the agent said in answer.
fn prompt_on(link: u64, id: u64, session: &str, text: &str) -> String {
    let request = json!({"jsonrpc": "2.0", "id": id, "method": "session/prompt",
        "params": {"sessionId": session, "prompt": [{"type": "text", "text": text}]}});
    assert_eq!(send_on(link, &request), STATUS_OK);
    let deadline = Instant::now() + WAIT;
    let mut said = String::new();
    loop {
        for message in read_link(link)["messages"].as_array().expect("a list") {
            let message: Value =
                serde_json::from_str(message.as_str().expect("text")).expect("ACP");
            let update = &message["params"]["update"];
            if update["sessionUpdate"] == "agent_message_chunk" {
                said.push_str(update["content"]["text"].as_str().unwrap_or(""));
            }
            if message["id"] == id && message.get("method").is_none() {
                return said;
            }
        }
        assert!(Instant::now() < deadline, "no answer to {text}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The delegation tools of an agent that takes no HTTP MCP server, from the application's own library: the host in this process
/// runs the bridge as `PROGRAM --canoa-child mcp-bridge`, which is the library's child entry, with no `canoa` program anywhere.
#[test]
fn the_bridge_runs_from_the_applications_own_library_entry() {
    let agent = stdio_agent();
    assert!(
        agent.exists(),
        "build the examples first: cargo build -p canoa-host --examples"
    );
    let scratch = Scratch::new();
    let config = scratch.0.join("canoa.cfg");
    let quoted = serde_json::to_string(&agent.to_string_lossy()).expect("quoted");
    std::fs::write(
        &config,
        format!(
            "[host.agents.fixture]\nprogram = {quoted}\nargs = [\"--scripted\"]\nlisten = \"127.0.0.1:0\"\n"
        ),
    )
    .expect("written");
    let entry = child_entry();
    let job = start(&json!({
        "args": ["serve", "--allow-empty", "--until-stdin-closes", "--config", config],
        "home": scratch.0.join("home"),
        "holder": "a test",
        "program": entry,
        "program_args": [canoa_ffi::jobs::CHILD_FLAG],
    }));
    until(job, "the host to be ready", |out, _, _| {
        out.iter().any(|line| line.contains("ready"))
    });
    let link = open_link(job, "fixture").expect("a link");
    let initialize = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize",
        "params": {"protocolVersion": 1, "clientCapabilities": {},
            "_meta": {"dev.boriken.canoa/delegate": true}}});
    assert_eq!(send_on(link, &initialize), STATUS_OK);
    assert!(answer_on(link, 1).get("result").is_some());
    let dir = scratch.0.to_string_lossy().into_owned();
    let new = json!({"jsonrpc": "2.0", "id": 2, "method": "session/new",
        "params": {"cwd": dir, "mcpServers": []}});
    assert_eq!(send_on(link, &new), STATUS_OK);
    let session = answer_on(link, 2)["result"]["sessionId"]
        .as_str()
        .expect("a session")
        .to_owned();

    let bridge = prompt_on(link, 3, &session, "Bridge");
    let expected = format!(
        " command={} {} mcp-bridge",
        entry.display(),
        canoa_ffi::jobs::CHILD_FLAG
    );
    assert!(bridge.ends_with(&expected), "{bridge}");
    // A call goes: stand-in, library entry, loopback server, and the host answers that the task is not there.
    let called = prompt_on(
        link,
        4,
        &session,
        "Call task_status {\"taskId\":\"task-none\"}",
    );
    assert!(called.starts_with("error:"), "{called}");
    let ended = prompt_on(link, 5, &session, "BridgeClose");
    assert!(ended.starts_with("bridge ended: "), "{ended}");

    assert_eq!(canoa_ffi_link_close(link), STATUS_OK);
    assert_eq!(canoa_ffi_job_stop(job), STATUS_OK);
    assert_eq!(to_end(job).exit, Some(0));
    assert_eq!(canoa_ffi_job_free(job), STATUS_OK);
}

// The peer exports. Every test that makes a key or a run is the one below: the library holds 16 of each for the whole process,
// so two of them at once would take each other's share.

type TextCall = unsafe extern "C" fn(u64, *mut *mut u8, *mut usize) -> i32;
type RecordCall = unsafe extern "C" fn(u64, *const u8, usize, *mut *mut u8, *mut usize) -> i32;

#[test]
fn the_abi_is_version_5_with_the_peer_statuses() {
    assert_eq!(canoa_ffi_abi(), 5);
    assert_eq!(STATUS_UNKNOWN_PEER, 9);
    assert_eq!(STATUS_REFUSED, 10);
}

#[test]
fn a_peer_export_that_gives_text_refuses_a_bad_cell_and_still_writes_the_good_one() {
    let calls: [(&str, TextCall); 5] = [
        ("peer_id", canoa_ffi_peer_id),
        ("peer_take", canoa_ffi_peer_take),
        ("peer_proved", canoa_ffi_peer_proved),
        ("peer_failure", canoa_ffi_peer_failure),
        ("peer_close", canoa_ffi_peer_close),
    ];
    for (name, call) in calls {
        let mut len = 9_usize;
        // SAFETY: a null cell is what is refused; `len` lives across the call.
        let status = unsafe { call(u64::MAX, core::ptr::null_mut(), &raw mut len) };
        assert_eq!(
            (status, len),
            (STATUS_BAD_ARGUMENT, 0),
            "{name}: written first"
        );
        let mut text = core::ptr::dangling_mut::<u8>();
        // SAFETY: a null cell is what is refused; `text` lives across the call.
        let status = unsafe { call(u64::MAX, &raw mut text, core::ptr::null_mut()) };
        assert_eq!(status, STATUS_BAD_ARGUMENT, "{name}");
        assert!(text.is_null(), "{name}: written first");
        let mut both = [0_usize; 1];
        let alias = both.as_mut_ptr();
        // SAFETY: the two name one word, which is what is refused.
        let status = unsafe { call(u64::MAX, alias.cast(), alias) };
        assert_eq!(status, STATUS_BAD_ARGUMENT, "{name}");
        let misaligned = both
            .as_mut_ptr()
            .cast::<u8>()
            .wrapping_add(1)
            .cast::<usize>();
        let mut text = core::ptr::null_mut();
        // SAFETY: a misaligned cell is what is refused; it is never written through.
        let status = unsafe { call(u64::MAX, &raw mut text, misaligned) };
        assert_eq!(status, STATUS_BAD_ARGUMENT, "{name}");
        // Good cells and a number no key, run or session has.
        let (mut text, mut len) = (core::ptr::dangling_mut::<u8>(), 9_usize);
        // SAFETY: both point at locals that live across the call.
        let status = unsafe { call(u64::MAX, &raw mut text, &raw mut len) };
        assert_eq!(status, STATUS_UNKNOWN_PEER, "{name}");
        assert!(text.is_null(), "{name}");
        assert_eq!(len, 0, "{name}");
    }

    let calls: [(&str, RecordCall); 2] = [
        ("peer_seal", canoa_ffi_peer_seal),
        ("peer_open", canoa_ffi_peer_open),
    ];
    for (name, call) in calls {
        let input = b"abcdef";
        // SAFETY: a null input is what is refused; the cells live across the call.
        let (status, text, len) = unsafe {
            let (mut text, mut len) = (core::ptr::dangling_mut::<u8>(), 9_usize);
            let status = call(u64::MAX, core::ptr::null(), 0, &raw mut text, &raw mut len);
            (status, text, len)
        };
        assert_eq!(
            (status, text.is_null(), len),
            (STATUS_BAD_ARGUMENT, true, 0),
            "{name}"
        );
        let (mut text, mut len) = (core::ptr::dangling_mut::<u8>(), 9_usize);
        // SAFETY: both point at locals that live across the call.
        let status = unsafe {
            call(
                u64::MAX,
                input.as_ptr(),
                input.len(),
                &raw mut text,
                &raw mut len,
            )
        };
        assert_eq!(status, STATUS_UNKNOWN_PEER, "{name}");
        assert!(text.is_null());
        assert_eq!(len, 0);

        // A cell inside the input would be written over what is read: refused, and the input left as it was.
        #[repr(align(16))]
        struct Aligned([u8; 64]);
        let mut buffer = Aligned([7; 64]);
        let start = buffer.0.as_mut_ptr();
        let cells = start.wrapping_add(16).cast::<usize>();
        let mut text = core::ptr::null_mut();
        // SAFETY: the length cell lies inside the input, which is what is refused; the library writes nothing there.
        let status = unsafe { call(1, start.cast_const(), 64, &raw mut text, cells) };
        assert_eq!(status, STATUS_BAD_ARGUMENT, "{name}");
        assert_eq!(buffer.0, [7; 64], "{name}: the input is as it was");
    }
}

#[test]
fn a_peer_export_with_a_fixed_buffer_takes_only_its_length_and_zeroes_what_it_takes() {
    // A buffer of another length is refused and left alone.
    let mut short = [0xAA_u8; 43];
    // SAFETY: `short` is writable for its length.
    let status = unsafe { canoa_ffi_peer_spki(1, short.as_mut_ptr(), short.len()) };
    assert_eq!(status, STATUS_BAD_ARGUMENT);
    assert_eq!(short, [0xAA; 43]);
    // SAFETY: a null buffer is what is refused.
    assert_eq!(
        unsafe { canoa_ffi_peer_spki(1, core::ptr::null_mut(), 44) },
        STATUS_BAD_ARGUMENT
    );
    // The right length and a number that names nothing: zeros, and the status.
    let mut spki = [0xAA_u8; 44];
    // SAFETY: `spki` is writable for its length.
    let status = unsafe { canoa_ffi_peer_spki(u64::MAX, spki.as_mut_ptr(), spki.len()) };
    assert_eq!((status, spki), (STATUS_UNKNOWN_PEER, [0; 44]));

    let point = [3_u8; 32];
    let mut out = [0xAA_u8; 32];
    for (point_len, out_len) in [(31, 32), (32, 31), (33, 32), (32, 33)] {
        let mut big = [0xAA_u8; 40];
        let bigger = [3_u8; 40];
        // SAFETY: both are writable and readable for what is said of them, which is what is refused.
        let status = unsafe {
            canoa_ffi_peer_agree(1, bigger.as_ptr(), point_len, big.as_mut_ptr(), out_len)
        };
        assert_eq!(status, STATUS_BAD_ARGUMENT, "{point_len} {out_len}");
        // A buffer of another length is never written; a good one is zeroed whatever else is refused.
        let untouched = big.iter().skip(32).all(|byte| *byte == 0xAA);
        assert!(
            untouched,
            "{point_len} {out_len}: beyond the 32 bytes is never written"
        );
        if out_len == 32 {
            assert_eq!(big[..32], [0; 32], "{point_len} {out_len}");
        } else {
            assert_eq!(big, [0xAA; 40], "{point_len} {out_len}");
        }
    }
    // SAFETY: both live across the call.
    let status =
        unsafe { canoa_ffi_peer_agree(u64::MAX, point.as_ptr(), 32, out.as_mut_ptr(), 32) };
    assert_eq!((status, out), (STATUS_UNKNOWN_PEER, [0; 32]));
    // A point that is the output's own bytes is an overlap.
    let mut same = [3_u8; 32];
    let alias = same.as_mut_ptr();
    // SAFETY: the two name the same 32 bytes, which is what is refused.
    let status = unsafe { canoa_ffi_peer_agree(1, alias.cast_const(), 32, alias, 32) };
    assert_eq!(status, STATUS_BAD_ARGUMENT);
    assert_eq!(same, [3; 32]);

    // The session's key is written 44 bytes or not at all, and the number is written whatever else is refused.
    let (mut session, mut spki) = (9_u64, [0xAA_u8; 43]);
    // SAFETY: both point at locals that live across the call.
    let status =
        unsafe { canoa_ffi_peer_session(1, &raw mut session, spki.as_mut_ptr(), spki.len()) };
    assert_eq!(
        (status, session, spki),
        (STATUS_BAD_ARGUMENT, 0, [0xAA; 43])
    );
    let mut spki = [0xAA_u8; 44];
    // SAFETY: both point at what lives across the call.
    let status = unsafe { canoa_ffi_peer_session(1, core::ptr::null_mut(), spki.as_mut_ptr(), 44) };
    assert_eq!((status, spki), (STATUS_BAD_ARGUMENT, [0; 44]));
    let (mut session, mut spki) = (9_u64, [0xAA_u8; 44]);
    // SAFETY: both point at locals that live across the call.
    let status =
        unsafe { canoa_ffi_peer_session(u64::MAX, &raw mut session, spki.as_mut_ptr(), 44) };
    assert_eq!((status, session, spki), (STATUS_UNKNOWN_PEER, 0, [0; 44]));
}

#[test]
fn a_handle_out_parameter_is_written_first_and_never_lies_inside_what_is_read() {
    let mut out = 9_u64;
    // SAFETY: a null request is what is refused; `out` lives across the call.
    let status = unsafe { canoa_ffi_peer_prove(1, core::ptr::null(), 0, &raw mut out) };
    assert_eq!((status, out), (STATUS_BAD_ARGUMENT, 0));
    out = 9;
    // SAFETY: as above.
    let status = unsafe { canoa_ffi_peer_pair(1, core::ptr::null(), 0, &raw mut out) };
    assert_eq!((status, out), (STATUS_BAD_ARGUMENT, 0));
    // SAFETY: a null out-parameter is what is refused.
    let status = unsafe { canoa_ffi_peer_prove(1, b"x".as_ptr(), 1, core::ptr::null_mut()) };
    assert_eq!(status, STATUS_BAD_ARGUMENT);
    out = 9;
    // SAFETY: a null home with a length is what is refused.
    let status = unsafe { canoa_ffi_peer_key(core::ptr::null(), 3, &raw mut out) };
    assert_eq!((status, out), (STATUS_BAD_ARGUMENT, 0));
    out = 9;
    // SAFETY: an empty path is what is refused.
    let status = unsafe { canoa_ffi_peer_key(b"x".as_ptr(), 0, &raw mut out) };
    assert_eq!((status, out), (STATUS_BAD_ARGUMENT, 0));
    out = 9;
    // SAFETY: bytes that are not UTF-8 are what is refused.
    let status = unsafe { canoa_ffi_peer_key(b"\xff\xfe".as_ptr(), 2, &raw mut out) };
    assert_eq!((status, out), (STATUS_BAD_ARGUMENT, 0));

    #[repr(align(16))]
    struct Aligned([u8; 64]);
    let mut buffer = Aligned([b'a'; 64]);
    let start = buffer.0.as_mut_ptr();
    let inside = start.wrapping_add(8).cast::<u64>();
    for call in 0..3 {
        // SAFETY: the number's cell lies inside the text read, which is what is refused; nothing is written there.
        let status = unsafe {
            match call {
                0 => canoa_ffi_peer_key(start.cast_const(), 64, inside),
                1 => canoa_ffi_peer_prove(1, start.cast_const(), 64, inside),
                _ => canoa_ffi_peer_pair(1, start.cast_const(), 64, inside),
            }
        };
        assert_eq!(status, STATUS_BAD_ARGUMENT, "{call}");
        assert_eq!(buffer.0, [b'a'; 64], "{call}: the text is as it was");
    }
}

#[test]
fn a_step_takes_a_null_first_message_and_nothing_else_null() {
    // SAFETY: a null message with a length is what is refused.
    assert_eq!(
        unsafe { canoa_ffi_peer_step(1, core::ptr::null(), 5) },
        STATUS_BAD_ARGUMENT
    );
    // SAFETY: null and 0 is the first step; the number names nothing.
    assert_eq!(
        unsafe { canoa_ffi_peer_step(u64::MAX, core::ptr::null(), 0) },
        STATUS_UNKNOWN_PEER
    );
    // SAFETY: the bytes live across the call.
    assert_eq!(
        unsafe { canoa_ffi_peer_step(u64::MAX, b"x".as_ptr(), 1) },
        STATUS_UNKNOWN_PEER
    );
    assert_eq!(canoa_ffi_peer_free(0), STATUS_UNKNOWN_PEER);
    assert_eq!(canoa_ffi_peer_free(u64::MAX), STATUS_UNKNOWN_PEER);
}

#[test]
fn keys_runs_and_sessions_share_one_space_of_numbers_with_caps_and_ignore_hostile_bytes() {
    let scratch = Scratch::new();
    let (home_a, home_b) = (scratch.0.join("a"), scratch.0.join("b"));
    let mut held = peer::Handles::default();
    let key = held.hold(peer::key(&home_a));
    let again = held.hold(peer::key(&home_a));
    assert_ne!(key, again, "each open is a number of its own");

    // The id is `sha256:` and 64 hex digits, and the public key is an X25519 SubjectPublicKeyInfo of the same key.
    let (status, id) = peer::id(key);
    assert_eq!(status, STATUS_OK);
    let id = id.expect("an id");
    assert!(
        id.strip_prefix("sha256:")
            .is_some_and(|hex| hex.len() == 64 && hex.bytes().all(|byte| byte.is_ascii_hexdigit())),
        "{id}"
    );
    assert_eq!(
        peer::id(again).1.as_deref(),
        Some(id.as_str()),
        "one home, one key"
    );
    let (status, spki) = peer::spki(key);
    assert_eq!(status, STATUS_OK);
    assert_eq!(
        spki[..12],
        [
            0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x6e, 0x03, 0x21, 0x00
        ]
    );
    let on_disk = canoa_host::Home::at(&home_a)
        .noise_identity()
        .expect("the key");
    assert_eq!(on_disk.peer_id().to_string(), id);
    assert_ne!(
        peer::id(held.hold(peer::key(&home_b))).1,
        Some(id.clone()),
        "another home, another key"
    );

    // A kind is no other kind.
    assert_eq!(peer::step(key, None), STATUS_UNKNOWN_PEER);
    assert_eq!(peer::seal(key, b"x").0, STATUS_UNKNOWN_PEER);
    assert_eq!(peer::prove(again + 1_000_000, &id).0, STATUS_UNKNOWN_PEER);
    assert_eq!(
        peer::agree(key, &[5; 32]).0,
        STATUS_REFUSED,
        "no proof has proved a point"
    );

    // What is not an id or a PIN is a bad argument and makes nothing.
    assert_eq!(peer::prove(key, "not an id"), (STATUS_BAD_ARGUMENT, 0));
    assert_eq!(peer::pair(key, "12"), (STATUS_BAD_ARGUMENT, 0));
    assert_eq!(peer::pair(key, "abcdef"), (STATUS_BAD_ARGUMENT, 0));

    // A run makes the first message and refuses anything out of order.
    let (status, run) = peer::prove(key, &id);
    assert_eq!(status, STATUS_OK);
    held.hold(run);
    assert_eq!(
        peer::take(run),
        (STATUS_OK, None),
        "nothing to send before a step"
    );
    assert_eq!(peer::step(run, None), STATUS_OK);
    let first = peer::take_all(run);
    assert_eq!(first.len(), 1, "a Noise proof opens with one message");
    assert_eq!(peer::take(run), (STATUS_OK, None));
    assert_eq!(peer::step(run, None), STATUS_REFUSED, "a second first step");
    assert!(peer::failure(run).1.is_some());
    assert_eq!(
        peer::step(run, Some(&first[0])),
        STATUS_REFUSED,
        "a refused run takes nothing more"
    );
    assert_eq!(peer::session(run).0, STATUS_NO_ENTRY);

    // What a hostile host sends is refused, never a panic, whatever its length; the run ends with the refusal.
    for len in [0, 1, 31, 32, 33, 48, 95, 96, 97, 4096, 65_535, 70_000] {
        for pairing in [false, true] {
            let (status, run) = if pairing {
                peer::pair(key, "123456")
            } else {
                peer::prove(key, &id)
            };
            assert_eq!(status, STATUS_OK, "{len}");
            assert_eq!(peer::step(run, None), STATUS_OK);
            let noise: Vec<u8> = (0..len)
                .map(|index| u8::try_from(index % 251).unwrap_or(0).wrapping_mul(7))
                .collect();
            let status = peer::step(run, Some(&noise));
            assert_eq!(status, STATUS_REFUSED, "{len} bytes, pairing {pairing}");
            assert!(peer::failure(run).1.is_some());
            assert_eq!(peer::session(run).0, STATUS_NO_ENTRY);
            assert_eq!(peer::free(run), STATUS_OK);
        }
    }

    // At most 16 runs at once, a freed one makes room, and a number is never used twice.
    let mut runs = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    seen.insert(run);
    while runs.len() < 16 {
        let (status, number) = peer::prove(key, &id);
        if status != STATUS_OK {
            assert_eq!((status, number), (STATUS_BUSY, 0));
            break;
        }
        assert!(seen.insert(number), "{number} was used before");
        runs.push(number);
    }
    // The run held above counts too, so the cap was reached before 16 more.
    assert_eq!(peer::prove(key, &id), (STATUS_BUSY, 0));
    assert_eq!(peer::pair(key, "123456"), (STATUS_BUSY, 0));
    assert_eq!(peer::free(runs.pop().expect("a run")), STATUS_OK);
    let (status, number) = peer::prove(key, &id);
    assert_eq!(status, STATUS_OK);
    assert!(seen.insert(number), "a freed number is not used again");
    for number in runs.drain(..).chain([number]) {
        assert_eq!(peer::free(number), STATUS_OK);
    }

    // At most 16 keys.
    let mut keys = Vec::new();
    loop {
        let (status, number) = peer::key_at(&home_a);
        if status != STATUS_OK {
            assert_eq!((status, number), (STATUS_BUSY, 0));
            break;
        }
        keys.push(number);
        assert!(keys.len() <= 16, "no more than 16 keys");
    }
    for number in keys {
        assert_eq!(peer::free(number), STATUS_OK);
    }
    assert_eq!(peer::key_at(&home_a).0, STATUS_OK);
}
