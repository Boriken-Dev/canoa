//! `canoa link`: the links a program of this computer carries over the command's standard streams, to the host that runs on
//! the home, which the command starts as a process of its own when none does.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

mod support;

use std::io::{Read as _, Write as _};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cabuya::mux::{Limits, Mux, Side, Stream, StreamEnd};
use coqui_transport::{Channel, Failure};
use coqui_transport_web::frame;
use serde_json::{Value, json};
use support::{Host, Scratch, WAIT, cwd, example, quoted, with_link};

const FRAME: usize = 64 * 1024 + 1024;
/// Longer than a stop waits for its links, and far shorter than a host that waits on one that is not read.
const STOPPED_WITHIN: Duration = Duration::from_secs(20);

/// An empty canoa.cfg in `scratch`, which `CANOA_CONFIG` names for a command given none.
fn empty_config(scratch: &Path) -> PathBuf {
    let path = scratch.join("empty.cfg");
    std::fs::write(&path, "").expect("an empty canoa.cfg");
    path
}

/// A `canoa link` process as the channel its links are carried on.
struct Pipes {
    child: Mutex<Child>,
    input: Mutex<Option<ChildStdin>>,
    frames: Mutex<mpsc::Receiver<Vec<u8>>>,
    said: Arc<Mutex<String>>,
}

impl Pipes {
    /// Runs `canoa link` on the home `home`, with `args` after it.
    fn start(scratch: &Path, home: &Path, args: &[&str]) -> Self {
        Self::start_with(scratch, home, args, &[])
    }

    /// [`Self::start`] with `env` in its environment too.
    fn start_with(scratch: &Path, home: &Path, args: &[&str], env: &[(&str, &str)]) -> Self {
        let mut command = support::host_command();
        // With no file named, it reads an empty one of the test's and never the person's.
        if args.contains(&"--config") {
            command.env_remove("CANOA_CONFIG");
        } else {
            command.env("CANOA_CONFIG", empty_config(scratch));
        }
        let mut child = command
            .arg("link")
            .args(args)
            .env("AGENTIC_PEER_HOME", home)
            .env("XDG_DATA_HOME", scratch.join("data"))
            .env("CANOA_LOG", "info")
            .envs(env.iter().copied())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("canoa link starts");
        let input = child.stdin.take();
        let mut output = child.stdout.take().expect("its output");
        let (send, frames) = mpsc::channel();
        std::thread::spawn(move || {
            let mut decoder = frame::Decoder::new(FRAME);
            let mut buffer = vec![0; FRAME];
            while let Ok(read @ 1..) = output.read(&mut buffer) {
                decoder.push(&buffer[..read]);
                while let Some(body) = decoder.next_frame().expect("only frames on its output") {
                    if send.send(body).is_err() {
                        return;
                    }
                }
            }
        });
        let said = Arc::new(Mutex::new(String::new()));
        let mut errors = child.stderr.take().expect("its errors");
        let into = Arc::clone(&said);
        std::thread::spawn(move || {
            let mut buffer = [0; 4096];
            while let Ok(read @ 1..) = errors.read(&mut buffer) {
                into.lock()
                    .expect("the log")
                    .push_str(&String::from_utf8_lossy(&buffer[..read]));
            }
        });
        Self {
            child: Mutex::new(child),
            input: Mutex::new(input),
            frames: Mutex::new(frames),
            said,
        }
    }

    fn close_input(&self) {
        drop(self.input.lock().expect("the input").take());
    }

    fn ended_within(&self, wait: Duration) -> Option<ExitStatus> {
        let until = Instant::now() + wait;
        loop {
            if let Some(status) = self
                .child
                .lock()
                .expect("the child")
                .try_wait()
                .expect("its status")
            {
                return Some(status);
            }
            if Instant::now() >= until {
                return None;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// What it said to the person, once it holds `text`.
    fn said(&self, text: &str) -> String {
        let until = Instant::now() + WAIT;
        loop {
            let said = self.said.lock().expect("the log").clone();
            if said.contains(text) {
                return said;
            }
            assert!(Instant::now() < until, "{text} was not said: {said}");
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

impl Drop for Pipes {
    fn drop(&mut self) {
        let child = self.child.get_mut().expect("the child");
        let _ = child.kill();
        let _ = child.wait();
    }
}

impl Channel for Pipes {
    fn send(&self, message: &[u8]) -> Result<(), Failure> {
        let bytes = frame::encode(message, FRAME).map_err(|_| Failure::Protocol)?;
        let mut input = self.input.lock().expect("the input");
        let input = input.as_mut().ok_or(Failure::PathLost)?;
        input
            .write_all(&bytes)
            .and_then(|()| input.flush())
            .map_err(|_| Failure::PathLost)
    }

    fn receive(&self, timeout: Option<Duration>) -> Result<Option<Vec<u8>>, Failure> {
        let frames = self.frames.lock().expect("the frames");
        match frames.recv_timeout(timeout.unwrap_or(WAIT)) {
            Ok(body) => Ok(Some(body)),
            Err(mpsc::RecvTimeoutError::Timeout) => Err(Failure::Timeout),
            Err(mpsc::RecvTimeoutError::Disconnected) => Ok(None),
        }
    }

    fn close(&self) {
        self.close_input();
    }

    fn is_closed(&self) -> bool {
        self.input.lock().expect("the input").is_none()
    }
}

/// Opens links on `pipes` for `body`.
fn linked<R>(pipes: &Pipes, body: impl FnOnce(&Mux<'_, Pipes>) -> R) -> R {
    Mux::run(pipes, Side::Dialed, Limits::default(), None, body)
}

/// An ACP conversation on one link.
struct Acp<'a, 'c>(&'a Stream<'c, Pipes>);

impl Acp<'_, '_> {
    fn send(&self, message: &Value) {
        self.0
            .send(message.to_string().as_bytes())
            .expect("the link takes it");
    }

    fn next(&self) -> Option<Value> {
        let until = Instant::now() + WAIT;
        loop {
            match self.0.receive(Some(Duration::from_millis(200))) {
                Ok(Some(message)) => {
                    return Some(serde_json::from_slice(&message).expect("JSON"));
                }
                Ok(None) => return None,
                Err(Failure::Timeout) => {
                    assert!(Instant::now() < until, "nothing arrived");
                }
                Err(_) => return None,
            }
        }
    }

    fn until(&self, wanted: impl Fn(&Value) -> bool) -> (Value, Vec<Value>) {
        let mut seen = Vec::new();
        loop {
            let message = self.next().expect("the link stays open");
            if wanted(&message) {
                return (message, seen);
            }
            seen.push(message);
        }
    }

    /// Sends a request and waits for its answer, with what came before it.
    fn request(&self, id: u64, method: &str, params: Value) -> (Value, Vec<Value>) {
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        let (answer, seen) =
            self.until(|message| message.get("method").is_none() && message["id"] == id);
        assert!(answer.get("error").is_none(), "{method}: {answer}");
        (answer["result"].clone(), seen)
    }

    fn initialize(&self) {
        self.request(
            1,
            "initialize",
            json!({"protocolVersion": 1, "clientCapabilities": {}}),
        );
    }

    fn open(&self, dir: &str) -> String {
        self.initialize();
        let (session, _) = self.request(2, "session/new", json!({"cwd": dir, "mcpServers": []}));
        session["sessionId"].as_str().expect("an id").to_owned()
    }

    fn attach(&self, session: &str, dir: &str) -> Vec<Value> {
        self.initialize();
        self.request(
            2,
            "session/load",
            json!({"sessionId": session, "cwd": dir, "mcpServers": []}),
        )
        .1
    }

    fn prompt(&self, id: u64, session: &str, text: &str) {
        self.send(
            &json!({"jsonrpc": "2.0", "id": id, "method": "session/prompt",
            "params": {"sessionId": session, "prompt": [{"type": "text", "text": text}]}}),
        );
    }

    fn answered(&self, id: u64) -> String {
        let (answer, seen) =
            self.until(|message| message.get("method").is_none() && message["id"] == id);
        assert_eq!(answer["result"]["stopReason"], "end_turn", "{answer}");
        said(&seen)
    }

    fn asked(&self) -> Value {
        self.until(|message| message["method"] == "session/request_permission")
            .0["id"]
            .clone()
    }

    fn allow(&self, id: &Value) {
        self.send(&json!({"jsonrpc": "2.0", "id": id,
            "result": {"outcome": {"outcome": "selected", "optionId": "allow"}}}));
    }

    /// How the link ended, once everything sent on it was read.
    fn ended(&self) -> StreamEnd {
        while self.next().is_some() {}
        self.0.end().expect("it ended")
    }
}

fn assert_stopping(end: &StreamEnd) {
    assert!(
        matches!(end, StreamEnd::Revoked(why) if why == "the host is stopping"),
        "{end:?}"
    );
}

/// The agent's words in `messages`.
fn said(messages: &[Value]) -> String {
    messages
        .iter()
        .filter(|message| message["method"] == "session/update")
        .filter(|message| message["params"]["update"]["sessionUpdate"] == "agent_message_chunk")
        .filter_map(|message| message["params"]["update"]["content"]["text"].as_str())
        .collect()
}

fn says(text: &'static str) -> impl Fn(&Value) -> bool {
    move |message| message["params"]["update"]["content"]["text"] == text
}

fn entry(extra: &str) -> String {
    format!(
        "[host.agents.shared]\nprogram = {}\nshared = true\n{extra}\n",
        quoted(&example("stdio_agent", false).to_string_lossy())
    )
}

/// How long a host these tests have the command start goes on unused, in seconds.
const IDLE: u64 = 2;

/// A canoa.cfg in `scratch` for a `canoa link` with no host beside it.
fn config(scratch: &Scratch, extra: &str) -> String {
    let path = scratch.0.join("canoa.cfg");
    std::fs::write(
        &path,
        format!(
            "{}\n[host]\nlink_idle_seconds = {IDLE}\n[host.warm]\nahead = 0\n",
            entry(extra)
        ),
    )
    .expect("canoa.cfg is written");
    path.to_string_lossy().into_owned()
}

/// Whether a host holds `home`.
fn held(home: &Path) -> bool {
    canoa_host::home::Home::at(home).probe().is_err()
}

/// Whether the host of `home` ends before `WAIT` is over.
fn freed(home: &Path) -> bool {
    let until = Instant::now() + WAIT;
    while held(home) {
        if Instant::now() >= until {
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    true
}

/// Ends the host the command started on this home, should a test fail before that host ended by itself.
struct Started(PathBuf);

impl Drop for Started {
    fn drop(&mut self) {
        if !held(&self.0) {
            return;
        }
        let Some(holder) = canoa_host::home::Home::at(&self.0).holder() else {
            return;
        };
        if holder.pid == std::process::id() {
            return;
        }
        let pid = holder.pid.to_string();
        let _ = if cfg!(windows) {
            Command::new("taskkill")
                .args(["/PID", &pid, "/T", "/F"])
                .output()
        } else {
            Command::new("kill").args(["-9", &pid]).output()
        };
    }
}

#[test]
fn a_conversation_begun_over_a_link_is_the_running_hosts_and_the_first_answer_settles_a_permission()
{
    let host = Host::start(&entry(""), 1);
    let key = support::key();
    host.pair(&key);
    // The person's own device, as their phone is: a key trusted with less takes no part in a session of theirs.
    let owned = host.command(&["own", &key.peer_id().to_string()]);
    assert!(owned.status.success(), "{owned:?}");
    let dir = cwd(&host.scratch);
    #[cfg(unix)]
    assert!(
        host.home().join("links.sock").exists(),
        "the socket the home's table names"
    );
    let pipes = Pipes::start(&host.scratch.0, &host.home(), &[]);
    linked(&pipes, |mux| {
        let stream = mux.open("shared").expect("a link");
        let link = Acp(&stream);
        let session = link.open(&dir);
        link.prompt(3, &session, "one");
        assert_eq!(link.answered(3), "echo: one");

        with_link(host.url("shared"), &key, host.peer, |other| {
            other.initialize().expect("answered");
            other.updates.borrow_mut().clear();
            other
                .request(
                    "session/load",
                    json!({"sessionId": session, "cwd": dir, "mcpServers": []}),
                )
                .expect("a second client attaches");
            assert_eq!(said(&other.updates.borrow()), "echo: one");
            let next = |method: &str| loop {
                let message = other.next_message(WAIT).expect("a message");
                if message["method"] == method {
                    return message;
                }
            };

            // Answered by the other client.
            link.prompt(4, &session, "ask first");
            link.asked();
            let asked = next("session/request_permission");
            other
                .send(&json!({"jsonrpc": "2.0", "id": asked["id"],
                    "result": {"outcome": {"outcome": "selected", "optionId": "allow"}}}))
                .expect("it answers");
            assert_eq!(link.answered(4), "the person chose allow");

            // Answered over the link.
            link.prompt(5, &session, "ask again");
            let id = link.asked();
            next("session/request_permission");
            link.allow(&id);
            next("_dev.boriken.coqui.acp/hub_permission_closed");
            assert_eq!(link.answered(5), "the person chose allow");
        })
        .expect("the other client's link");

        // A second `canoa link` takes part beside the first, which it does not displace.
        let second = Pipes::start(&host.scratch.0, &host.home(), &[]);
        linked(&second, |mux| {
            let stream = mux.open("shared").expect("a link");
            let beside = Acp(&stream);
            beside.attach(&session, &dir);
            link.prompt(6, &session, "still here");
            assert_eq!(link.answered(6), "echo: still here");
            beside.until(says("echo: still here"));
            second.close_input();
        });
        let status = second.ended_within(WAIT).expect("it ends with its input");
        assert!(status.success(), "{status}");

        // The control channel is a link like the entries', and a name the host has none of is refused.
        let control = mux.open("@control").expect("a link");
        let (methods, _) = Acp(&control).request(1, "sessions/running", json!({}));
        assert!(methods.to_string().contains(&session), "{methods}");
        let nothing = mux.open("nothing").expect("asked");
        assert!(matches!(Acp(&nothing).ended(), StreamEnd::Refused(_)));

        // Input closed in the middle of a turn: this command ends, and the turn goes on in the running host.
        link.prompt(7, &session, "ask last");
        link.asked();
        pipes.close_input();
    });
    let status = pipes.ended_within(WAIT).expect("it ends with its input");
    assert!(status.success(), "{status}");
    with_link(host.url("shared"), &key, host.peer, |other| {
        other.initialize().expect("answered");
        other
            .send(&json!({"jsonrpc": "2.0", "id": 9, "method": "session/load",
                "params": {"sessionId": session_of(), "cwd": dir, "mcpServers": []}}))
            .expect("sent");
        loop {
            let message = other
                .next_message(WAIT)
                .expect("the permission still waits");
            if message["method"] == "session/request_permission" {
                break;
            }
        }
    })
    .expect("a link");
}

/// The id `stdio_agent` gives every session.
fn session_of() -> &'static str {
    "fixture-session"
}

#[test]
fn with_no_host_running_the_command_starts_one_that_listens_as_usual_and_ends_when_unused() {
    let scratch = Scratch::new();
    let home = scratch.0.join("home");
    let _started = Started(home.clone());
    let address: SocketAddr = TcpListener::bind("127.0.0.1:0")
        .expect("a port")
        .local_addr()
        .expect("its address");
    let config = config(&scratch, &format!("listen = \"{address}\""));
    let dir = cwd(&scratch);
    let first = Pipes::start(&scratch.0, &home, &["--config", &config]);
    first.said("started one");
    let session = linked(&first, |mux| {
        let stream = mux.open("shared").expect("a link");
        let link = Acp(&stream);
        let session = link.open(&dir);
        link.prompt(3, &session, "one");
        assert_eq!(link.answered(3), "echo: one");
        // It is the ordinary host, so it is at its entry's address for every other client.
        TcpStream::connect(address).expect("the host listens");

        let second = Pipes::start(&scratch.0, &home, &["--config", &config]);
        second.said("linked to the host that is running");
        linked(&second, |mux| {
            let stream = mux.open("shared").expect("a link");
            let beside = Acp(&stream);
            assert_eq!(said(&beside.attach(&session, &dir)), "echo: one");
            // The command that started the host ends with its input, and the host does not end with it.
            first.close_input();
            let status = first.ended_within(WAIT).expect("it ends with its input");
            assert!(status.success(), "{status}");
            beside.prompt(3, &session, "two");
            assert_eq!(beside.answered(3), "echo: two");
            beside.prompt(4, &session, "ask last");
            beside.asked();
            second.close_input();
        });
        session
    });
    // A turn that waits for its answer keeps the host, with no client at all.
    std::thread::sleep(Duration::from_secs(IDLE * 3));
    assert!(held(&home), "the host ended with a turn running");

    let third = Pipes::start(&scratch.0, &home, &["--config", &config]);
    linked(&third, |mux| {
        let stream = mux.open("shared").expect("a link");
        let link = Acp(&stream);
        link.initialize();
        link.send(&json!({"jsonrpc": "2.0", "id": 2, "method": "session/load",
            "params": {"sessionId": session, "cwd": dir, "mcpServers": []}}));
        let id = link.asked();
        link.allow(&id);
        link.until(says("the person chose allow"));
        // A link that stays open keeps the host too.
        std::thread::sleep(Duration::from_secs(IDLE * 3));
        assert!(held(&home), "the host ended with a client linked");
        third.close_input();
    });
    // So does a session it keeps, with no turn running and nobody attached: its agent may have left work running.
    std::thread::sleep(Duration::from_secs(IDLE * 3));
    assert!(held(&home), "the host ended with a session kept");
    let fourth = Pipes::start(&scratch.0, &home, &["--config", &config]);
    linked(&fourth, |mux| {
        let stream = mux.open("shared").expect("a link");
        let link = Acp(&stream);
        link.attach(&session, &dir);
        link.request(3, "session/close", json!({"sessionId": session}));
        fourth.close_input();
    });
    assert!(freed(&home), "the host stayed with nothing using it");
    assert!(TcpStream::connect(address).is_err(), "it still listens");
}

#[test]
fn a_host_a_link_starts_is_no_runs_whoever_started_the_link() {
    let scratch = Scratch::new();
    let home = scratch.0.join("home");
    let _started = Started(home.clone());
    let config = config(&scratch, "");
    let dir = cwd(&scratch);
    let depth = canoa::brand::RUN_DEPTH;
    let pipes = Pipes::start_with(&scratch.0, &home, &["--config", &config], &[(depth, "2")]);
    pipes.said("started one");
    linked(&pipes, |mux| {
        let control = mux.open("@control").expect("a link");
        let control = Acp(&control);
        let out = scratch.0.join("depth.txt");
        // A terminal's shell has the host's environment.
        let (script, body, line, open) = if cfg!(windows) {
            let script = scratch.0.join("depth.cmd");
            (
                script.clone(),
                format!("@echo depth=[%{depth}%]>\"{}\"\r\n", out.display()),
                format!("& \"{}\"\r", script.display()),
                json!({"cwd": dir, "shell": "powershell", "cols": 200, "rows": 50}),
            )
        } else {
            let script = scratch.0.join("depth.sh");
            (
                script.clone(),
                format!("echo \"depth=[${{{depth}-}}]\" >'{}'\n", out.display()),
                format!("sh '{}'\r", script.display()),
                json!({"cwd": dir, "cols": 200, "rows": 50}),
            )
        };
        std::fs::write(&script, body).expect("the script");
        let (opened, _) = control.request(1, "terminal/open", open);
        control.request(
            2,
            "terminal/write",
            json!({"id": opened["id"], "data": data_encoding::BASE64.encode(line.as_bytes())}),
        );
        let until = Instant::now() + WAIT;
        let said = loop {
            let said = std::fs::read_to_string(&out).unwrap_or_default();
            if said.contains(']') {
                break said;
            }
            assert!(Instant::now() < until, "the shell said nothing");
            std::thread::sleep(Duration::from_millis(100));
        };
        assert_eq!(said.trim(), "depth=[]");
        control.request(3, "terminal/close", json!({"id": opened["id"]}));
        pipes.close_input();
    });
}

#[test]
fn two_links_started_at_once_reach_one_host() {
    let scratch = Scratch::new();
    let home = scratch.0.join("home");
    let _started = Started(home.clone());
    let config = config(&scratch, "");
    let dir = cwd(&scratch);
    let first = Pipes::start(&scratch.0, &home, &["--config", &config]);
    let second = Pipes::start(&scratch.0, &home, &["--config", &config]);
    linked(&first, |mux| {
        let stream = mux.open("shared").expect("a link");
        let link = Acp(&stream);
        let session = link.open(&dir);
        link.prompt(3, &session, "one");
        assert_eq!(link.answered(3), "echo: one");
        linked(&second, |mux| {
            let stream = mux.open("shared").expect("a link");
            let beside = Acp(&stream);
            assert_eq!(said(&beside.attach(&session, &dir)), "echo: one");
            second.close_input();
        });
        link.request(4, "session/close", json!({"sessionId": session}));
        first.close_input();
    });
    for pipes in [&first, &second] {
        let status = pipes.ended_within(WAIT).expect("it ends with its input");
        assert!(status.success(), "{status}");
    }
    assert!(freed(&home), "the host stayed with nothing using it");
}

#[test]
fn a_host_the_person_started_is_not_ended_for_being_unused() {
    let host = Host::start(&format!("{}[host]\nlink_idle_seconds = 1\n", entry("")), 1);
    let dir = cwd(&host.scratch);
    let pipes = Pipes::start(&host.scratch.0, &host.home(), &[]);
    linked(&pipes, |mux| {
        let stream = mux.open("shared").expect("a link");
        Acp(&stream).open(&dir);
        pipes.close_input();
    });
    assert!(pipes.ended_within(WAIT).expect("it ends").success());
    std::thread::sleep(Duration::from_secs(5));
    assert!(held(&host.home()), "the person's host ended");
}

#[test]
fn a_running_host_that_stops_ends_the_links_and_says_why() {
    let mut host = Host::start_with(&entry(""), 1, &["--until-stdin-closes"], &[]);
    let dir = cwd(&host.scratch);
    let home = host.home();
    let pipes = Pipes::start(&host.scratch.0, &home, &[]);
    pipes.said("linked to the host that is running");
    linked(&pipes, |mux| {
        let stream = mux.open("shared").expect("a link");
        let link = Acp(&stream);
        link.open(&dir);
        host.close_input();
        assert_stopping(&link.ended());
    });
    let status = pipes.ended_within(WAIT).expect("the command ends");
    assert_eq!(status.code(), Some(1), "{status}");
    pipes.said("has ended");
    // It started no host of its own.
    assert!(!pipes.said("has ended").contains("started one"));
}

#[test]
fn a_restart_asked_for_is_not_held_up_by_a_link_that_is_not_read() {
    let mut host = Host::start_with(&entry(""), 1, &["--supervised"], &[]);
    let dir = cwd(&host.scratch);
    let pipes = Pipes::start(&host.scratch.0, &host.home(), &[]);
    pipes.said("linked to the host that is running");
    linked(&pipes, |mux| {
        let stream = mux.open("shared").expect("a link");
        let unread = Acp(&stream);
        let session = unread.open(&dir);
        // An echo over the window of a stream: the host has more to hand over than this program takes.
        unread.prompt(3, &session, &"x".repeat(1_500_000));
        std::thread::sleep(Duration::from_secs(5));
        let control = mux.open("@control").expect("a link");
        Acp(&control).request(1, "host/restart", json!({}));
        let status = host.ended_within(STOPPED_WITHIN).expect("the host stops");
        assert_eq!(status.code(), Some(75), "{status}");
    });
}

#[test]
fn a_link_that_has_sent_nothing_goes_to_another_host_when_its_host_ends() {
    let mut host = Host::start_with(&entry(""), 1, &["--until-stdin-closes"], &[]);
    let home = host.home();
    let _started = Started(home.clone());
    let apart = Scratch::new();
    let config = config(&apart, "");
    let dir = cwd(&apart);
    let pipes = Pipes::start(&apart.0, &home, &["--config", &config]);
    pipes.said("linked to the host that is running");
    host.close_input();
    assert!(host.ended_within(WAIT).is_some(), "the host stops");
    pipes.said("started one");
    linked(&pipes, |mux| {
        let stream = mux.open("shared").expect("a link");
        let link = Acp(&stream);
        let session = link.open(&dir);
        link.prompt(3, &session, "one");
        assert_eq!(link.answered(3), "echo: one");
        link.request(4, "session/close", json!({"sessionId": session}));
        pipes.close_input();
    });
    assert!(pipes.ended_within(WAIT).expect("it ends").success());
    assert!(freed(&home), "the host stayed with nothing using it");
}

/// A host with one shared scripted agent, started with `env` too; the file is the empty canoa.cfg that what it starts reads.
fn scripted_host(env: &[(&str, &str)]) -> (Scratch, Host) {
    let apart = Scratch::new();
    let named = empty_config(&apart.0).to_string_lossy().into_owned();
    let mut with = vec![("CANOA_CONFIG", named.as_str())];
    with.extend_from_slice(env);
    let host = Host::start_with(
        &format!(
            "[host.agents.shared]\nprogram = {}\nargs = [\"--scripted\"]\nshared = true\n",
            quoted(&example("stdio_agent", false).to_string_lossy())
        ),
        1,
        &[],
        &with,
    );
    (apart, host)
}

/// Opens a terminal of the host, as the person would, and has its shell run `canoa link`, which must link.
fn the_persons_terminal_links(control: &Acp, scratch: &Path, dir: &str) {
    let out = scratch.join("terminal-link.txt");
    // A script the terminal's shell runs: `canoa link` with no input, what it says kept in a file.
    let program = support::host_binary();
    let (script, body, open) = if cfg!(windows) {
        (
            scratch.join("terminal-link.cmd"),
            format!("@\"{program}\" link <NUL 2>\"{}\"\r\n", out.display()),
            json!({"cwd": dir, "shell": "powershell", "cols": 200, "rows": 50}),
        )
    } else {
        (
            scratch.join("terminal-link.sh"),
            format!("'{program}' link </dev/null 2>'{}'\n", out.display()),
            json!({"cwd": dir, "cols": 200, "rows": 50}),
        )
    };
    std::fs::write(&script, body).expect("the script");
    let line = if cfg!(windows) {
        format!("& \"{}\"\r", script.display())
    } else {
        format!("sh '{}'\r", script.display())
    };
    let (opened, _) = control.request(1, "terminal/open", open);
    control.request(
        2,
        "terminal/write",
        json!({"id": opened["id"], "data": data_encoding::BASE64.encode(line.as_bytes())}),
    );
    let until = Instant::now() + WAIT;
    loop {
        let said = std::fs::read_to_string(&out).unwrap_or_default();
        if said.contains("linked to the host that is running") {
            break;
        }
        assert!(
            !said.contains("does not link") && Instant::now() < until,
            "the person's terminal was not linked: {said}"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    control.request(3, "terminal/close", json!({"id": opened["id"]}));
}

/// Git for Windows' Bash, beside the `git` this computer has, written as Bash reads a path.
#[cfg(windows)]
fn git_bash() -> String {
    let told = Command::new("git")
        .arg("--exec-path")
        .output()
        .expect("git is on PATH");
    PathBuf::from(String::from_utf8_lossy(&told.stdout).trim())
        .ancestors()
        .map(|dir| dir.join("bin").join("bash.exe"))
        .find(|file| file.is_file())
        .expect("Git's Bash beside git")
        .to_string_lossy()
        .replace('\\', "/")
}

/// Commands an agent's tool may run `canoa link` by. Each but the first leaves the line of parents on some system: the program
/// that started the link has ended, or was never its parent as the system counts it.
#[cfg(windows)]
fn ways_to_link(_scratch: &Path) -> Vec<(&'static str, Value)> {
    let bash = git_bash();
    let program = support::host_binary().replace('\\', "/");
    let shell = |script: String| json!([bash, "-c", script]);
    vec![
        ("by name", json!([support::host_binary(), "link"])),
        // A command follows each, so that Bash starts a process for it instead of becoming it.
        ("env", shell(format!("env A=1 '{program}' link; exit $?"))),
        (
            "timeout",
            shell(format!("timeout 60 '{program}' link; exit $?")),
        ),
        (
            "a shell in a shell",
            shell(format!(
                "bash -c \"bash -c \\\"'{program}' link\\\"\"; exit $?"
            )),
        ),
    ]
}

/// As the Windows one.
#[cfg(unix)]
fn ways_to_link(scratch: &Path) -> Vec<(&'static str, Value)> {
    let program = support::host_binary();
    let out = scratch.join("background.txt");
    let out = out.display();
    vec![
        ("by name", json!([program, "link"])),
        ("env", json!(["env", "A=1", program, "link"])),
        // The shell ends at once; what it left runs after, under another parent, and says how it went in a file.
        (
            "a background job of an ended shell",
            json!([
                "sh",
                "-c",
                format!(
                    "( sleep 1; '{program}' link </dev/null >'{out}' 2>&1; echo \"ended $?\" >>'{out}' ) >/dev/null 2>&1 & exit 0"
                )
            ]),
        ),
    ]
}

/// A command that takes the mark off and then runs `canoa link` from a shell that stays its parent.
fn without_the_mark(scratch: &Path) -> Value {
    let program = support::host_binary();
    let mark = canoa::brand::AGENT_STARTED;
    if cfg!(windows) {
        let script = scratch.join("unmarked.cmd");
        std::fs::write(
            &script,
            format!("@set {mark}=\r\n@\"{program}\" link <NUL\r\n"),
        )
        .expect("the script");
        json!(["cmd", "/d", "/c", script])
    } else {
        json!([
            "sh",
            "-c",
            format!("unset {mark}; '{program}' link </dev/null; exit $?")
        ])
    }
}

#[test]
fn a_program_an_agent_starts_is_refused_a_link_and_one_in_the_persons_terminal_is_not() {
    let (_apart, host) = scripted_host(&[]);
    let dir = cwd(&host.scratch);
    let pipes = Pipes::start(&host.scratch.0, &host.home(), &[]);
    linked(&pipes, |mux| {
        let stream = mux.open("shared").expect("a link");
        let link = Acp(&stream);
        let session = link.open(&dir);
        // The agent runs `canoa link` as a tool of its own would.
        let mut answers = Vec::new();
        for (id, (way, run)) in (3..).zip(ways_to_link(&host.scratch.0)) {
            link.prompt(id, &session, &format!("Run {run}"));
            let mut answer = link.answered(id);
            if way == "a background job of an ended shell" {
                answer = ended_in(&host.scratch.0.join("background.txt"));
            }
            answers.push((way, answer));
        }
        let linked: Vec<_> = answers
            .iter()
            .filter(|(_, answer)| {
                !answer.contains("does not link") || answer.contains("linked to the host")
            })
            .collect();
        assert!(linked.is_empty(), "these linked: {linked:#?}");

        // The host reads the line of parents too, which holds for a program that has lost the mark and not its parents.
        link.prompt(
            20,
            &session,
            &format!("Run {}", without_the_mark(&host.scratch.0)),
        );
        let answer = link.answered(20);
        assert!(answer.contains("this host does not link"), "{answer}");

        // What the person starts in a terminal of the host is theirs.
        let control = mux.open("@control").expect("a link");
        the_persons_terminal_links(&Acp(&control), &host.scratch.0, &dir);
        pipes.close_input();
    });
}

/// What `file` holds once the program writing it has ended.
fn ended_in(file: &Path) -> String {
    let until = Instant::now() + WAIT;
    loop {
        let said = std::fs::read_to_string(file).unwrap_or_default();
        if said.contains("ended ") {
            return said;
        }
        assert!(Instant::now() < until, "it has not ended: {said}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[test]
fn the_persons_terminal_is_no_agents_under_a_host_an_agent_started() {
    let (_apart, host) = scripted_host(&[(canoa::brand::AGENT_STARTED, "1")]);
    let dir = cwd(&host.scratch);
    let pipes = Pipes::start(&host.scratch.0, &host.home(), &[]);
    linked(&pipes, |mux| {
        let control = mux.open("@control").expect("a link");
        the_persons_terminal_links(&Acp(&control), &host.scratch.0, &dir);
        pipes.close_input();
    });
}

#[test]
fn a_program_that_carries_the_mark_neither_starts_a_host_nor_reaches_one() {
    let scratch = Scratch::new();
    let home = scratch.0.join("home");
    let _started = Started(home.clone());
    let config = config(&scratch, "");
    let pipes = Pipes::start_with(
        &scratch.0,
        &home,
        &["--config", &config],
        &[(canoa::brand::AGENT_STARTED, "1")],
    );
    let status = pipes.ended_within(WAIT).expect("it is refused at once");
    assert_eq!(status.code(), Some(1), "{status}");
    pipes.said("does not link");
    // It says what it saw, and what the person does when the shell is their own.
    pipes.said(canoa::brand::AGENT_STARTED);
    pipes.said("open a terminal of your own");
    assert!(!home.exists(), "the home was touched");
}

#[test]
fn a_link_read_slowly_holds_up_no_other_and_a_large_message_arrives_whole() {
    let scratch = Scratch::new();
    let home = scratch.0.join("home");
    let _started = Started(home.clone());
    let config = config(&scratch, "");
    let dir = cwd(&scratch);
    let pipes = Pipes::start(&scratch.0, &home, &["--config", &config]);
    let large = "a line\nand another\n".repeat(400_000);
    // Over the window of a stream, so what follows its echo waits until the link is read.
    let over_a_window = "x".repeat(1_500_000);
    linked(&pipes, |mux| {
        let slow = mux.open("shared").expect("a link");
        let slow = Acp(&slow);
        let session = slow.open(&dir);
        slow.prompt(3, &session, &large);
        assert_eq!(slow.answered(3), format!("echo: {large}"));

        slow.prompt(4, &session, &over_a_window);
        std::thread::sleep(Duration::from_secs(5));
        let other = mux.open("@control").expect("a link");
        let other = Acp(&other);
        for id in 1..20 {
            other.request(id, "sessions/running", json!({}));
        }
        assert_eq!(slow.answered(4), format!("echo: {over_a_window}"));
        pipes.close_input();
    });
    let status = pipes.ended_within(WAIT).expect("it ends with its input");
    assert!(status.success(), "{status}");
}

#[test]
fn a_config_that_cannot_be_read_and_a_home_held_by_what_takes_no_link_end_with_their_status() {
    let scratch = Scratch::new();
    let home = scratch.0.join("home");
    let missing = scratch.0.join("missing.cfg");
    let pipes = Pipes::start(&scratch.0, &home, &["--config", &missing.to_string_lossy()]);
    let status = pipes.ended_within(WAIT).expect("it ends");
    assert_eq!(status.code(), Some(2), "{status}");
    pipes.said("missing.cfg");
    let broken = scratch.0.join("broken.cfg");
    std::fs::write(&broken, "[host.agents").expect("a file");
    let pipes = Pipes::start(&scratch.0, &home, &["--config", &broken.to_string_lossy()]);
    let status = pipes.ended_within(WAIT).expect("it ends");
    assert_eq!(status.code(), Some(2), "{status}");

    let config = config(&scratch, "");
    let _held = canoa_host::home::Home::at(&home)
        .lock("a test")
        .expect("the home");
    let pipes = Pipes::start(&scratch.0, &home, &["--config", &config]);
    let status = pipes.ended_within(WAIT).expect("it gives up");
    assert_eq!(status.code(), Some(3), "{status}");
    pipes.said("takes no link");
}
