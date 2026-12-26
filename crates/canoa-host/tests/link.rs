//! `canoa link`: the links a program of this computer carries over the command's standard streams, to the host that runs on
//! the home or to one the command serves itself.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

mod support;

use std::io::{Read as _, Write as _};
use std::path::Path;
use std::process::{Child, ChildStdin, ExitStatus, Stdio};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cabuya::mux::{Limits, Mux, Side, Stream, StreamEnd};
use coqui_transport::{Channel, Failure};
use coqui_transport_web::frame;
use serde_json::{Value, json};
use support::{Host, Scratch, WAIT, cwd, example, quoted, with_link};

const FRAME: usize = 64 * 1024 + 1024;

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
        let mut command = support::host_command();
        let mut child = command
            .arg("link")
            .args(args)
            .env("AGENTIC_PEER_HOME", home)
            .env("XDG_DATA_HOME", scratch.join("data"))
            .env_remove("CANOA_CONFIG")
            .env("CANOA_LOG", "info")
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

/// A canoa.cfg in `scratch` for a `canoa link` with no host beside it.
fn config(scratch: &Scratch, extra: &str) -> String {
    let path = scratch.0.join("canoa.cfg");
    std::fs::write(&path, format!("{}\n[host.warm]\nahead = 0\n", entry(extra)))
        .expect("canoa.cfg is written");
    path.to_string_lossy().into_owned()
}

#[test]
fn a_conversation_begun_over_a_link_is_the_running_hosts_and_the_first_answer_settles_a_permission()
{
    let host = Host::start(&entry(""), 1);
    let key = support::key();
    host.pair(&key);
    let dir = cwd(&host.scratch);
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
fn with_no_host_running_the_command_serves_one_that_listens_nowhere_and_ends_after_the_turn() {
    let scratch = Scratch::new();
    let home = scratch.0.join("home");
    // The entry's address is taken, so a host that bound it would not start.
    let taken = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
    let listen = format!("listen = \"{}\"", taken.local_addr().expect("its address"));
    let config = config(&scratch, &listen);
    let dir = cwd(&scratch);
    let first = Pipes::start(&scratch.0, &home, &["--config", &config]);
    first.said("no host runs on this home");
    linked(&first, |mux| {
        let stream = mux.open("shared").expect("a link");
        let link = Acp(&stream);
        let session = link.open(&dir);
        link.prompt(3, &session, "one");
        assert_eq!(link.answered(3), "echo: one");

        let second = Pipes::start(&scratch.0, &home, &["--config", &config]);
        linked(&second, |mux| {
            let stream = mux.open("shared").expect("a link");
            let beside = Acp(&stream);
            assert_eq!(said(&beside.attach(&session, &dir)), "echo: one");
            link.prompt(4, &session, "ask first");
            link.asked();
            let id = beside.asked();

            first.close_input();
            first.said("closed with a turn running");
            assert_eq!(
                first.ended_within(Duration::from_secs(3)),
                None,
                "the host waits for the turn"
            );
            beside.allow(&id);
            beside.until(says("the person chose allow"));

            assert_stopping(&beside.ended());
        });
        let status = second.ended_within(WAIT).expect("its host ended");
        assert_eq!(status.code(), Some(1), "{status}");
        second.said("has ended");
    });
    let status = first.ended_within(WAIT).expect("it ends after the turn");
    assert!(status.success(), "{status}");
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
    assert!(!pipes.said("has ended").contains("serving one"));
}

#[test]
fn a_link_read_slowly_holds_up_no_other_and_a_large_message_arrives_whole() {
    let scratch = Scratch::new();
    let config = config(&scratch, "");
    let dir = cwd(&scratch);
    let pipes = Pipes::start(&scratch.0, &scratch.0.join("home"), &["--config", &config]);
    let large = "a line\nand another\n".repeat(400_000);
    linked(&pipes, |mux| {
        let slow = mux.open("shared").expect("a link");
        let slow = Acp(&slow);
        let session = slow.open(&dir);
        // Its echo is several times the window of a stream, and nothing reads it yet.
        slow.prompt(3, &session, &large);

        let other = mux.open("@control").expect("a link");
        let other = Acp(&other);
        for id in 1..20 {
            other.request(id, "sessions/running", json!({}));
        }

        assert_eq!(slow.answered(3), format!("echo: {large}"));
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

    let config = config(&scratch, "");
    let _held = canoa_host::home::Home::at(&home)
        .lock("a test")
        .expect("the home");
    let pipes = Pipes::start(&scratch.0, &home, &["--config", &config]);
    let status = pipes.ended_within(WAIT).expect("it gives up");
    assert_eq!(status.code(), Some(3), "{status}");
    pipes.said("takes no link");
}

/// What another user of the computer gets: the system keeps them off the socket, and the host closes their connection should
/// the socket ever let them on.
#[cfg(unix)]
#[test]
#[ignore = "needs passwordless sudo and setpriv, to connect as another user"]
fn a_link_socket_takes_no_other_user() {
    use std::os::unix::fs::PermissionsExt as _;
    let host = Host::start(&entry(""), 1);
    let socket = host.home().join("links.sock");
    let as_another = || {
        let script = "import socket,sys\n\
            s=socket.socket(socket.AF_UNIX)\n\
            try: s.connect(sys.argv[1])\n\
            except PermissionError: sys.exit(3)\n\
            s.settimeout(5)\n\
            try: sys.exit(4 if s.recv(1)==b'' else 5)\n\
            except socket.timeout: sys.exit(6)\n\
            except ConnectionResetError: sys.exit(4)\n";
        std::process::Command::new("sudo")
            .args([
                "-n",
                "setpriv",
                "--reuid=65534",
                "--regid=65534",
                "--clear-groups",
            ])
            .args(["python3", "-I", "-c", script])
            .arg(&socket)
            .status()
            .expect("sudo runs")
            .code()
    };
    let open = |path: &Path, mode: u32| {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
            .expect("the mode changes");
    };
    open(&host.scratch.0, 0o711);
    open(&host.home(), 0o711);
    assert_eq!(as_another(), Some(3), "the system refuses the connect");
    open(&socket, 0o666);
    assert_eq!(as_another(), Some(4), "the host closes the connection");
}
