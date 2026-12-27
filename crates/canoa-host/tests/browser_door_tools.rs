//! A browser's tools for a program that runs outside any session, through the real host and `canoa browser-mcp` as an agent's MCP
//! client starts it: each program is a stream of its own at the browser's extension, named by its client, and its stream ends with
//! it; with the browser not connected, or no host running, it still starts, says what is missing, and tells its client when the
//! tools are there; and a host is started only by a call. The extension is a stand-in that speaks the wire of `@tools`.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

mod linked;
mod support;

use std::io::{BufRead as _, BufReader, Write as _};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use canoa_host::home::{Home, LockError};
use canoa_host::{Link, LinkError};
use linked::{Hosted, entry};
use serde_json::{Value, json};
use support::{Scratch, WAIT, host_binary, host_command};

/// The browser's extension: it registers `edge`, answers each stream, and keeps what it heard.
struct Extension {
    link: Arc<Link>,
    heard: Arc<Mutex<Vec<Value>>>,
}

fn send(link: &Link, message: &Value) {
    let _ = link.send(message.to_string().as_bytes());
}

impl Extension {
    fn connect(host: &Hosted) -> Self {
        let link = Arc::new(
            host.local
                .open("@tools")
                .expect("the host takes a provider"),
        );
        send(&link, &json!({"type": "register", "provider": "edge"}));
        let heard = Arc::new(Mutex::new(Vec::new()));
        let (reads, kept) = (Arc::clone(&link), Arc::clone(&heard));
        std::thread::spawn(move || {
            loop {
                let message: Value = match reads.receive(Some(Duration::from_millis(100))) {
                    Ok(Some(bytes)) => serde_json::from_slice(&bytes).expect("JSON"),
                    Err(LinkError::Timeout) => continue,
                    _ => return,
                };
                let (stream, asked) = (&message["stream"], &message["message"]);
                let result = match asked["method"].as_str() {
                    Some("tools/list") => {
                        json!({"tools": [{"name": "browser_snapshot", "inputSchema": {"type": "object"}}]})
                    }
                    // A call the page never answers.
                    Some("tools/call") if asked["params"]["name"] == "browser_wait" => Value::Null,
                    Some("tools/call") => {
                        json!({"isError": false, "content": [{"type": "text", "text": format!("for {stream}")}]})
                    }
                    _ => Value::Null,
                };
                if !result.is_null() {
                    send(
                        &reads,
                        &json!({"type": "mcp", "stream": stream,
                            "message": {"jsonrpc": "2.0", "id": asked["id"], "result": result}}),
                    );
                }
                kept.lock().expect("not poisoned").push(message);
            }
        });
        let extension = Self { link, heard };
        extension.until("registered", |message| message["type"] == "registered");
        extension
    }

    fn until(&self, what: &str, wanted: impl Fn(&Value) -> bool) -> Value {
        let until = Instant::now() + WAIT;
        loop {
            let heard = self.heard.lock().expect("not poisoned").clone();
            if let Some(found) = heard.iter().find(|message| wanted(message)) {
                return found.clone();
            }
            assert!(Instant::now() < until, "never heard {what}: {heard:?}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

/// An agent's MCP client, with `canoa browser-mcp` as its server.
struct Client {
    child: Child,
    input: Option<ChildStdin>,
    lines: mpsc::Receiver<Value>,
}

impl Client {
    fn start(home: &Path, name: &str, more: &[(&str, &str)]) -> Self {
        let mut command: Command = host_command();
        command
            .args(["browser-mcp", "--browser", "edge"])
            .env("AGENTIC_PEER_HOME", home)
            .env_remove("SSH_CONNECTION")
            .env("CANOA_CONFIG", home.with_file_name("canoa.cfg"))
            .envs(more.iter().copied())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        let mut child = command.spawn().expect("canoa browser-mcp starts");
        let output = BufReader::new(child.stdout.take().expect("its output"));
        let (sender, lines) = mpsc::channel();
        std::thread::spawn(move || {
            for line in output.lines().map_while(Result::ok) {
                let _ = sender.send(serde_json::from_str(&line).expect("one message a line"));
            }
        });
        let mut client = Self {
            input: child.stdin.take(),
            child,
            lines,
        };
        client.say(&json!({"jsonrpc": "2.0", "id": 0, "method": "initialize",
            "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": name, "version": "1"}}}));
        let hello = client.answer(0);
        assert_eq!(hello["serverInfo"]["name"], "canoa-edge", "{hello}");
        assert_eq!(hello["capabilities"]["tools"]["listChanged"], true);
        client.say(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        client
    }

    fn say(&mut self, message: &Value) {
        let input = self.input.as_mut().expect("its input is open");
        writeln!(input, "{message}").expect("sent");
    }

    fn next(&self, what: &str, wanted: impl Fn(&Value) -> bool) -> Value {
        let until = Instant::now() + WAIT;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            let message = self
                .lines
                .recv_timeout(left)
                .unwrap_or_else(|error| panic!("no {what}: {error}"));
            if wanted(&message) {
                return message;
            }
        }
    }

    fn answer(&self, id: u64) -> Value {
        self.next("answer", |message| message["id"] == id)["result"].clone()
    }

    fn tools(&mut self, id: u64) -> Vec<String> {
        self.say(&json!({"jsonrpc": "2.0", "id": id, "method": "tools/list"}));
        self.answer(id)["tools"]
            .as_array()
            .expect("a list")
            .iter()
            .map(|tool| tool["name"].as_str().expect("a name").to_owned())
            .collect()
    }

    fn begin(&mut self, id: u64, tool: &str) {
        self.say(&json!({"jsonrpc": "2.0", "id": id, "method": "tools/call", "params": {"name": tool, "arguments": {}}}));
    }

    fn call(&mut self, id: u64, tool: &str) -> (bool, String) {
        self.begin(id, tool);
        said(&self.answer(id))
    }

    fn list_changed(&self) {
        self.next("changed list", |message| {
            message["method"] == "notifications/tools/list_changed"
        });
    }

    /// Ends as a client does, by closing the server's input.
    fn leave(mut self) {
        drop(self.input.take());
        let until = Instant::now() + WAIT;
        while self.child.try_wait().expect("waited").is_none() {
            assert!(Instant::now() < until, "it ends with its input");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn said(result: &Value) -> (bool, String) {
    (
        result["isError"] == true,
        result["content"][0]["text"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
    )
}

fn host() -> Hosted {
    Hosted::start(&entry("agent", "args = [\"--scripted\"]"))
}

#[test]
fn each_program_is_a_stream_of_its_own_that_ends_with_it() {
    let host = host();
    let home = host.scratch.0.join("home");
    let extension = Extension::connect(&host);
    let mut one = Client::start(&home, "first-agent", &[]);
    let mut two = Client::start(&home, "second-agent", &[]);
    assert_eq!(one.tools(1), ["browser_snapshot"]);
    // Both count their requests from the same number.
    let first = one.call(2, "browser_snapshot");
    let second = two.call(2, "browser_snapshot");
    assert!(!first.0 && !second.0, "{first:?} {second:?}");
    assert_ne!(first.1, second.1, "each has its own stream");
    let opened = |name: &'static str| {
        extension.until("open", move |message| {
            message["type"] == "open" && message["session"]["agent"] == name
        })
    };
    let stream = opened("first-agent");
    assert_eq!(
        stream["session"],
        json!({"agent": "first-agent", "via": "program"})
    );
    let other = opened("second-agent");
    one.leave();
    extension.until("close", |message| {
        message["type"] == "close" && message["stream"] == stream["stream"]
    });
    assert_eq!(
        two.call(3, "browser_snapshot").1,
        second.1,
        "the other goes on"
    );
    let heard = extension.heard.lock().expect("not poisoned").clone();
    assert!(
        !heard
            .iter()
            .any(|message| message["type"] == "close" && message["stream"] == other["stream"])
    );
    // What the extension says of a stream's list reaches that program.
    send(
        &extension.link,
        &json!({"type": "mcp", "stream": other["stream"],
            "message": {"jsonrpc": "2.0", "method": "notifications/tools/list_changed"}}),
    );
    two.list_changed();
    host.stop();
}

#[test]
fn a_browser_that_connects_later_is_told_and_its_tools_are_listed() {
    let host = host();
    let mut client = Client::start(&host.scratch.0.join("home"), "agent", &[]);
    assert_eq!(client.tools(1), ["browser_connect"]);
    // The call waits for the browser, which comes meanwhile.
    client.begin(2, "browser_connect");
    let _extension = Extension::connect(&host);
    let (error, text) = said(&client.answer(2));
    assert!(!error && text.contains("Edge is connected"), "{text}");
    assert_eq!(client.tools(3), ["browser_snapshot"]);
    host.stop();
}

#[test]
fn with_no_host_it_starts_says_what_to_do_and_finds_one_that_comes() {
    let scratch = Scratch::new();
    let home = scratch.0.join("home");
    std::fs::write(scratch.0.join("canoa.cfg"), "").expect("a configuration");
    let mut far = Client::start(
        &home,
        "agent",
        &[("SSH_CONNECTION", "192.0.2.1 1 192.0.2.2 22")],
    );
    let (error, text) = far.call(1, "browser_connect");
    assert!(error && text.contains("over ssh"), "{text}");
    drop(far);
    let mut client = Client::start(&home, "agent", &[]);
    assert_eq!(client.tools(1), ["browser_connect"]);
    let (error, text) = client.call(2, "browser_connect");
    assert!(error && text.contains("open Canoa"), "{text}");
    let host = Hosted::start_in(scratch, &entry("agent", "args = [\"--scripted\"]"), &[]);
    client.list_changed();
    let extension = Extension::connect(&host);
    assert_eq!(client.tools(3), ["browser_snapshot"]);
    // Whether a call was done is not known when the host goes under it.
    client.begin(4, "browser_wait");
    extension.until("the call", |message| {
        message["message"]["params"]["name"] == "browser_wait"
    });
    host.stop();
    let answer = client.next("answer", |message| message["id"] == 4);
    assert!(
        answer["error"].is_object() || answer["result"]["isError"] == true,
        "{answer}"
    );
}

/// The process that holds `home`, once one does.
fn holder(home: &Path) -> u32 {
    let until = Instant::now() + WAIT;
    loop {
        if let Err(LockError::Held {
            holder: Some(holder),
            ..
        }) = Home::at(home).probe()
        {
            return holder.pid;
        }
        assert!(Instant::now() < until, "a host was started");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn a_call_starts_the_recorded_program_and_a_list_does_not() {
    let scratch = Scratch::new();
    let home = scratch.0.join("home");
    let config = scratch.0.join("canoa.cfg");
    let launch = json!([
        "serve",
        "--allow-empty",
        "--method",
        support::method().name(),
        "--config",
        config
    ]);
    std::fs::write(
        &config,
        format!(
            "[host.native]\nprogram = {}\nargs = {launch}\n",
            json!(host_binary())
        ),
    )
    .expect("a configuration");
    let mut client = Client::start(&home, "agent", &[]);
    assert_eq!(client.tools(1), ["browser_connect"]);
    assert!(
        Home::at(&home).probe().is_ok(),
        "reading the list started nothing"
    );
    client.begin(2, "browser_connect");
    let pid = holder(&home);
    // The new host answers the door: its list of tools is worth reading again.
    client.list_changed();
    let ended = if cfg!(windows) {
        Command::new("taskkill")
            .args(["/F", "/PID", &pid.to_string()])
            .output()
    } else {
        Command::new("kill").arg(pid.to_string()).output()
    };
    assert!(ended.expect("it runs").status.success());
    let (error, _) = said(&client.answer(2));
    assert!(error, "the host went before the browser came");
}

#[test]
fn the_entry_for_a_client_names_this_program_and_home_or_ssh_and_the_other_computer() {
    let scratch = Scratch::new();
    let printed = |args: &[&str]| {
        host_command()
            .arg("mcp-config")
            .args(args)
            .env("AGENTIC_PEER_HOME", &scratch.0)
            .env_remove("CANOA_CONFIG")
            .output()
            .expect("canoa mcp-config runs")
    };
    let entry = |args: &[&str]| -> Value {
        let output = printed(args);
        assert!(output.status.success(), "{output:?}");
        serde_json::from_slice(&output.stdout).expect("JSON")
    };
    let here = &entry(&["--browser", "edge"])["mcpServers"]["canoa-edge"];
    assert_eq!(here["args"], json!(["browser-mcp", "--browser", "edge"]));
    assert_eq!(
        here["env"],
        json!({"AGENTIC_PEER_HOME": scratch.0.to_str()})
    );
    let there = &entry(&[
        "--browser",
        "chrome",
        "--ssh",
        "ana@laptop",
        "--name",
        "far",
    ])["mcpServers"]["far"];
    assert_eq!(there["command"], "ssh");
    let args = there["args"].as_array().expect("arguments");
    assert_eq!(args[args.len() - 2], "ana@laptop");
    assert_eq!(args[args.len() - 1], "canoa browser-mcp --browser chrome");
    assert!(there.get("env").is_none());
    for refused in [
        &["--browser", "edge", "--ssh", "-oProxyCommand=x"][..],
        &["--browser", "outlook"],
        &["--browser", "Edge"],
        &["--browser", "edge", "--name", "a b"],
        &["--ssh", "laptop"],
        &[],
    ] {
        assert!(!printed(refused).status.success(), "{refused:?}");
    }
}
