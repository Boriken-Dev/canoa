//! The built `canoa` keeping Claude Code and Codex processes started ahead of a session (`[host.warm]`), against the stand-in
//! for each command line: what the second session of an entry finds, with none ahead, and when a warm process ends.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

mod support;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use support::{Host, Scratch, cwd, example, quoted, with_link};

fn standin(scratch: &Scratch, name: &str) -> PathBuf {
    let path = scratch
        .0
        .join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    std::fs::copy(example("harness_standin", false), &path).expect("the stand-in is copied");
    path
}

fn records(file: &Path) -> Vec<Value> {
    std::fs::read_to_string(file)
        .unwrap_or_default()
        .lines()
        .map(|line| serde_json::from_str(line).expect("one JSON line"))
        .collect()
}

/// The records that say a process started: Claude Code's one with its arguments, Codex's one with its arguments too.
fn starts(file: &Path) -> Vec<Value> {
    records(file)
        .into_iter()
        .filter(|entry| entry.get("args").is_some())
        .collect()
}

fn count(file: &Path, method: &str) -> usize {
    records(file)
        .iter()
        .filter(|entry| entry["method"] == method)
        .count()
}

fn until(what: &str, done: impl Fn() -> bool) {
    let limit = Instant::now() + support::WAIT;
    while !done() {
        assert!(Instant::now() < limit, "{what}");
        std::thread::sleep(Duration::from_millis(25));
    }
}

fn pid_of(start: &Value) -> u32 {
    u32::try_from(start["pid"].as_u64().expect("a pid")).expect("a pid")
}

/// The session id Claude Code was started with.
fn session_id_of(start: &Value) -> String {
    let args: Vec<&str> = start["args"]
        .as_array()
        .expect("arguments")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    args.iter()
        .position(|arg| *arg == "--session-id")
        .map(|at| args[at + 1].to_owned())
        .or_else(|| {
            args.iter()
                .find_map(|arg| arg.strip_prefix("--session-id=").map(str::to_owned))
        })
        .expect("a session id on the command line")
}

/// A session opened on `rpc`'s connection, by its id.
fn new_session(
    rpc: &support::Rpc<'_, coqui_transport_web::websocket::Channel>,
    dir: &str,
) -> String {
    let opened = rpc
        .request("session/new", json!({"cwd": dir, "mcpServers": []}))
        .expect("a session opens");
    opened["sessionId"].as_str().expect("an id").to_owned()
}

/// A session opened on a connection of its own, which ends with it.
fn open(host: &Host, client: &cabuya::auth::Identity, dir: &str) -> String {
    with_link(host.url("Agent"), client, host.peer, |rpc| {
        rpc.initialize().expect("initialize is answered");
        new_session(rpc, dir)
    })
    .expect("a paired key is served")
}

fn host_of(harness: &str, warm: &str, scratch: Scratch) -> (Host, PathBuf, PathBuf) {
    let program = standin(&scratch, harness);
    let record = scratch.0.join("record.jsonl");
    let config = format!(
        "[host.agents.Agent]\nharness = \"{harness}\"\nexecutable = {}\n{warm}",
        quoted(&program.to_string_lossy())
    );
    let env = vec![("STANDIN_RECORD", OsString::from(record.clone()))];
    let host = Host::start_in_with(scratch, &config, 1, &["--until-stdin-closes"], &env);
    (host, record, program)
}

/// Two sessions on one connection, as the app opens them: what the second finds, by the session id Claude Code was started with.
fn two_claude_sessions(
    host: &Host,
    record: &Path,
    client: &cabuya::auth::Identity,
    replaced: bool,
) -> (String, String, Vec<Value>) {
    let dir = cwd(&host.scratch);
    with_link(host.url("Agent"), client, host.peer, |rpc| {
        rpc.initialize().expect("initialize is answered");
        let first = new_session(rpc, &dir);
        // What waits behind a session that was started cold is started once that session has what it needs.
        std::thread::sleep(Duration::from_secs(2));
        let before = starts(record);
        let second = new_session(rpc, &dir);
        if replaced {
            until("the one taken is replaced", || starts(record).len() >= 3);
        }
        (first, second, before)
    })
    .expect("a paired key is served")
}

#[test]
fn a_second_claude_code_session_takes_the_process_started_ahead() {
    let (mut host, record, _) = host_of(
        "claude",
        "
[host.warm]
ahead = 1
memory_floor = 0
",
        Scratch::new(),
    );
    let client = support::key();
    host.pair(&client);
    let (first, second, before) = two_claude_sessions(&host, &record, &client, true);
    assert_eq!(
        before.len(),
        2,
        "the session's own, and one ahead as [host.warm] says"
    );
    assert_eq!(
        second,
        session_id_of(&before[1]),
        "the second session is on the process that was already running"
    );
    assert_eq!(first, session_id_of(&before[0]));
    let last = pid_of(&starts(&record)[2]);
    host.close_input();
    until("the process waiting ends with the host", || {
        !support::running(last)
    });
}

#[test]
fn with_none_ahead_the_second_session_starts_its_own_process() {
    let (host, record, _) = host_of("claude", "\n[host.warm]\nahead = 0\n", Scratch::new());
    let client = support::key();
    host.pair(&client);
    let (first, second, before) = two_claude_sessions(&host, &record, &client, false);
    assert_eq!(before.len(), 1, "nothing started ahead");
    let started = starts(&record);
    assert_eq!(started.len(), 2, "the second started its own");
    assert_eq!(second, session_id_of(&started[1]));
    assert_ne!(first, second);
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(starts(&record).len(), 2, "and none behind it");
}

#[test]
fn a_codex_app_server_waits_initialised_for_the_second_thread() {
    let (host, record, _) = host_of(
        "codex",
        "
[host.warm]
ahead = 1
memory_floor = 0
",
        Scratch::new(),
    );
    let client = support::key();
    host.pair(&client);
    let dir = cwd(&host.scratch);
    // The stand-in answers one thread id, so each thread has a connection of its own.
    with_link(host.url("Agent"), &client, host.peer, |rpc| {
        rpc.initialize().expect("initialize is answered");
        new_session(rpc, &dir);
        until("an app server waits, initialised", || {
            starts(&record).len() >= 2 && count(&record, "initialize") >= 2
        });
        assert_eq!(count(&record, "thread/start"), 1, "it holds no thread");
    })
    .expect("a paired key is served");
    with_link(host.url("Agent"), &client, host.peer, |rpc| {
        rpc.initialize().expect("initialize is answered");
        new_session(rpc, &dir);
        assert_eq!(count(&record, "thread/start"), 2);
        until("the one taken is replaced", || starts(&record).len() >= 3);
        until("each process is initialised once", || {
            count(&record, "initialize") == starts(&record).len()
        });
    })
    .expect("a paired key is served");
}

#[test]
fn a_codex_second_thread_with_none_ahead_starts_its_own_app_server() {
    let (host, record, _) = host_of(
        "codex",
        "
[host.warm]
ahead = 0
",
        Scratch::new(),
    );
    let client = support::key();
    host.pair(&client);
    let dir = cwd(&host.scratch);
    open(&host, &client, &dir);
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(starts(&record).len(), 1, "none ahead");
    open(&host, &client, &dir);
    assert_eq!(starts(&record).len(), 2, "it started its own");
}

#[test]
fn a_process_waiting_longer_than_idle_seconds_is_stopped() {
    let (host, record, _) = host_of(
        "claude",
        "\n[host.warm]\nahead = 1\nidle = 1\n",
        Scratch::new(),
    );
    let client = support::key();
    host.pair(&client);
    let dir = cwd(&host.scratch);
    with_link(host.url("Agent"), &client, host.peer, |rpc| {
        rpc.initialize().expect("initialize is answered");
        new_session(rpc, &dir);
        until("a process waits", || starts(&record).len() >= 2);
        let waiting = pid_of(&starts(&record)[1]);
        until("it is stopped after a second of waiting", || {
            !support::running(waiting)
        });
    })
    .expect("a paired key is served");
}

#[test]
fn a_process_started_ahead_outlives_the_connection_that_started_it() {
    let (host, record, _) = host_of("claude", "\n[host.warm]\nahead = 1\n", Scratch::new());
    let client = support::key();
    host.pair(&client);
    let dir = cwd(&host.scratch);
    with_link(host.url("Agent"), &client, host.peer, |rpc| {
        rpc.initialize().expect("initialize is answered");
        new_session(rpc, &dir);
        until("a process waits", || starts(&record).len() >= 2);
    })
    .expect("a paired key is served");
    let waiting = starts(&record)[1].clone();
    std::thread::sleep(Duration::from_secs(2));
    assert!(
        support::running(pid_of(&waiting)),
        "the connection's end leaves it"
    );
    let second = open(&host, &client, &dir);
    assert_eq!(
        second,
        session_id_of(&waiting),
        "a connection that comes later takes it"
    );
}

/// An entry whose working root is the folder sessions open in, which is the folder the host starts its processes ahead in.
fn rooted(harness: &str, warm: &str) -> (Host, PathBuf, String) {
    let scratch = Scratch::new();
    let dir = cwd(&scratch);
    let warm = format!("working_roots = [{}]\n{warm}", quoted(&dir));
    let (host, record, _) = host_of(harness, &warm, scratch);
    (host, record, dir)
}

#[test]
fn the_first_claude_code_session_takes_the_process_started_when_the_host_began() {
    let (host, record, dir) = rooted("claude", "\n[host.warm]\nahead = 1\n");
    until("a process starts with no session asked for", || {
        !starts(&record).is_empty()
    });
    let client = support::key();
    host.pair(&client);
    let waiting = starts(&record)[0].clone();
    let first = open(&host, &client, &dir);
    assert_eq!(
        first,
        session_id_of(&waiting),
        "the first session is on the process that was already running"
    );
    until("the one taken is replaced", || starts(&record).len() >= 2);
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(starts(&record).len(), 2, "the pool refills itself once");
}

#[test]
fn with_none_ahead_nothing_starts_before_the_first_session() {
    let (host, record, dir) = rooted("claude", "\n[host.warm]\nahead = 0\n");
    std::thread::sleep(Duration::from_secs(2));
    assert!(starts(&record).is_empty(), "nothing started ahead");
    let client = support::key();
    host.pair(&client);
    let first = open(&host, &client, &dir);
    let started = starts(&record);
    assert_eq!(started.len(), 1, "the session started its own");
    assert_eq!(first, session_id_of(&started[0]));
}

#[test]
fn a_codex_app_server_is_initialised_when_the_host_began() {
    let (host, record, dir) = rooted("codex", "\n[host.warm]\nahead = 1\n");
    until("an app server waits, initialised", || {
        !starts(&record).is_empty() && count(&record, "initialize") >= 1
    });
    assert_eq!(count(&record, "thread/start"), 0, "it holds no thread");
    let client = support::key();
    host.pair(&client);
    open(&host, &client, &dir);
    assert_eq!(count(&record, "thread/start"), 1);
    until("each process is initialised once", || {
        count(&record, "initialize") == starts(&record).len()
    });
}

/// A chat's `initialize` as the app sends it for a new session: the account it starts on (the entry's `local` login) and the
/// cache lifetime it asks for when the person chose none.
fn app_initialize(rpc: &support::Rpc<'_, coqui_transport_web::websocket::Channel>, meta: Value) {
    rpc.request(
        "initialize",
        json!({"protocolVersion": 1, "clientCapabilities": {}, "_meta": meta}),
    )
    .expect("initialize is answered");
}

fn app_meta(account: bool, cache: bool) -> Value {
    let mut meta = serde_json::Map::new();
    if account {
        meta.insert("dev.boriken.canoa/account".to_owned(), json!("local"));
    }
    if cache {
        meta.insert(
            "dev.boriken.canoa/cache_lifetime".to_owned(),
            json!({"lifetime": "long", "chosen": false}),
        );
    }
    Value::Object(meta)
}

/// A session opened as the app opens one, on a connection of its own.
fn open_as_app(host: &Host, client: &cabuya::auth::Identity, dir: &str, meta: Value) -> String {
    with_link(host.url("Agent"), client, host.peer, |rpc| {
        app_initialize(rpc, meta);
        new_session(rpc, dir)
    })
    .expect("a paired key is served")
}

#[test]
fn a_new_claude_code_chat_as_the_app_asks_for_it_takes_the_process_started_when_the_host_began() {
    // The entry's own cache lifetime replaces the one the app asks for when the person chose none.
    let (host, record, dir) = rooted(
        "claude",
        "cache_lifetime = \"default\"

[host.warm]
ahead = 1
memory_floor = 0
",
    );
    until("a process starts with no session asked for", || {
        !starts(&record).is_empty()
    });
    let client = support::key();
    host.pair(&client);
    let waiting = starts(&record)[0].clone();
    let first = open_as_app(&host, &client, &dir, app_meta(true, true));
    assert_eq!(first, session_id_of(&waiting));
    until("the one taken is replaced", || starts(&record).len() >= 2);
}

/// A host whose Claude Code stand-in records the cache variable each process starts with, and the folder its entry works in.
fn recording_ttl() -> (Host, PathBuf, String) {
    let scratch = Scratch::new();
    let dir = cwd(&scratch);
    let program = standin(&scratch, "claude");
    let record = scratch.0.join("record.jsonl");
    let config = format!(
        "[host.agents.Agent]
harness = \"claude\"
executable = {}
working_roots = [{}]

[host.warm]
ahead = 1
memory_floor = 0
",
        quoted(&program.to_string_lossy()),
        quoted(&dir)
    );
    let env = vec![
        ("STANDIN_RECORD", OsString::from(record.clone())),
        (
            "STANDIN_ENV",
            OsString::from("CLAUDE_CODE_PROMPT_CACHE_TTL"),
        ),
    ];
    let host = Host::start_in_with(scratch, &config, 1, &["--until-stdin-closes"], &env);
    (host, record, dir)
}

/// The session id of the process waiting, apart from `taken`, that was started with the cache variable `ttl`.
fn waiting_with(record: &Path, ttl: &str, taken: &[&str]) -> Option<String> {
    starts(record)
        .iter()
        .filter(|start| start["env"]["CLAUDE_CODE_PROMPT_CACHE_TTL"] == json!(ttl))
        .map(session_id_of)
        .find(|id| !taken.contains(&id.as_str()))
}

/// A session opened as the app opens one that stays connected until the process kept ahead for `ttl` waits: the session's id and
/// the waiting process's.
fn open_and_wait(
    (host, record): (&Host, &Path),
    client: &cabuya::auth::Identity,
    dir: &str,
    (meta, ttl): (Value, &str),
) -> (String, String) {
    with_link(host.url("Agent"), client, host.peer, |rpc| {
        app_initialize(rpc, meta);
        let id = new_session(rpc, dir);
        until("a process is started for the lifetime asked", || {
            waiting_with(record, ttl, &[&id]).is_some()
        });
        let waiting = waiting_with(record, ttl, &[&id]).expect("a process waits");
        (id, waiting)
    })
    .expect("a paired key is served")
}

fn chosen(lifetime: &str) -> Value {
    json!({"dev.boriken.canoa/cache_lifetime": {"lifetime": lifetime, "chosen": true}})
}

#[test]
fn a_new_claude_code_chat_with_the_apps_own_cache_lifetime_takes_the_process_started_for_it_after_the_first()
 {
    // The app asks for a long lifetime when the person chose none; the host cannot know that before the first chat, which
    // starts its own process, and the process kept ahead from then on is started for it.
    let (host, record, dir) = recording_ttl();
    until("a process starts with no session asked for", || {
        !starts(&record).is_empty()
    });
    let client = support::key();
    host.pair(&client);
    let (_, waiting) = open_and_wait(
        (&host, &record),
        &client,
        &dir,
        (app_meta(true, true), "1h"),
    );
    let second = open_as_app(&host, &client, &dir, app_meta(true, true));
    assert_eq!(second, waiting);
}

#[test]
fn the_process_kept_ahead_after_a_chat_asking_another_lifetime_is_started_for_that_lifetime() {
    let (host, record, dir) = recording_ttl();
    until("a process starts with no session asked for", || {
        !starts(&record).is_empty()
    });
    let client = support::key();
    host.pair(&client);
    let (_, waiting) = open_and_wait((&host, &record), &client, &dir, (chosen("short"), "5m"));
    let again = open_with_lifetime(&host, &client, &dir, "short");
    assert_eq!(again, waiting, "the next chat for it takes that process");
    // Asking another lifetime later moves what is kept ahead again.
    open_and_wait((&host, &record), &client, &dir, (chosen("long"), "1h"));
}

#[test]
fn a_new_codex_chat_as_the_app_asks_for_it_takes_the_app_server_started_when_the_host_began() {
    let (host, record, dir) = rooted(
        "codex",
        "
[host.warm]
ahead = 1
memory_floor = 0
",
    );
    until("an app server waits, initialised", || {
        !starts(&record).is_empty() && count(&record, "initialize") >= 1
    });
    let client = support::key();
    host.pair(&client);
    open_as_app(&host, &client, &dir, app_meta(true, true));
    assert_eq!(count(&record, "thread/start"), 1);
    until("the one taken is replaced", || starts(&record).len() >= 2);
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(
        starts(&record).len(),
        2,
        "the chat took the one waiting, and one started behind it"
    );
}

#[test]
fn an_entry_whose_program_is_not_installed_is_not_warmed_and_logs_no_warning() {
    let scratch = Scratch::new();
    let dir = cwd(&scratch);
    let missing = scratch.0.join("no-such-agent-program");
    let config = format!(
        "[host.agents.Agent]\nharness = \"claude\"\nexecutable = {}\nworking_roots = [{}]\n\n[host.warm]\nahead = 1\n",
        quoted(&missing.to_string_lossy()),
        quoted(&dir)
    );
    let (host, log) = Host::start_logged_with(scratch, &config, 1, &["--until-stdin-closes"]);
    // The first try of a start that cannot succeed is followed by the pool's retries within seconds.
    std::thread::sleep(Duration::from_secs(3));
    let written = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        !written.contains("WARN"),
        "no warning for a program that is not there: {written}"
    );
    drop(host);
}

/// A session opened on a connection of its own whose client asks `lifetime` (`short`, `long`), by its id.
fn open_with_lifetime(
    host: &Host,
    client: &cabuya::auth::Identity,
    dir: &str,
    lifetime: &str,
) -> String {
    let meta = json!({"dev.boriken.canoa/cache_lifetime": {"lifetime": lifetime, "chosen": true}});
    open_as_app(host, client, dir, meta)
}

/// The cache variable the process that runs session `id` was started with.
fn ttl_of_session(record: &Path, id: &str) -> Value {
    let start = starts(record)
        .into_iter()
        .find(|start| session_id_of(start) == id)
        .expect("the process that runs the session was recorded");
    start["env"]["CLAUDE_CODE_PROMPT_CACHE_TTL"].clone()
}

#[test]
fn two_connections_asking_different_cache_lifetimes_each_run_on_a_process_started_for_theirs() {
    let scratch = Scratch::new();
    let dir = cwd(&scratch);
    let program = standin(&scratch, "claude");
    let record = scratch.0.join("record.jsonl");
    let config = format!(
        "[host.agents.Agent]\nharness = \"claude\"\nexecutable = {}\nworking_roots = [{}]\n\n[host.warm]\nahead = 1\n",
        quoted(&program.to_string_lossy()),
        quoted(&dir)
    );
    let env = vec![
        ("STANDIN_RECORD", OsString::from(record.clone())),
        (
            "STANDIN_ENV",
            OsString::from("CLAUDE_CODE_PROMPT_CACHE_TTL"),
        ),
    ];
    let host = Host::start_in_with(scratch, &config, 1, &["--until-stdin-closes"], &env);
    until("a process starts with no session asked for", || {
        !starts(&record).is_empty()
    });
    let client = support::key();
    host.pair(&client);
    let short = open_with_lifetime(&host, &client, &dir, "short");
    let long = open_with_lifetime(&host, &client, &dir, "long");
    assert_eq!(ttl_of_session(&record, &short), json!("5m"));
    assert_eq!(ttl_of_session(&record, &long), json!("1h"));
}

#[test]
fn a_computer_short_of_memory_starts_nothing_ahead_when_the_host_begins() {
    // A floor no computer reaches: the computer is always short.
    let (host, record, dir) = rooted(
        "claude",
        "\n[host.warm]\nahead = 1\nmemory_floor = 9000000000000000000\n",
    );
    std::thread::sleep(Duration::from_secs(2));
    assert!(starts(&record).is_empty(), "nothing started ahead");
    let client = support::key();
    host.pair(&client);
    let first = open(&host, &client, &dir);
    assert_eq!(first, session_id_of(&starts(&record)[0]));
}

#[test]
fn a_process_waiting_when_the_computer_is_short_of_memory_is_stopped() {
    let (host, record, _) = host_of(
        "claude",
        "\n[host.warm]\nahead = 1\nmemory_floor = 9000000000000000000\nmemory_check = 1\n",
        Scratch::new(),
    );
    let client = support::key();
    host.pair(&client);
    let dir = cwd(&host.scratch);
    with_link(host.url("Agent"), &client, host.peer, |rpc| {
        rpc.initialize().expect("initialize is answered");
        new_session(rpc, &dir);
        // The one behind a session that started cold is the pool's own, which the host's read of the memory stops.
        until("a process waits", || starts(&record).len() >= 2);
        let waiting = pid_of(&starts(&record)[1]);
        until("it is stopped for want of memory", || {
            !support::running(waiting)
        });
    })
    .expect("a paired key is served");
}
