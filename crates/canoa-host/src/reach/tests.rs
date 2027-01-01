//! A reach over the real environments (this computer, and the stand-in library of `examples/environment_standin`, whose log says
//! what reached it), and over HTTP servers on the loopback. Nothing leaves this computer.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a test names what it uses from std"
)]

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use agentic_host::model::{ExecStart, OpenModel, TerminalOpen};
use batey_net::http::{Header, HttpRequest, word};
use canoa::environment::files::{failure_kind, word as file_word};
use canoa::reach::{HostReach, WriteModel};
use coqui_acp_api::guatiao::library::ProviderError;

use super::{Reach, put_terminal_contributions};
use crate::config::{Config, ReachConfig};
use crate::environments::Environments;
use crate::network::tests::{PASSWORD, USER, through, world};

/// A directory removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let path = crate::test_isolation::temp_dir().join(format!(
            "canoa-reach-{name}-{}-{}",
            std::process::id(),
            COUNT.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&path).expect("a directory");
        Self(path)
    }

    fn at(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    fn text(&self, name: &str) -> String {
        self.at(name).to_string_lossy().into_owned()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The stand-in library `cargo build --examples` made, next to the test binary.
fn standin_library() -> PathBuf {
    let tests = std::env::current_exe().expect("the test knows where it is");
    let profile = tests
        .ancestors()
        .skip(1)
        .find(|dir| dir.join("examples").is_dir())
        .expect("a test binary is under target/<profile>");
    let path = profile.join("examples").join(format!(
        "{}environment_standin{}",
        std::env::consts::DLL_PREFIX,
        std::env::consts::DLL_SUFFIX
    ));
    assert!(
        path.exists(),
        "{} is built by `cargo build --examples`",
        path.display()
    );
    path
}

fn quoted(text: &str) -> String {
    serde_json::to_string(text).expect("JSON")
}

/// `alpha` (everything) and `beta` (programs only), each with a folder and a log under `dir`.
fn environments(dir: &Scratch) -> Arc<Environments> {
    let mut table = String::new();
    for (name, kind) in [("alpha", "standin_a"), ("beta", "standin_b")] {
        let root = dir.at(name);
        std::fs::create_dir_all(&root).expect("a folder");
        table.push_str(&format!(
            "[host.environments.{name}]\nkind = \"{kind}\"\nlibrary = {}\nroot = {}\nlog = {}\n\n",
            quoted(&standin_library().to_string_lossy()),
            quoted(&root.to_string_lossy()),
            quoted(&dir.text(&format!("{name}.log"))),
        ));
    }
    let config = Config::from_str_in(&table, Path::new("")).expect("the table parses");
    Environments::of(&config)
}

fn log(dir: &Scratch, name: &str) -> Vec<String> {
    std::fs::read_to_string(dir.at(&format!("{name}.log")))
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect()
}

fn host(dir: &Scratch, limits: ReachConfig) -> Reach {
    Reach::host(environments(dir), limits)
}

fn word_of(error: &ProviderError) -> String {
    failure_kind(error).map_or_else(
        || {
            error
                .message()
                .split(':')
                .next()
                .unwrap_or_default()
                .to_owned()
        },
        str::to_owned,
    )
}

fn refused<T>(result: Result<T, ProviderError>) -> ProviderError {
    match result {
        Ok(_) => panic!("the call was refused"),
        Err(error) => error,
    }
}

// ---- places and files ----

#[test]
fn places_are_here_then_the_configured_ones_each_saying_what_it_has() {
    let dir = Scratch::new("places");
    let reach = host(&dir, ReachConfig::default());
    let places = reach.places().expect("places");
    let names: Vec<&str> = places.iter().map(|place| place.name.as_str()).collect();
    assert_eq!(names, ["here", "alpha", "beta"]);
    assert!(places[0].local && places[0].files && places[0].exec && places[0].terminal);
    assert!(places[1].files && places[1].exec && places[1].terminal);
    assert!(places[2].exec && !places[2].files && !places[2].terminal);
    let scope = reach.scope().expect("scope");
    assert_eq!(
        (scope.kind.as_str(), scope.place.as_str()),
        ("host", "here")
    );
}

#[test]
fn files_are_written_read_listed_renamed_and_removed_on_this_computer() {
    let dir = Scratch::new("here");
    let reach = host(&dir, ReachConfig::default());
    let path = dir.text("deep/er/note.txt");
    reach
        .write_file("here", &path, b"hello", WriteModel::default())
        .expect("written, with the folders above it");
    assert_eq!(
        std::fs::read(dir.at("deep/er/note.txt")).expect("on disk"),
        b"hello"
    );
    assert_eq!(reach.read_file("here", &path, 0).expect("read").0, b"hello");
    assert_eq!(reach.stat("here", &path, true).expect("stat").size, 5);

    for name in ["b.txt", "a.txt", "c.txt"] {
        reach
            .write_file(
                "here",
                &dir.text(&format!("deep/{name}")),
                b"x",
                WriteModel::default(),
            )
            .expect("written");
    }
    let first = reach.list("", &dir.text("deep"), "", 2).expect("a page");
    let names: Vec<&str> = first
        .entries
        .iter()
        .map(|entry| entry.name.as_str())
        .collect();
    assert_eq!(names, ["a.txt", "b.txt"]);
    assert_eq!(first.next.as_deref(), Some("b.txt"));
    let rest = reach
        .list(
            "",
            &dir.text("deep"),
            first.next.as_deref().unwrap_or(""),
            2,
        )
        .expect("the next page");
    let names: Vec<&str> = rest
        .entries
        .iter()
        .map(|entry| entry.name.as_str())
        .collect();
    assert_eq!(names, ["c.txt", "er"]);
    assert_eq!(rest.next, None);

    reach
        .rename(
            "",
            &dir.text("deep/a.txt"),
            &dir.text("deep/er/moved.txt"),
            false,
        )
        .expect("renamed across folders");
    assert!(dir.at("deep/er/moved.txt").exists() && !dir.at("deep/a.txt").exists());
    let exists = refused(reach.rename("", &dir.text("deep/b.txt"), &dir.text("deep/c.txt"), false));
    assert_eq!(word_of(&exists), file_word::EXISTS);

    reach
        .create_dir("", &dir.text("made/a/b"), true, None)
        .expect("made with its parents");
    assert!(dir.at("made/a/b").is_dir());
    let not_empty = refused(reach.remove("", &dir.text("deep"), false));
    assert_eq!(word_of(&not_empty), file_word::NOT_EMPTY);
    reach
        .remove("", &dir.text("deep"), true)
        .expect("removed with what is in it");
    assert!(!dir.at("deep").exists());
    let gone = refused(reach.stat("", &dir.text("deep"), true));
    assert_eq!(word_of(&gone), file_word::NOT_FOUND);
}

#[test]
fn a_file_is_read_whole_only_up_to_what_was_asked_and_what_the_host_holds() {
    let dir = Scratch::new("limits");
    std::fs::write(dir.at("ten.bin"), [7_u8; 10]).expect("written");
    let reach = host(&dir, ReachConfig::default());
    assert_eq!(
        word_of(&refused(reach.read_file("here", &dir.text("ten.bin"), 9))),
        file_word::INVALID
    );
    assert_eq!(
        reach
            .read_file("here", &dir.text("ten.bin"), 10)
            .expect("fits")
            .0
            .len(),
        10
    );

    let small = host(
        &dir,
        ReachConfig {
            max_buffered_bytes: 4,
            ..ReachConfig::default()
        },
    );
    assert_eq!(
        word_of(&refused(small.read_file("here", &dir.text("ten.bin"), 0))),
        file_word::INVALID,
        "no limit asked: the host's holds"
    );
    // The control: with no limit of the host's, the same call reads it.
    let open = host(
        &dir,
        ReachConfig {
            max_buffered_bytes: 0,
            ..ReachConfig::default()
        },
    );
    assert_eq!(
        open.read_file("here", &dir.text("ten.bin"), 0)
            .expect("no limit")
            .0
            .len(),
        10
    );

    let one = host(
        &dir,
        ReachConfig {
            max_listing: 1,
            ..ReachConfig::default()
        },
    );
    std::fs::write(dir.at("two.bin"), b"2").expect("written");
    let page = one
        .list("", &dir.0.to_string_lossy(), "", 100)
        .expect("a page");
    assert_eq!(page.entries.len(), 1, "the host's page is the shorter");
    assert!(page.next.is_some());
}

#[test]
fn files_of_a_stand_in_environment_are_its_own_and_every_call_reaches_it() {
    let dir = Scratch::new("alpha");
    let reach = host(&dir, ReachConfig::default());
    reach
        .write_file("alpha", "/notes/a.txt", b"in alpha", WriteModel::default())
        .expect("written in alpha");
    assert_eq!(
        std::fs::read(dir.at("alpha/notes/a.txt")).expect("under alpha's folder"),
        b"in alpha"
    );
    assert_eq!(
        reach.read_file("alpha", "/notes/a.txt", 0).expect("read").0,
        b"in alpha"
    );
    assert_eq!(
        reach
            .stat("alpha", "/notes/a.txt", true)
            .expect("stat")
            .size,
        8
    );
    let listed = reach.list("alpha", "/notes", "", 0).expect("listed");
    assert_eq!(listed.entries.len(), 1);
    let lines = log(&dir, "alpha");
    assert!(
        lines
            .iter()
            .any(|line| line.starts_with("standin_a open_dir /notes")),
        "{lines:?}"
    );

    // The place of the scope is the one a call that names none uses.
    let session = Reach::session(
        environments(&dir),
        ReachConfig::default(),
        "s1",
        Some("alpha"),
        None,
    );
    assert_eq!(session.scope().expect("scope").place, "alpha");
    assert_eq!(
        session
            .read_file("", "/notes/a.txt", 0)
            .expect("alpha's file")
            .0,
        b"in alpha"
    );
}

#[test]
fn a_place_that_is_not_there_or_lacks_a_part_is_refused_in_its_own_words() {
    let dir = Scratch::new("refused");
    let reach = host(&dir, ReachConfig::default());
    let nowhere = refused(reach.stat("nowhere", "/x", true));
    assert_eq!(word_of(&nowhere), file_word::NOT_FOUND);
    assert!(nowhere.message().contains("no environment nowhere"));
    let no_files = refused(reach.read_file("beta", "/x", 0));
    assert_eq!(word_of(&no_files), file_word::UNSUPPORTED);
    assert!(
        no_files.message().contains("beta has no files"),
        "{}",
        no_files.message()
    );
    let no_terminal =
        refused(reach.open_terminal("beta", agentic_host::model::TerminalOpen::default()));
    assert_eq!(word_of(&no_terminal), file_word::UNSUPPORTED);
    let relative = refused(reach.read_file("beta", "x", 0));
    assert!(!relative.message().is_empty());
    assert!(
        log(&dir, "beta")
            .iter()
            .all(|line| !line.contains("open_dir")),
        "a refused part never reaches the environment"
    );
}

// ---- programs ----

fn echo(text: &str) -> ExecStart {
    if cfg!(windows) {
        ExecStart::argv(["cmd", "/c", "echo", text])
    } else {
        ExecStart::argv(["sh", "-c", &format!("echo {text}")])
    }
}

fn waits() -> ExecStart {
    if cfg!(windows) {
        ExecStart::argv(["ping", "-n", "60", "127.0.0.1"])
    } else {
        ExecStart::argv(["sleep", "60"])
    }
}

/// What a program prints on its standard output, until it ends.
fn output(process: &dyn agentic_host::exec::Process) -> String {
    let mut out = Vec::new();
    let mut buffer = [0_u8; 256];
    let until = Instant::now() + Duration::from_secs(20);
    while Instant::now() < until {
        match process.read(1, &mut buffer, 200).expect("a read") {
            0 => {}
            -1 => break,
            count => out.extend_from_slice(&buffer[..usize::try_from(count).expect("a count")]),
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn alive(pid: u64) -> bool {
    if cfg!(windows) {
        let listing = std::process::Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/NH"])
            .output()
            .expect("tasklist");
        String::from_utf8_lossy(&listing.stdout).contains(&pid.to_string())
    } else {
        std::process::Command::new("kill")
            .args(["-0", &pid.to_string()])
            .status()
            .is_ok_and(|status| status.success())
    }
}

#[test]
fn a_program_runs_on_this_computer_and_in_each_stand_in_environment_that_runs_programs() {
    let dir = Scratch::new("run");
    let reach = host(&dir, ReachConfig::default());
    for place in ["here", "alpha", "beta"] {
        let process = reach.spawn(place, echo("reached")).expect("started");
        assert!(output(&*process).contains("reached"), "{place}");
        let exit = process.wait(5000).expect("waited").expect("ended");
        assert_eq!(exit.code, Some(0), "{place}");
    }
    let alpha = log(&dir, "alpha");
    assert!(
        alpha
            .iter()
            .any(|line| line.starts_with("standin_a start ")),
        "{alpha:?}"
    );
    assert!(
        log(&dir, "beta")
            .iter()
            .any(|line| line.starts_with("standin_b start "))
    );
}

fn print_variable(name: &str) -> ExecStart {
    if cfg!(windows) {
        ExecStart::argv(["cmd", "/c", "echo", &format!("[%{name}%]")])
    } else {
        ExecStart::argv(["sh", "-c", &format!("echo \"[${name}]\"")])
    }
}

fn contributing() -> crate::contributions::NamedGuard {
    crate::contributions::naming(Arc::new(crate::contributions::tests::collected(
        &indexmap::IndexMap::new(),
        &indexmap::IndexMap::new(),
    )))
}

#[test]
fn a_program_started_in_a_stand_in_environment_gets_what_extensions_contribute_below_the_calls_own()
{
    let dir = Scratch::new("contributed-run");
    let _named = contributing();
    let reach = host(&dir, ReachConfig::default());
    for place in ["here", "alpha", "beta"] {
        let process = reach
            .spawn(place, print_variable("ALPHA_EVERYWHERE"))
            .expect("started");
        assert!(
            output(&*process).contains("[alpha]"),
            "{place}: a variable whose places are `*` reaches every environment"
        );
    }
    let mut own = print_variable("ALPHA_EVERYWHERE");
    own.env.push(agentic_host::model::EnvVar::set(
        "ALPHA_EVERYWHERE",
        "callers",
    ));
    let process = reach.spawn("alpha", own).expect("started");
    assert!(
        output(&*process).contains("[callers]"),
        "the call's own variable stands over a contribution"
    );
    let process = reach
        .spawn("alpha", print_variable("ALPHA_VAR"))
        .expect("started");
    assert!(
        !output(&*process).contains("from-alpha"),
        "a variable whose places are `here` stays off an environment"
    );
}

#[test]
fn a_terminal_request_in_a_stand_in_environment_gets_the_same_variables_and_a_clean_one_none() {
    let dir = Scratch::new("contributed-terminal");
    let _named = contributing();
    let reach = host(&dir, ReachConfig::default());
    let placed = reach.place("alpha").expect("the place");
    let mut request = TerminalOpen::default();
    put_terminal_contributions(&placed, &mut request);
    assert!(
        request.env.iter().any(|var| var.name == "ALPHA_EVERYWHERE"
            && var
                .value
                .as_ref()
                .is_some_and(|value| value.expose() == "alpha")),
        "{:?}",
        request.env
    );
    let mut named = TerminalOpen::default();
    named.env.push(agentic_host::model::EnvVar::set(
        "ALPHA_EVERYWHERE",
        "callers",
    ));
    put_terminal_contributions(&placed, &mut named);
    assert_eq!(
        named
            .env
            .iter()
            .filter(|var| var.name == "ALPHA_EVERYWHERE")
            .count(),
        1
    );
    let mut clean = TerminalOpen::default();
    clean.clear_env = true;
    put_terminal_contributions(&placed, &mut clean);
    assert!(clean.env.is_empty());
}

#[test]
fn an_agent_started_in_a_stand_in_environment_gets_the_variables_below_its_own_identity() {
    use coqui_acp_bridge::agent::Spawner as _;
    use std::io::Read as _;
    let dir = Scratch::new("contributed-agent");
    let _named = contributing();
    let environments = environments(&dir);
    let env = environments.get("alpha").expect("the environment");
    let say = |spawner: &crate::environments::agent::InEnvironment| {
        let (program, args) = if cfg!(windows) {
            ("cmd", vec!["/c", "echo", "[%ALPHA_EVERYWHERE%]"])
        } else {
            ("sh", vec!["-c", "echo \"[$ALPHA_EVERYWHERE]\""])
        };
        let args: Vec<std::ffi::OsString> = args.into_iter().map(Into::into).collect();
        let mut spawned = spawner
            .spawn(std::ffi::OsStr::new(program), &args)
            .expect("started");
        let mut text = String::new();
        spawned.output.read_to_string(&mut text).expect("output");
        text
    };
    let plain = crate::environments::agent::InEnvironment::new(Arc::clone(&env));
    assert!(say(&plain).contains("[alpha]"));
    let own = crate::environments::agent::InEnvironment::new(env)
        .with_variables(vec![("ALPHA_EVERYWHERE".to_owned(), "identity".to_owned())]);
    assert!(say(&own).contains("[identity]"));
}

#[test]
fn a_program_still_running_when_the_call_ends_is_killed_and_its_handle_answers_no_more() {
    let dir = Scratch::new("end");
    let reach = host(&dir, ReachConfig::default());
    let process = reach.spawn("here", waits()).expect("started");
    let pid = process.pid().expect("a pid").expect("known");
    assert!(alive(pid), "running while the call lasts");
    drop(reach);
    let until = Instant::now() + Duration::from_secs(10);
    while alive(pid) && Instant::now() < until {
        thread::sleep(Duration::from_millis(100));
    }
    assert!(!alive(pid), "the program ended with the call");
    assert!(refused(process.wait(0)).message().contains("has ended"));
}

#[test]
fn a_call_holds_only_as_many_handles_as_the_setting_allows_and_a_closed_one_gives_its_place_back() {
    let dir = Scratch::new("handles");
    let reach = host(
        &dir,
        ReachConfig {
            max_handles: 2,
            ..ReachConfig::default()
        },
    );
    for name in ["one", "two", "three"] {
        std::fs::write(dir.at(name), name).expect("written");
    }
    let open = |name: &str| reach.open_file("here", &dir.text(name), OpenModel::read_only());
    let one = open("one").expect("the first");
    let _two = open("two").expect("the second");
    let third = refused(open("three"));
    assert!(
        third.message().contains("max_handles"),
        "{}",
        third.message()
    );
    drop(one);
    open("three").expect("a place came back");
    // The control: with no limit, a third is opened at once.
    let free = host(
        &dir,
        ReachConfig {
            max_handles: 0,
            ..ReachConfig::default()
        },
    );
    let handles: Vec<_> = ["one", "two", "three"]
        .iter()
        .map(|name| {
            free.open_file("here", &dir.text(name), OpenModel::read_only())
                .expect("open")
        })
        .collect();
    let mut bytes = [0_u8; 3];
    assert_eq!(handles[0].read_at(0, &mut bytes).expect("read"), 3);
    assert_eq!(&bytes, b"one");
}

#[test]
fn a_file_handle_used_after_the_call_ended_is_refused() {
    let dir = Scratch::new("after");
    std::fs::write(dir.at("f"), "abc").expect("written");
    let reach = host(&dir, ReachConfig::default());
    let file = reach
        .open_file("here", &dir.text("f"), OpenModel::read_only())
        .expect("open");
    let mut bytes = [0_u8; 3];
    assert_eq!(
        file.read_at(0, &mut bytes)
            .expect("read while the call lasts"),
        3
    );
    drop(reach);
    let refused = refused(file.read_at(0, &mut bytes));
    assert!(
        refused.message().contains("has ended"),
        "{}",
        refused.message()
    );
}

// ---- HTTP ----

/// What the stand-in server saw of one request.
#[allow(
    dead_code,
    reason = "a test reads the headers; the path and the body are kept for what a failure prints"
)]
#[derive(Clone, Debug)]
struct Seen {
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Seen {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(each, _)| each.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

/// An HTTP server on the loopback, one request to a connection.
struct Origin {
    addr: SocketAddr,
    seen: Arc<Mutex<Vec<Seen>>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Origin {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let seen = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let (seen_in, stop_in) = (Arc::clone(&seen), Arc::clone(&stop));
        let thread = thread::spawn(move || {
            for stream in listener.incoming() {
                if stop_in.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(stream) = stream else { continue };
                let seen = Arc::clone(&seen_in);
                thread::spawn(move || answer(stream, &seen));
            }
        });
        Self {
            addr,
            seen,
            stop,
            thread: Some(thread),
        }
    }

    fn url(&self, path: &str) -> String {
        format!("http://{}{path}", self.addr)
    }

    fn seen(&self) -> Vec<Seen> {
        self.seen.lock().expect("lock").clone()
    }
}

impl Drop for Origin {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(self.addr);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn read_line(stream: &mut TcpStream) -> Option<String> {
    let mut line = Vec::new();
    let mut byte = [0_u8; 1];
    loop {
        if stream.read(&mut byte).ok()? == 0 {
            return None;
        }
        line.push(byte[0]);
        if line.ends_with(b"\r\n") {
            line.truncate(line.len() - 2);
            return Some(String::from_utf8_lossy(&line).into_owned());
        }
    }
}

fn answer(mut stream: TcpStream, seen: &Mutex<Vec<Seen>>) {
    let Some(request_line) = read_line(&mut stream) else {
        return;
    };
    let target = request_line
        .split_whitespace()
        .nth(1)
        .unwrap_or("/")
        .to_owned();
    let mut headers = Vec::new();
    while let Some(line) = read_line(&mut stream) {
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            headers.push((name.trim().to_owned(), value.trim().to_owned()));
        }
    }
    let find = |name: &str| {
        headers
            .iter()
            .find(|(each, _)| each.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.clone())
    };
    let mut body = Vec::new();
    if let Some(length) = find("content-length").and_then(|text| text.parse::<usize>().ok()) {
        body.resize(length, 0);
        if stream.read_exact(&mut body).is_err() {
            return;
        }
    } else if find("transfer-encoding").is_some_and(|text| text.contains("chunked")) {
        loop {
            let Some(size) = read_line(&mut stream) else {
                return;
            };
            let size = usize::from_str_radix(size.trim(), 16).unwrap_or(0);
            if size == 0 {
                let _ = read_line(&mut stream);
                break;
            }
            let mut chunk = vec![0_u8; size];
            if stream.read_exact(&mut chunk).is_err() {
                return;
            }
            body.extend_from_slice(&chunk);
            let _ = read_line(&mut stream);
        }
    }
    let (path, query) = target.split_once('?').unwrap_or((target.as_str(), ""));
    seen.lock().expect("lock").push(Seen {
        path: path.to_owned(),
        headers: headers.clone(),
        body: body.clone(),
    });
    let (status, extra, payload): (&str, Vec<String>, Vec<u8>) = match path {
        "/hello" => ("200 OK", vec!["X-Reply: yes".to_owned()], b"hello".to_vec()),
        "/echo" => ("200 OK", Vec::new(), body),
        "/headers" => (
            "200 OK",
            Vec::new(),
            headers
                .iter()
                .map(|(name, value)| format!("{name}: {value}\n"))
                .collect::<String>()
                .into_bytes(),
        ),
        "/to-hello" => ("302 Found", vec!["Location: /hello".to_owned()], Vec::new()),
        "/to-hello-303" => (
            "303 See Other",
            vec!["Location: /hello".to_owned()],
            Vec::new(),
        ),
        "/to-headers" => (
            "302 Found",
            vec!["Location: /headers".to_owned()],
            Vec::new(),
        ),
        "/to-other" => (
            "302 Found",
            vec![format!("Location: http://127.0.0.1:{query}/headers")],
            Vec::new(),
        ),
        "/gz" => {
            let mut encoder =
                flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
            encoder.write_all(b"compressed text").expect("encoded");
            (
                "200 OK",
                vec!["Content-Encoding: gzip".to_owned()],
                encoder.finish().expect("finished"),
            )
        }
        "/big" => ("200 OK", Vec::new(), vec![b'a'; 1_000_000]),
        "/slow" => {
            thread::sleep(Duration::from_millis(1500));
            ("200 OK", Vec::new(), b"late".to_vec())
        }
        _ => ("404 Not Found", Vec::new(), b"nothing here".to_vec()),
    };
    let mut head = format!(
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n",
        payload.len()
    );
    for line in extra {
        head.push_str(&line);
        head.push_str("\r\n");
    }
    head.push_str("\r\n");
    let _ = stream.write_all(head.as_bytes());
    for part in payload.chunks(4096) {
        if stream.write_all(part).is_err() {
            return;
        }
    }
    let _ = stream.flush();
}

fn direct_reach(dir: &Scratch) -> Reach {
    let network = Arc::new(canoa::network::system());
    Reach::through(
        environments(dir),
        ReachConfig::default(),
        Box::new(move || Ok(Arc::clone(&network))),
    )
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn a_request_goes_out_with_what_the_provider_wrote_and_nothing_the_host_added() {
    let dir = Scratch::new("get");
    let origin = Origin::start();
    let reach = direct_reach(&dir);
    let reply = reach
        .fetch(HttpRequest::new("GET", origin.url("/hello")))
        .expect("answered");
    assert_eq!(reply.head.status, 200);
    assert_eq!(text(&reply.body.0), "hello");
    assert!(reply.head.headers.iter().any(
        |header| header.name.eq_ignore_ascii_case("x-reply") && header.value.expose() == "yes"
    ));
    assert_eq!(reply.head.url, origin.url("/hello"));
    let seen = origin.seen();
    for added in ["user-agent", "accept", "accept-encoding", "authorization"] {
        assert!(seen[0].header(added).is_none(), "the host added {added}");
    }

    let mut post = HttpRequest::new("POST", origin.url("/echo"));
    post.headers.push(Header::new("X-Mine", "1"));
    post.body = Some(coqui_acp_api::guatiao::Bytes(b"payload".to_vec()));
    let reply = reach.fetch(post).expect("answered");
    assert_eq!(text(&reply.body.0), "payload");
    assert_eq!(origin.seen()[1].header("x-mine"), Some("1"));

    // A 404 is a reply, not a failure.
    let missing = reach
        .fetch(HttpRequest::new("GET", origin.url("/missing")))
        .expect("a reply");
    assert_eq!(missing.head.status, 404);
}

#[test]
fn an_address_s_user_name_and_password_are_not_sent() {
    let dir = Scratch::new("userinfo");
    let origin = Origin::start();
    let reach = direct_reach(&dir);
    let url = format!("http://alice:hunter2@{}/headers", origin.addr);
    let reply = reach.fetch(HttpRequest::new("GET", url)).expect("answered");
    assert!(
        !text(&reply.body.0)
            .to_ascii_lowercase()
            .contains("authorization")
    );
    assert!(!reply.head.url.contains("hunter2") && !reply.head.url.contains("alice"));
}

#[test]
fn a_redirect_is_returned_unless_asked_for_and_only_a_read_is_followed() {
    let dir = Scratch::new("redirect");
    let origin = Origin::start();
    let reach = direct_reach(&dir);
    let plain = reach
        .fetch(HttpRequest::new("GET", origin.url("/to-hello")))
        .expect("answered");
    assert_eq!(plain.head.status, 302, "not followed unless asked");

    let mut follow = HttpRequest::new("GET", origin.url("/to-hello"));
    follow.max_redirects = 3;
    let followed = reach.fetch(follow).expect("answered");
    assert_eq!(
        (followed.head.status, text(&followed.body.0).as_str()),
        (200, "hello")
    );
    assert_eq!(followed.head.url, origin.url("/hello"));

    let mut see_other = HttpRequest::new("GET", origin.url("/to-hello-303"));
    see_other.max_redirects = 3;
    assert_eq!(reach.fetch(see_other).expect("answered").head.status, 200);

    let mut post = HttpRequest::new("POST", origin.url("/to-hello"));
    post.max_redirects = 3;
    post.body = Some(coqui_acp_api::guatiao::Bytes(b"x".to_vec()));
    assert_eq!(
        reach.fetch(post).expect("answered").head.status,
        302,
        "a method that changes things is never followed"
    );

    let mut limited = HttpRequest::new("GET", origin.url("/to-hello"));
    limited.max_redirects = 0;
    assert_eq!(reach.fetch(limited).expect("answered").head.status, 302);
}

#[test]
fn a_redirect_to_another_origin_takes_the_credentials_off_and_one_to_the_same_keeps_them() {
    let dir = Scratch::new("credentials");
    let first = Origin::start();
    let second = Origin::start();
    let reach = direct_reach(&dir);
    let credentials = |request: &mut HttpRequest| {
        request
            .headers
            .push(Header::new("Authorization", "Bearer secret-token"));
        request.headers.push(Header::new("Cookie", "id=1"));
        request
            .headers
            .push(Header::new("Proxy-Authorization", "Basic abc"));
        request.headers.push(Header::new("X-Plain", "kept"));
        request.max_redirects = 3;
    };

    let mut same = HttpRequest::new("GET", first.url("/to-headers"));
    credentials(&mut same);
    let reply = reach.fetch(same).expect("answered");
    let body = text(&reply.body.0).to_ascii_lowercase();
    assert!(
        body.contains("authorization: bearer secret-token"),
        "{body}"
    );
    assert!(body.contains("cookie: id=1"), "{body}");

    let mut other = HttpRequest::new(
        "GET",
        first.url(&format!("/to-other?{}", second.addr.port())),
    );
    credentials(&mut other);
    let reply = reach.fetch(other).expect("answered");
    assert_eq!(reply.head.url, second.url("/headers"));
    let seen = second.seen();
    assert_eq!(seen.len(), 1);
    for dropped in ["authorization", "cookie", "proxy-authorization"] {
        assert!(
            seen[0].header(dropped).is_none(),
            "{dropped} crossed to another origin"
        );
    }
    assert_eq!(
        seen[0].header("x-plain"),
        Some("kept"),
        "what is no credential stays"
    );
}

#[test]
fn account_http_refuses_an_undeclared_redirect_when_buffered_or_streamed() {
    let first = Origin::start();
    let second = Origin::start();
    let config = Config::default();
    let network = Arc::new(canoa::network::system());
    let reach = Reach::through(
        Environments::of(&config),
        config.reach,
        Box::new(move || Ok(Arc::clone(&network))),
    )
    .for_account_provider(
        "account-test".to_owned(),
        vec![
            url::Url::parse(&first.url("/"))
                .expect("loopback URL")
                .origin(),
        ],
    );
    let mut request = HttpRequest::new(
        "GET",
        first.url(&format!("/to-other?{}", second.addr.port())),
    );
    request.max_redirects = 1;
    let buffered = refused(reach.fetch(request.clone()));
    let egress = reach.egress("").expect("selected egress");
    let exchange = egress.begin(request).expect("started");
    let streamed = refused(exchange.finish());
    for error in [buffered, streamed] {
        assert_eq!(word_of(&error), file_word::DENIED);
        assert!(error.message().contains("account-test"));
        assert!(error.message().contains(second.url("").as_str()));
    }
    assert_eq!(first.seen().len(), 2);
    assert!(second.seen().is_empty());
}

#[test]
fn a_reply_longer_than_it_may_be_is_too_large_and_one_that_fits_is_read() {
    let dir = Scratch::new("large");
    let origin = Origin::start();
    let reach = direct_reach(&dir);
    let mut request = HttpRequest::new("GET", origin.url("/big"));
    request.max_reply_bytes = Some(1000);
    assert_eq!(word_of(&refused(reach.fetch(request))), word::TOO_LARGE);
    let mut fits = HttpRequest::new("GET", origin.url("/big"));
    fits.max_reply_bytes = Some(2_000_000);
    assert_eq!(reach.fetch(fits).expect("fits").body.0.len(), 1_000_000);
    // The default holds 8 MiB, which this fits.
    assert_eq!(
        reach
            .fetch(HttpRequest::new("GET", origin.url("/big")))
            .expect("fits")
            .body
            .0
            .len(),
        1_000_000
    );
}

#[test]
fn a_request_that_takes_longer_than_its_deadline_is_a_timeout() {
    let dir = Scratch::new("deadline");
    let origin = Origin::start();
    let reach = direct_reach(&dir);
    let mut request = HttpRequest::new("GET", origin.url("/slow"));
    request.deadline_ms = Some(300);
    let started = Instant::now();
    assert_eq!(word_of(&refused(reach.fetch(request))), word::TIMEOUT);
    assert!(
        started.elapsed() < Duration::from_millis(1400),
        "it did not wait for the answer"
    );
    // The control: with room, the same request is answered.
    let mut room = HttpRequest::new("GET", origin.url("/slow"));
    room.deadline_ms = Some(10_000);
    assert_eq!(text(&reach.fetch(room).expect("answered").body.0), "late");
}

#[test]
fn a_content_coding_is_undone_only_when_asked() {
    let dir = Scratch::new("coding");
    let origin = Origin::start();
    let reach = direct_reach(&dir);
    let mut request = HttpRequest::new("GET", origin.url("/gz"));
    request.decode = true;
    let reply = reach.fetch(request).expect("answered");
    assert_eq!(text(&reply.body.0), "compressed text");
    assert!(
        reply
            .head
            .headers
            .iter()
            .all(|header| !header.name.eq_ignore_ascii_case("content-encoding"))
    );
    assert_eq!(
        origin.seen()[0].header("accept-encoding"),
        Some("gzip, deflate"),
        "asked for what it can undo"
    );
}

#[test]
fn a_body_is_written_in_pieces_and_a_reply_is_read_in_pieces() {
    let dir = Scratch::new("exchange");
    let origin = Origin::start();
    let reach = direct_reach(&dir);

    // With a length the body goes out with it.
    let mut request = HttpRequest::new("POST", origin.url("/echo"));
    request.body_length = Some(11);
    let exchange = reach.begin(request).expect("begun");
    assert_eq!(exchange.write(b"hello ").expect("written"), 6);
    assert_eq!(exchange.write(b"world").expect("written"), 5);
    let head = exchange.finish().expect("the head");
    assert_eq!(head.status, 200);
    let mut got = Vec::new();
    let mut buffer = [0_u8; 4];
    loop {
        match exchange.read(&mut buffer, 2000).expect("read") {
            -1 => break,
            0 => {}
            count => got.extend_from_slice(&buffer[..usize::try_from(count).expect("count")]),
        }
    }
    assert_eq!(text(&got), "hello world");
    assert_eq!(origin.seen()[0].header("content-length"), Some("11"));

    // With none it goes out chunked.
    let exchange = reach
        .begin(HttpRequest::new("POST", origin.url("/echo")))
        .expect("begun");
    exchange.write(b"in ").expect("written");
    exchange.write(b"chunks").expect("written");
    exchange.finish().expect("the head");
    let mut got = [0_u8; 64];
    let mut length = 0;
    loop {
        match exchange.read(&mut got[length..], 2000).expect("read") {
            -1 => break,
            0 => {}
            count => length += usize::try_from(count).expect("count"),
        }
    }
    assert_eq!(text(&got[..length]), "in chunks");
    assert_eq!(
        origin.seen()[1].header("transfer-encoding"),
        Some("chunked")
    );

    // A request with no body has none to write, and a reply is not read before its head.
    let bare = reach
        .begin(HttpRequest::new("GET", origin.url("/hello")))
        .expect("begun");
    assert!(bare.write(b"x").is_err());
    assert!(bare.read(&mut buffer, 10).is_err());
    assert_eq!(bare.finish().expect("head").status, 200);
    bare.cancel().expect("cancelled");
    assert!(bare.read(&mut buffer, 10).is_err());
}

#[test]
fn a_route_that_does_not_open_sends_nothing_and_does_not_fall_back_to_a_direct_request() {
    let dir = Scratch::new("route");
    let origin = Origin::start();
    let reach = Reach::through(
        environments(&dir),
        ReachConfig::default(),
        Box::new(|| Err("route dead: the host has no such route".to_owned())),
    );
    let failed = refused(reach.fetch(HttpRequest::new("GET", origin.url("/hello"))));
    assert_eq!(word_of(&failed), word::ROUTE);
    assert!(
        failed.message().contains("the host has no such route"),
        "{}",
        failed.message()
    );
    assert!(
        refused(reach.begin(HttpRequest::new("GET", origin.url("/hello"))))
            .message()
            .starts_with("route")
    );
    assert!(
        origin.seen().is_empty(),
        "the request was sent on a route that never opened"
    );
}

#[test]
fn a_request_leaves_by_the_proxy_of_the_scope_s_route_with_its_login() {
    let dir = Scratch::new("proxy");
    let world = world("reach-proxy", &["reach.example.test"], b"through the proxy");
    let network = through(&world);
    let reach = Reach::through(
        environments(&dir),
        ReachConfig::default(),
        Box::new(move || Ok(Arc::clone(&network))),
    );
    let reply = reach
        .fetch(HttpRequest::new("GET", "https://reach.example.test/x"))
        .expect("answered through the proxy");
    assert_eq!(text(&reply.body.0), "through the proxy");
    assert_eq!(
        world.proxy.allowed(USER, PASSWORD),
        ["reach.example.test:443"]
    );
}

#[test]
fn a_session_s_reach_leaves_by_the_network_its_own_requests_use_and_each_scope_says_where_it_is() {
    let dir = Scratch::new("session");
    let world = world(
        "reach-session",
        &["reach.example.test"],
        b"through the session's route",
    );
    let session = Reach::session(
        environments(&dir),
        ReachConfig::default(),
        "s1",
        None,
        Some(through(&world)),
    );
    let scope = session.scope().expect("scope");
    assert_eq!(
        (
            scope.kind.as_str(),
            scope.name.as_deref(),
            scope.place.as_str(),
            scope.route.as_str()
        ),
        ("session", Some("s1"), "here", "the session's route")
    );
    let reply = session
        .fetch(HttpRequest::new("GET", "https://reach.example.test/x"))
        .expect("answered through the session's network");
    assert_eq!(text(&reply.body.0), "through the session's route");
    assert_eq!(
        world.proxy.allowed(USER, PASSWORD),
        ["reach.example.test:443"]
    );

    // A session with no network of its own leaves by the host's, and an account with no route of its own the same.
    let plain = Reach::session(
        environments(&dir),
        ReachConfig::default(),
        "s2",
        Some("alpha"),
        None,
    );
    let scope = plain.scope().expect("scope");
    assert_eq!(
        (scope.place.as_str(), scope.route.as_str()),
        ("alpha", "the host's route")
    );
    let account = Reach::account(environments(&dir), ReachConfig::default(), "acct");
    let scope = account.scope().expect("scope");
    assert_eq!(
        (scope.kind.as_str(), scope.name.as_deref()),
        ("account", Some("acct"))
    );
    let origin = Origin::start();
    assert_eq!(
        account
            .fetch(HttpRequest::new("GET", origin.url("/hello")))
            .expect("answered by the host's route")
            .head
            .status,
        200
    );
}

// ---- egress ----

/// A reach for a scope that uses the route `corp`, whose network is the stand-in proxy's.
fn corp_reach(dir: &Scratch, world: &crate::network::tests::World) -> Reach {
    let network = through(world);
    Reach::through(
        environments(dir),
        ReachConfig::default(),
        Box::new(move || Ok(Arc::clone(&network))),
    )
    .named("corp".to_owned())
}

#[test]
fn the_egress_a_scope_uses_is_always_given_whether_it_is_asked_for_by_no_id_or_by_its_own() {
    let dir = Scratch::new("egress-own");
    let world = world("egress-own", &["reach.example.test"], b"by corp");
    let reach = corp_reach(&dir, &world);
    for id in ["", "corp"] {
        let egress = reach.egress(id).expect("the scope's own route");
        let info = egress.describe().expect("described");
        assert_eq!(info.id, "corp", "asked for {id:?}");
        assert!(!info.route.contains("127.0.0.1"), "{}", info.route);
        let reply = egress
            .fetch(HttpRequest::new("GET", "https://reach.example.test/x"))
            .expect("answered through the route's proxy");
        assert_eq!(text(&reply.body.0), "by corp");
    }
    assert_eq!(
        world.proxy.allowed(USER, PASSWORD),
        ["reach.example.test:443", "reach.example.test:443"]
    );
}

#[test]
fn another_route_is_refused_as_one_the_host_does_not_have_unless_the_person_shared_it() {
    let dir = Scratch::new("egress-other");
    let world = world("egress-other", &["reach.example.test"], b"by corp");
    let reach = corp_reach(&dir, &world);
    // `system` and `direct` exist on every host and `ghost` on none, and no table shares either with this scope: the answers match.
    let said: Vec<String> = ["system", "direct", "ghost", "other"]
        .iter()
        .map(|id| {
            let error = refused(reach.egress(id));
            assert_eq!(word_of(&error), file_word::NOT_FOUND, "{id}");
            error.message().replace(id, "ID")
        })
        .collect();
    assert!(said.iter().all(|each| each == &said[0]), "{said:?}");
    assert!(said[0].contains("no egress ID"), "{said:?}");
    assert!(
        world.proxy.allowed(USER, PASSWORD).is_empty(),
        "nothing was sent"
    );
}

#[test]
fn an_egress_whose_route_does_not_open_sends_nothing_and_never_falls_back_to_a_direct_request() {
    let dir = Scratch::new("egress-dead");
    let origin = Origin::start();
    let reach = Reach::through(
        environments(&dir),
        ReachConfig::default(),
        Box::new(|| Err("route dead: the host has no such route".to_owned())),
    )
    .named("dead".to_owned());
    let error = refused(reach.egress(""));
    assert_eq!(word_of(&error), word::ROUTE);
    assert!(origin.seen().is_empty());
}

#[test]
fn an_egress_ends_with_the_call_that_was_lent_it() {
    let dir = Scratch::new("egress-ends");
    let world = world("egress-ends", &["reach.example.test"], b"by corp");
    let reach = corp_reach(&dir, &world);
    let egress = reach.egress("").expect("given");
    drop(reach);
    let error = refused(egress.fetch(HttpRequest::new("GET", "https://reach.example.test/x")));
    assert!(error.message().contains("ended"), "{}", error.message());
    assert!(world.proxy.allowed(USER, PASSWORD).is_empty());
}

#[test]
fn what_decides_a_route_is_allowed_is_its_own_or_the_persons_grant() {
    use super::egress::allowed;
    let never = || -> bool { panic!("the grant is asked for a route the scope does not use") };
    assert!(allowed(Some("corp"), "", never));
    assert!(allowed(Some("corp"), "corp", never));
    assert!(!allowed(Some("corp"), "other", || false));
    assert!(allowed(Some("corp"), "other", || true));
    assert!(!allowed(None, "corp", || false));
}

// ---- secrets ----

/// A value no real secret looks like, so a leak is found by its text.
const SECRET_VALUE: &str = "kx4-not-a-real-secret-77ab";

/// A configuration with the accounts `work` (whose settings name two secrets) and `other` (one), and the person's shares.
fn secret_config(shares: &str) -> Config {
    Config::from_str_in(
        &format!(
            "[host.accounts.work]
kind = \"anthropic-api-key\"
id = \"id-work\"
[host.accounts.work.settings]
key = \"{{secret:work-key}}\"
gateway = {{ token_secret = \"work-token\" }}
[host.accounts.other]
kind = \"anthropic-api-key\"
id = \"id-other\"
[host.accounts.other.settings]
key = \"{{secret:other-key}}\"
{shares}"
        ),
        Path::new("."),
    )
    .expect("a configuration")
}

/// A store of secrets whose reads a test can make fail, in the words a vault uses.
struct Shelf {
    held: Mutex<std::collections::BTreeMap<String, String>>,
    failing: Mutex<Option<String>>,
}

impl crate::stored_secrets::Book for Shelf {
    fn read(&self, id: &str) -> Result<Option<zeroize::Zeroizing<String>>, String> {
        if let Some(why) = self.failing.lock().expect("a lock").clone() {
            return Err(why);
        }
        Ok(self
            .held
            .lock()
            .expect("a lock")
            .get(id)
            .cloned()
            .map(zeroize::Zeroizing::new))
    }

    fn write(&self, id: &str, value: &str) -> Result<(), String> {
        self.held
            .lock()
            .expect("a lock")
            .insert(id.to_owned(), value.to_owned());
        Ok(())
    }
}

fn shelf(ids: &[&str]) -> Arc<Shelf> {
    Arc::new(Shelf {
        held: Mutex::new(
            ids.iter()
                .map(|id| ((*id).to_owned(), format!("{SECRET_VALUE}-{id}")))
                .collect(),
        ),
        failing: Mutex::new(None),
    })
}

fn value_of(reach: &Reach, id: &str) -> String {
    reach.secret(id).expect("given").expose().clone()
}

#[test]
fn an_account_reads_the_secrets_its_own_settings_name_and_no_other_account_does() {
    let dir = Scratch::new("secret-own");
    let _access = super::naming_secret_access(super::SecretAccess::of(&secret_config("")));
    let _book =
        crate::stored_secrets::naming(shelf(&["work-key", "work-token", "other-key", "unnamed"]));
    let work = Reach::account(environments(&dir), ReachConfig::default(), "id-work");
    assert_eq!(
        value_of(&work, "work-key"),
        format!("{SECRET_VALUE}-work-key")
    );
    assert_eq!(
        value_of(&work, "work-token"),
        format!("{SECRET_VALUE}-work-token"),
        "a text under a member that ends in _secret names one"
    );
    // Another account's secret, one nobody names and one the store does not hold answer alike.
    let said: Vec<String> = ["other-key", "unnamed", "ghost"]
        .iter()
        .map(|id| {
            let error = refused(work.secret(id));
            assert_eq!(word_of(&error), file_word::NOT_FOUND, "{id}");
            error.message().replace(id, "ID")
        })
        .collect();
    assert!(said.iter().all(|each| each == &said[0]), "{said:?}");
    assert!(said[0].contains("no secret ID"), "{said:?}");
    assert_eq!(word_of(&refused(work.secret(""))), file_word::NOT_FOUND);
    let other = Reach::account(environments(&dir), ReachConfig::default(), "id-other");
    assert_eq!(
        value_of(&other, "other-key"),
        format!("{SECRET_VALUE}-other-key")
    );
    assert_eq!(
        refused(other.secret("work-key")).message(),
        "not_found: no secret work-key"
    );
}

#[test]
fn the_host_and_a_session_own_no_secret_and_read_only_what_the_person_shared_with_them() {
    let dir = Scratch::new("secret-shared");
    let shares = "[host.secrets.unnamed]
share_with = [\"host\", \"account:other\", \"session:s1\"]
[host.secrets.everyone]
share_with = [\"session:*\"]
";
    let _access = super::naming_secret_access(super::SecretAccess::of(&secret_config(shares)));
    let _book = crate::stored_secrets::naming(shelf(&["unnamed", "everyone", "work-key"]));
    let host = Reach::host(environments(&dir), ReachConfig::default());
    assert_eq!(
        value_of(&host, "unnamed"),
        format!("{SECRET_VALUE}-unnamed")
    );
    assert_eq!(
        word_of(&refused(host.secret("everyone"))),
        file_word::NOT_FOUND
    );
    assert_eq!(
        word_of(&refused(host.secret("work-key"))),
        file_word::NOT_FOUND,
        "the host owns no account's secret"
    );
    let session =
        |id: &str| Reach::session(environments(&dir), ReachConfig::default(), id, None, None);
    assert_eq!(
        value_of(&session("s1"), "unnamed"),
        format!("{SECRET_VALUE}-unnamed")
    );
    assert_eq!(
        word_of(&refused(session("s2").secret("unnamed"))),
        file_word::NOT_FOUND
    );
    assert_eq!(
        value_of(&session("s2"), "everyone"),
        format!("{SECRET_VALUE}-everyone")
    );
    // An account is named by its id or by its name in canoa.cfg.
    let other = Reach::account(environments(&dir), ReachConfig::default(), "id-other");
    assert_eq!(
        value_of(&other, "unnamed"),
        format!("{SECRET_VALUE}-unnamed")
    );
    let work = Reach::account(environments(&dir), ReachConfig::default(), "id-work");
    assert_eq!(
        word_of(&refused(work.secret("unnamed"))),
        file_word::NOT_FOUND
    );
}

#[test]
fn a_locked_store_answers_locked_to_a_scope_that_may_read_and_not_found_to_one_that_may_not() {
    let dir = Scratch::new("secret-locked");
    let _access = super::naming_secret_access(super::SecretAccess::of(&secret_config("")));
    let book = shelf(&["work-key", "other-key"]);
    let _book = crate::stored_secrets::naming(book.clone());
    let work = Reach::account(environments(&dir), ReachConfig::default(), "id-work");
    *book.failing.lock().expect("a lock") = Some("the store is locked".to_owned());
    let locked = refused(work.secret("work-key"));
    assert_eq!(word_of(&locked), "locked", "{}", locked.message());
    // The store is not asked for what the scope may not read: it learns nothing of the lock.
    let hidden = refused(work.secret("other-key"));
    assert_eq!(word_of(&hidden), file_word::NOT_FOUND);
    *book.failing.lock().expect("a lock") = Some("the keyring did not answer".to_owned());
    assert_eq!(word_of(&refused(work.secret("work-key"))), "unavailable");
    *book.failing.lock().expect("a lock") = None;
    assert_eq!(
        value_of(&work, "work-key"),
        format!("{SECRET_VALUE}-work-key")
    );
}

#[test]
fn a_secret_is_never_in_what_a_reach_shows_a_failure_says_or_a_debug_prints() {
    let dir = Scratch::new("secret-redacted");
    let _access = super::naming_secret_access(super::SecretAccess::of(&secret_config("")));
    let book = shelf(&["work-key", "work-token"]);
    let _book = crate::stored_secrets::naming(book.clone());
    let work = Reach::account(environments(&dir), ReachConfig::default(), "id-work");
    let held = work.secret("work-key").expect("given");
    assert_eq!(format!("{held:?}"), "[redacted]");
    assert!(!format!("{work:?}").contains(SECRET_VALUE));
    *book.failing.lock().expect("a lock") = Some("the store is locked".to_owned());
    // A failure names the id and the store's words, never a value that was cached.
    let failed = refused(work.secret("work-token"));
    assert!(
        !failed.message().contains(SECRET_VALUE),
        "{}",
        failed.message()
    );
    // What a call was lent ends with it.
    drop(work);
}

#[test]
fn what_an_accounts_settings_name_is_every_template_and_every_member_that_ends_in_secret() {
    let mut found = std::collections::BTreeSet::new();
    super::secret::named_in_for_test(
        &serde_json::json!({
            "url": "https://x/{secret:a}/{secret:b}?k={secret:c",
            "list": ["{secret:d}", {"password_secret": "e"}],
            "plain": "no", "empty_secret": "", "count": 3,
        }),
        &mut found,
    );
    assert_eq!(
        found.iter().map(String::as_str).collect::<Vec<_>>(),
        ["a", "b", "d", "e"]
    );
}
#[test]
fn an_overlay_launcher_on_windows_quotes_each_argument_for_cmd() {
    let line = super::windows_launcher_line(
        r"C:\overlay commands\run.cmd",
        &[
            "reports & notes".to_owned(),
            r"C:\notes\".to_owned(),
            String::new(),
        ],
    )
    .expect("the arguments fit the batch launcher");
    assert_eq!(
        line,
        r#"""C:\overlay commands\run.cmd" "reports & notes" "C:\notes\\" """"#
    );
    assert!(super::windows_launcher_line("run.cmd", &["%value%".to_owned()]).is_err());
}
