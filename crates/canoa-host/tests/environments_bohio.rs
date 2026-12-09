//! A Bohío node as an environment of the real host, against a real `bohio serve` on loopback: the program is the `bohio` that
//! `CANOA_TEST_BOHIO` names (built from the revision `agentic-host-bohio` pins), its configuration, data and peers file are in a
//! folder of the test's own, and the agent is the scripted stand-in. A key the node has not approved is refused and the node lists
//! it as waiting; once approved the agent runs through the node and a terminal opens in it.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

mod linked;
mod support;

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use linked::{Hosted, ask, entry, next, said};
use serde_json::{Value, json};
use support::{Scratch, quoted};

/// The `bohio` program the tests serve with.
fn program() -> String {
    let program = std::env::var("CANOA_TEST_BOHIO").unwrap_or_default();
    assert!(
        !program.is_empty(),
        "CANOA_TEST_BOHIO names no bohio program"
    );
    program
}

/// A `bohio serve` on loopback that is killed when dropped.
struct Node {
    child: Child,
    out: Arc<Mutex<String>>,
    /// What the node says on its standard error.
    log: PathBuf,
    config: PathBuf,
    peers: PathBuf,
    endpoint: String,
    id: String,
}

/// A folder only this account may change: a node refuses a configuration another account could rewrite, and a test's temporary
/// folder is shared with other accounts on a machine that has them.
fn private(dir: &Path) {
    std::fs::create_dir_all(dir).expect("a folder");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)).expect("private");
    }
    #[cfg(windows)]
    {
        let account = format!(
            r"{}\{}",
            std::env::var("USERDOMAIN").unwrap_or_default(),
            std::env::var("USERNAME").unwrap_or_default()
        );
        let done = Command::new("icacls")
            .arg(dir)
            .args(["/inheritance:r", "/grant:r"])
            .arg(format!("{account}:(OI)(CI)F"))
            .args(["SYSTEM:(OI)(CI)F", r"BUILTIN\Administrators:(OI)(CI)F"])
            .output()
            .expect("icacls runs");
        assert!(
            done.status.success(),
            "{}",
            String::from_utf8_lossy(&done.stdout)
        );
    }
}

impl Node {
    fn start(parent: &Path) -> Self {
        let dir = &parent.join("node");
        private(dir);
        let data = dir.join("node-data");
        std::fs::create_dir_all(&data).expect("a folder");
        let config = dir.join("node.cfg");
        std::fs::write(
            &config,
            format!(
                "[service]\nname = \"test-node\"\ndata_dir = '{}'\n[link]\nrecheck = \"1s\"\n",
                data.display()
            ),
        )
        .expect("the node's configuration");
        let peers = dir.join("peers.cfg");
        std::fs::write(&peers, "").expect("an empty peers file");
        let mut child = Command::new(program())
            .args(["serve", "--config"])
            .arg(&config)
            .arg("--config")
            .arg(&peers)
            .args(["--listen", "tcp://127.0.0.1:0"])
            .env_remove("BOHIO_CONFIG")
            .env("BOHIO_LOG", "warn")
            .env("NO_COLOR", "1")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(std::fs::File::create(dir.join("node.err")).expect("a log"))
            .spawn()
            .expect("the node starts");
        let out = Arc::new(Mutex::new(String::new()));
        let (mut source, sink) = (child.stdout.take().expect("piped"), Arc::clone(&out));
        std::thread::spawn(move || {
            let mut buffer = [0_u8; 4096];
            while let Ok(count) = source.read(&mut buffer) {
                if count == 0 {
                    break;
                }
                sink.lock()
                    .expect("a lock")
                    .push_str(&String::from_utf8_lossy(&buffer[..count]));
            }
        });
        let mut node = Self {
            child,
            out,
            log: dir.join("node.err"),
            config,
            peers,
            endpoint: String::new(),
            id: String::new(),
        };
        node.endpoint = node.line("listening ");
        node.id = node.line("host ");
        node
    }

    /// The rest of the first line of the node's output that starts with `prefix`.
    fn line(&mut self, prefix: &str) -> String {
        let until = Instant::now() + Duration::from_secs(60);
        loop {
            let out = self.out.lock().expect("a lock").clone();
            if let Some(rest) = out.lines().find_map(|line| line.strip_prefix(prefix)) {
                return rest.trim().to_owned();
            }
            assert!(
                self.child.try_wait().expect("asked").is_none(),
                "the node ended before printing `{prefix}`: {out} {}",
                std::fs::read_to_string(&self.log).unwrap_or_default()
            );
            assert!(Instant::now() < until, "no `{prefix}` line: {out}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Runs `bohio ARGS` against this node's configuration and returns its standard output.
    fn tool(&self, args: &[&str]) -> String {
        let output = Command::new(program())
            .args(args)
            .arg("--config")
            .arg(&self.config)
            .arg("--config")
            .arg(&self.peers)
            .env_remove("BOHIO_CONFIG")
            .env("NO_COLOR", "1")
            .output()
            .expect("bohio runs");
        assert!(
            output.status.success(),
            "bohio {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).into_owned()
    }

    /// The ids of the keys the node holds waiting for its operator.
    fn waiting(&self) -> Vec<String> {
        let listed: Value =
            serde_json::from_str(self.tool(&["peer", "list", "--format", "json"]).trim())
                .expect("a list");
        listed["waiting"]
            .as_array()
            .expect("a list of waiting keys")
            .iter()
            .filter_map(|peer| peer["id"].as_str().map(str::to_owned))
            .collect()
    }

    /// Approves `id` for what `allow` names, with files under `root`.
    fn approve(&self, id: &str, allow: &str, root: &Path) {
        let root = root.to_string_lossy();
        self.tool(&["peer", "approve", id, "--allow", allow, "--fs-root", &root]);
    }
}

impl Drop for Node {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The host's table for the node, and the entry of the scripted agent that runs there.
fn config(dir: &Path, node: &Node) -> String {
    format!(
        "[host.environments.box]\nkind = \"bohio\"\nendpoint = {}\nserver = {}\nidentity = {}\nreconnect_after = \"0s\"\n\n{}",
        quoted(&node.endpoint),
        quoted(&node.id),
        quoted(&dir.join("client-identity").to_string_lossy()),
        entry("placed", "args = [\"--scripted\"]\nenvironment = \"box\""),
    )
}

fn open(host: &Hosted, work: &Path) -> Result<String, String> {
    let link = host
        .local
        .open("placed")
        .map_err(|why| format!("{why:?}"))?;
    ask(
        &link,
        1,
        "initialize",
        json!({"protocolVersion": 1, "clientCapabilities": {}}),
    )?;
    let (session, _) = ask(
        &link,
        2,
        "session/new",
        json!({"cwd": work.to_string_lossy(), "mcpServers": []}),
    )?;
    let id = session["sessionId"].as_str().expect("an id").to_owned();
    let (_, updates) = ask(
        &link,
        3,
        "session/prompt",
        json!({"sessionId": id, "prompt": [{"type": "text", "text": "Pid"}]}),
    )?;
    Ok(said(&updates))
}

fn waits_for(what: &str, mut done: impl FnMut() -> bool) {
    let until = Instant::now() + Duration::from_secs(30);
    while Instant::now() < until {
        if done() {
            return;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    panic!("{what} did not happen in time");
}

#[test]
#[ignore = "needs CANOA_TEST_BOHIO, a `bohio` program"]
fn an_unapproved_key_is_refused_and_waits_and_once_approved_the_agent_runs_through_the_node() {
    let scratch = Scratch::new();
    let node = Node::start(&scratch.0);
    let work = scratch.0.join("work");
    std::fs::create_dir_all(&work).expect("a folder");
    let host = Hosted::start_in_setup(scratch, |dir| config(dir, &node), &[]);

    // The host's key is not the node's yet: the session is refused, the node holds the key for its operator, and the host says the
    // environment waits, with the command to run there.
    assert!(
        open(&host, &work).is_err(),
        "a key the node has not approved"
    );
    waits_for("the node listing the host's key", || {
        !node.waiting().is_empty()
    });
    let waiting = node.waiting();
    assert_eq!(waiting.len(), 1, "{waiting:?}");
    let control = host.local.open("@control").expect("a link");
    let (listed, _) = ask(&control, 1, "environments/list", json!({})).expect("listed");
    let box_row = listed["environments"]
        .as_array()
        .expect("rows")
        .iter()
        .find(|row| row["name"] == "box")
        .expect("the node is listed");
    assert_eq!(box_row["state"], "waiting", "{box_row}");
    assert!(
        box_row["detail"]
            .as_str()
            .is_some_and(|detail| detail.contains("bohio peer approve")),
        "the command to run on the node: {box_row}"
    );

    // Approved for information only, it still may not run programs: the node refuses, not the host.
    node.approve(&waiting[0], "info", &work);
    std::thread::sleep(Duration::from_millis(1500));
    assert!(open(&host, &work).is_err(), "no `exec` in the grant");

    // Approved to run programs, the scripted agent starts under the node and answers.
    node.approve(&waiting[0], "info,fs.read,fs.write,exec,shell", &work);
    let (listed, _) = {
        let mut seen = None;
        waits_for("the node answering", || {
            seen = ask(&control, 2, "environments/list", json!({})).ok();
            seen.as_ref().is_some_and(|(listed, _)| {
                listed["environments"].as_array().is_some_and(|rows| {
                    rows.iter()
                        .any(|row| row["name"] == "box" && row["state"] == "ready")
                })
            })
        });
        seen.expect("listed")
    };
    let ready = listed["environments"]
        .as_array()
        .expect("rows")
        .iter()
        .find(|row| row["name"] == "box")
        .expect("row")
        .clone();
    assert!(
        ready["offers"]
            .as_array()
            .expect("offers")
            .iter()
            .any(|offer| offer == "terminal"),
        "{ready}"
    );
    let mut told = Err(String::new());
    waits_for("the agent running through the node", || {
        told = open(&host, &work);
        told.is_ok()
    });
    let told = told.expect("answered");
    assert!(told.starts_with("pid: "), "{told}");
    host.stop();
}

/// The text of the `terminal/output` notices among `messages`.
fn output_of(messages: &[Value]) -> String {
    let mut text = String::new();
    for message in messages {
        if message["method"] == "terminal/output"
            && let Some(data) = message["params"]["data"].as_str()
        {
            text.push_str(&String::from_utf8_lossy(
                &data_encoding::BASE64
                    .decode(data.as_bytes())
                    .expect("base64"),
            ));
        }
    }
    text
}

/// The output a terminal pushed, until `wanted` is in it; `before` is what `ask` kept while it waited for an answer.
fn output_until(link: &canoa_host::Link, before: &[Value], wanted: &str) -> String {
    let until = Instant::now() + Duration::from_secs(30);
    let mut seen = output_of(before);
    while Instant::now() < until && !seen.contains(wanted) {
        let Ok(message) = next(link) else { break };
        seen.push_str(&output_of(&[message]));
    }
    seen
}

#[test]
#[ignore = "needs CANOA_TEST_BOHIO, a `bohio` program"]
fn a_terminal_opens_in_the_node_and_what_is_typed_runs_there() {
    let scratch = Scratch::new();
    let node = Node::start(&scratch.0);
    let work = scratch.0.join("work");
    std::fs::create_dir_all(&work).expect("a folder");
    let host = Hosted::start_in_setup(scratch, |dir| config(dir, &node), &[]);
    let control = host.local.open("@control").expect("a link");

    // The first request makes the host's key; the node lists it and the operator approves it.
    let _ = ask(&control, 1, "terminal/open", json!({"environment": "box"}));
    waits_for("the node listing the host's key", || {
        !node.waiting().is_empty()
    });
    node.approve(
        &node.waiting()[0],
        "info,fs.read,fs.write,exec,shell",
        &work,
    );

    let mut opened = None;
    waits_for("a terminal in the node", || {
        opened = ask(&control, 2, "terminal/open", json!({"environment": "box"})).ok();
        opened.is_some()
    });
    let (opened, pushed) = opened.expect("opened");
    assert_eq!(opened["environment"], "box", "{opened}");
    let id = opened["id"].as_u64().expect("an id");
    let typed = data_encoding::BASE64.encode(b"echo typed-in-the-node\r\n");
    let (_, more) = ask(
        &control,
        3,
        "terminal/write",
        json!({"id": id, "data": typed}),
    )
    .expect("typed");
    let mut seen = pushed;
    seen.extend(more);
    let output = output_until(&control, &seen, "typed-in-the-node");
    assert!(output.contains("typed-in-the-node"), "{output}");
    ask(&control, 4, "terminal/close", json!({"id": id})).expect("closed");
    host.stop();
}
