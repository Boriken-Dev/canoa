//! A host run in this process and stopped keeps nothing of its home: its databases are closed and the programs it started
//! have ended by the time the job says it ended, so the folder can be removed, which Windows refuses for an open file. A
//! second host then starts in the same process as the first did.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use canoa_ffi::exports::{
    STATUS_OK, canoa_ffi_job_free, canoa_ffi_job_read, canoa_ffi_job_start, canoa_ffi_job_stop,
    canoa_ffi_link_open, canoa_ffi_link_read, canoa_ffi_link_send, canoa_ffi_text_free,
};
use serde_json::{Value, json};

mod common;

/// How long a host may take to say what is waited for: it starts programs, which a loaded machine runs slowly.
const WAIT: Duration = Duration::from_secs(300);
/// How long a host with nothing busy may take to stop. Well above what ending its two agents needs, and below the six
/// seconds a stop gives a part of itself that does not end.
const IDLE_STOP: Duration = Duration::from_secs(4);

fn start(request: &Value) -> u64 {
    let text = request.to_string();
    let mut job = u64::MAX;
    // SAFETY: both point at what lives across the call.
    let status = unsafe { canoa_ffi_job_start(text.as_ptr(), text.len(), &raw mut job) };
    assert_eq!(status, STATUS_OK, "{request}");
    job
}

/// The text the library gave, as JSON; frees it.
fn taken(text: *mut u8, len: usize) -> Value {
    // SAFETY: the library just gave this text of this length.
    let value = serde_json::from_slice(unsafe { core::slice::from_raw_parts(text, len) })
        .expect("the text is JSON");
    // SAFETY: as it was given, once.
    unsafe { canoa_ffi_text_free(text, len) };
    value
}

/// What the job said since the last call.
fn said(job: u64) -> Value {
    let (mut text, mut len) = (core::ptr::null_mut(), 0_usize);
    // SAFETY: both point at locals that live across the call.
    let status = unsafe { canoa_ffi_job_read(job, &raw mut text, &raw mut len) };
    assert_eq!(status, STATUS_OK);
    taken(text, len)
}

fn wait_for(job: u64, log: &mut Vec<String>, done: impl Fn(&Value) -> bool) {
    let deadline = Instant::now() + WAIT;
    loop {
        let said = said(job);
        log.extend(
            said["err"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|line| line.as_str().map(str::to_owned)),
        );
        if done(&said) {
            return;
        }
        assert!(Instant::now() < deadline, "waiting: {said} {log:#?}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// A connection to one entry of the host, asked one request at a time.
struct Wire {
    link: u64,
    next: u64,
}

impl Wire {
    fn open(job: u64, entry: &str) -> Self {
        let mut link = u64::MAX;
        // SAFETY: both point at what lives across the call.
        let status =
            unsafe { canoa_ffi_link_open(job, entry.as_ptr(), entry.len(), 0, &raw mut link) };
        assert_eq!(status, STATUS_OK, "{entry}");
        Self { link, next: 0 }
    }

    fn send(&self, message: &Value) {
        let text = message.to_string();
        // SAFETY: the text lives across the call.
        let status = unsafe { canoa_ffi_link_send(self.link, text.as_ptr(), text.len()) };
        assert_eq!(status, STATUS_OK);
    }

    /// The result of `method`, or the error it was answered with.
    fn request(&mut self, method: &str, params: Value) -> Result<Value, Value> {
        self.next += 1;
        let id = self.next;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        let deadline = Instant::now() + WAIT;
        loop {
            let (mut text, mut len) = (core::ptr::null_mut(), 0_usize);
            // SAFETY: both point at locals that live across the call.
            let status = unsafe { canoa_ffi_link_read(self.link, &raw mut text, &raw mut len) };
            assert_eq!(status, STATUS_OK);
            let read = taken(text, len);
            for message in read["messages"].as_array().into_iter().flatten() {
                let message: Value =
                    serde_json::from_str(message.as_str().expect("text")).expect("ACP");
                if message["method"] == "session/request_permission" {
                    // The harness stand-in asks one for each turn: the first answer that allows.
                    let option = message["params"]["options"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .find(|option| {
                            option["kind"]
                                .as_str()
                                .is_some_and(|kind| kind.starts_with("allow"))
                        })
                        .expect("an option that allows");
                    self.send(&json!({"jsonrpc": "2.0", "id": message["id"], "result":
                        {"outcome": {"outcome": "selected", "optionId": option["optionId"]}}}));
                    continue;
                }
                if message.get("method").is_none() && message["id"] == id {
                    return match message.get("error") {
                        Some(error) => Err(error.clone()),
                        None => Ok(message["result"].clone()),
                    };
                }
            }
            assert!(Instant::now() < deadline, "no answer to {method}");
            std::thread::sleep(Duration::from_millis(15));
        }
    }
}

/// The example `name` of the workspace's build.
fn example(name: &str) -> PathBuf {
    let tests = std::env::current_exe().expect("the test knows where it is");
    let profile = tests
        .ancestors()
        .skip(1)
        .find(|dir| dir.join("examples").is_dir())
        .expect("a test binary is under target/<profile>");
    let found = profile
        .join("examples")
        .join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    assert!(
        found.exists(),
        "build the examples first: cargo build -p canoa-host --examples"
    );
    found
}

/// Removes every file that can be removed under `dir` and names those that cannot.
fn held(dir: &Path, found: &mut Vec<String>) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            held(&path, found);
        } else if let Err(error) = std::fs::remove_file(&path) {
            found.push(format!("{}: {error}", path.display()));
        }
    }
}

/// A link to `entry` with a session in `work` that has had one turn.
fn used(job: u64, entry: &str, work: &Path) -> Wire {
    let mut agent = Wire::open(job, entry);
    agent
        .request(
            "initialize",
            json!({"protocolVersion": 1, "clientCapabilities": {}}),
        )
        .expect("initialize");
    let session = agent
        .request("session/new", json!({"cwd": work, "mcpServers": []}))
        .expect("session/new");
    agent
        .request(
            "session/prompt",
            json!({"sessionId": session["sessionId"], "prompt": [{"type": "text", "text": "Say hello"}]}),
        )
        .expect("session/prompt");
    agent
}

/// One host on a home in `dir`, used enough that it opens its stores and starts an agent, then stopped with its links and
/// its session still open. `dir` is gone when this returns.
fn hosted_and_stopped(dir: &Path) {
    let work = dir.join("work");
    std::fs::create_dir_all(&work).expect("a work directory");
    let config = dir.join("canoa.cfg");
    let agent = example("stdio_agent");
    let state = dir.join("agent-state.json");
    // A harness entry runs its agent from inside the host's process, so a copy of the stand-in lies in the folder:
    // Windows refuses to remove it while it runs.
    let claude = dir.join(format!("claude{}", std::env::consts::EXE_SUFFIX));
    std::fs::copy(example("harness_standin"), &claude).expect("the stand-in is copied");
    std::fs::write(
        &config,
        format!(
            "[host.agents.Scripted]\nprogram = {}\nargs = [\"--scripted\", \"--state={}\"]\nlisten = \"127.0.0.1:0\"\n\
             [host.agents.Claude]\nharness = \"claude\"\nexecutable = {}\nlisten = \"127.0.0.1:0\"\n",
            serde_json::to_string(&agent.to_string_lossy()).expect("quoted"),
            state.to_string_lossy().replace('\\', "/"),
            serde_json::to_string(&claude.to_string_lossy()).expect("quoted"),
        ),
    )
    .expect("written");
    let job = start(&json!({
        "args": ["serve", "--allow-empty", "--until-stdin-closes", "--supervised", "--config", config],
        "home": dir.join("home"),
        "holder": "a test",
        "program": example("child_entry"),
        "program_args": [canoa_ffi::jobs::CHILD_FLAG],
    }));
    let mut log = Vec::new();
    wait_for(job, &mut log, |said| {
        said["out"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|line| line.as_str().is_some_and(|line| line.contains("ready")))
    });

    let mut control = Wire::open(job, "@control");
    for method in [
        "asks/list",
        "memory/list",
        "history/status",
        "history/sessions",
        "ledger/list",
        "schedules/list",
        "usage/summary",
    ] {
        let answered = control.request(method, json!({}));
        println!("{method}: {answered:?}");
    }
    // Both stay open while the host stops.
    let _program = used(job, "Scripted", &work);
    let _harness = used(job, "Claude", &work);

    let asked = Instant::now();
    assert_eq!(canoa_ffi_job_stop(job), STATUS_OK);
    wait_for(job, &mut log, |said| said["exit"].is_i64());
    let took = asked.elapsed();
    println!("the host stopped in {took:?}");
    assert_eq!(canoa_ffi_job_free(job), STATUS_OK);
    assert!(
        !log.iter()
            .any(|line| line.contains("still in use") || line.contains("did not end in time")),
        "the host gave up waiting for a part of itself: {log:#?}"
    );
    assert!(
        took < IDLE_STOP,
        "an idle host took {took:?} to stop: {log:#?}"
    );

    // At once: what `exit` promises, not what a moment later would allow.
    if let Err(error) = std::fs::remove_dir_all(dir) {
        let mut left = Vec::new();
        held(dir, &mut left);
        panic!("the stopped host still holds its folder: {error}; held: {left:#?}; log: {log:#?}");
    }
}

#[test]
fn a_stopped_host_holds_nothing_of_its_home_and_another_starts_after_it() {
    common::memory_credentials();
    // A job takes the process's standard error for its log, where a failure's words would be lost.
    std::panic::set_hook(Box::new(|failure| println!("{failure}")));
    let dir = std::env::temp_dir().join(format!("canoa-ffi-stop-{}", std::process::id()));
    let (claude, codex) = (dir.join("claude-home"), dir.join("codex-home"));
    // SAFETY: the one test of this binary, before it starts a thread of its own.
    unsafe {
        std::env::set_var("CLAUDE_CONFIG_DIR", &claude);
        std::env::set_var("CODEX_HOME", &codex);
    }
    for _ in 0..2 {
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&claude).expect("a directory");
        std::fs::create_dir_all(&codex).expect("a directory");
        std::fs::write(claude.join(".credentials.json"), r#"{"fixture":true}"#).expect("a login");
        hosted_and_stopped(&dir);
    }
}
