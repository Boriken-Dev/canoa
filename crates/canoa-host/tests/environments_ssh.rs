//! A machine reached over the secure shell as an environment of the real host, against a private OpenSSH server on loopback: the
//! program is the `sshd` that `CANOA_TEST_SSH` names, with a host key, a client key, a configuration and a log in a folder of the
//! test's own, so it never reads a person's keys or `known_hosts`. The environment is added through `environments/set`, the host
//! is started again as `environments/set` says, and the scripted agent then runs in it, a shell opens in it and the agent's file
//! calls are answered over SFTP. A host key that is not the server's leaves the environment down.
#![cfg(unix)]
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

mod linked;
mod support;

use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use linked::{Hosted, ask, entry, said, terminal_until};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};
use support::Scratch;

const META: &str = "dev.boriken.canoa/environments";

/// The `sshd` the tests serve with.
fn program() -> String {
    let program = std::env::var("CANOA_TEST_SSH").unwrap_or_default();
    assert!(!program.is_empty(), "CANOA_TEST_SSH names no sshd program");
    program
}

/// An `sshd` on loopback that is killed when dropped: its host key, a client key it accepts, a log and a port, all in `dir`.
struct Server {
    child: Child,
    dir: PathBuf,
    port: u16,
    user: String,
    /// The pin of its host key, as the environment's settings name it.
    pin: String,
}

fn run(program: &str, args: &[&str]) -> String {
    let output = Command::new(program).args(args).output().expect("runs");
    assert!(
        output.status.success(),
        "{program} {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

impl Server {
    fn start(parent: &Path) -> Self {
        let dir = parent.join("sshd");
        std::fs::create_dir_all(&dir).expect("a folder");
        let key = |name: &str| dir.join(name).to_string_lossy().into_owned();
        for name in ["client_key", "host_key"] {
            run(
                "ssh-keygen",
                &["-q", "-t", "ed25519", "-N", "", "-f", &key(name)],
            );
        }
        std::fs::copy(dir.join("client_key.pub"), dir.join("authorized_keys")).expect("copied");
        let user = run("id", &["-un"]);
        let port = TcpListener::bind(("127.0.0.1", 0))
            .expect("a free port")
            .local_addr()
            .expect("an address")
            .port();
        std::fs::write(
            dir.join("sshd_config"),
            format!(
                "Port {port}\nListenAddress 127.0.0.1\nHostKey {}\nAuthorizedKeysFile {}\nPidFile {}\nUsePAM no\n\
                 PasswordAuthentication no\nKbdInteractiveAuthentication no\nPubkeyAuthentication yes\nStrictModes no\n\
                 Subsystem sftp internal-sftp\nLogLevel INFO\n",
                key("host_key"),
                key("authorized_keys"),
                key("pid"),
            ),
        )
        .expect("a configuration");
        let child = Command::new(program())
            .args(["-D", "-f", &key("sshd_config"), "-E", &key("log")])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("the server starts");
        let mut server = Self {
            child,
            dir: dir.clone(),
            port,
            user,
            pin: String::new(),
        };
        let until = Instant::now() + Duration::from_secs(30);
        while TcpStream::connect(("127.0.0.1", port)).is_err() {
            assert!(
                server.child.try_wait().expect("asked").is_none(),
                "the server ended: {}",
                std::fs::read_to_string(dir.join("log")).unwrap_or_default()
            );
            assert!(Instant::now() < until, "the server did not listen");
            std::thread::sleep(Duration::from_millis(100));
        }
        let public = std::fs::read_to_string(dir.join("host_key.pub")).expect("a public key");
        let blob = data_encoding::BASE64
            .decode(public.split_whitespace().nth(1).expect("a key").as_bytes())
            .expect("base64");
        server.pin = format!(
            "sha256:{}",
            data_encoding::HEXLOWER.encode(&Sha256::digest(blob))
        );
        server
    }

    /// The settings of an environment that reaches this server, trusting `pin`.
    fn settings(&self, pin: &str) -> Value {
        json!({
            "host": "127.0.0.1",
            "port": self.port,
            "user": self.user,
            "identity": self.dir.join("client_key").to_string_lossy(),
            "agent": false,
            "host_key": pin,
            "reconnect_after": "0s",
        })
    }

    /// What the server logged.
    fn log(&self) -> String {
        std::fs::read_to_string(self.dir.join("log")).unwrap_or_default()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn row_named(listed: &Value, name: &str) -> Value {
    listed["environments"]
        .as_array()
        .expect("rows")
        .iter()
        .find(|row| row["name"] == name)
        .cloned()
        .unwrap_or_else(|| panic!("no row {name} in {listed}"))
}

/// A session of the entry `name` that asks `meta` of environments; its id.
fn session(link: &canoa_host::Link, meta: &Value, work: &Path) -> String {
    let mut params = json!({"protocolVersion": 1, "clientCapabilities": {}});
    if !meta.is_null() {
        params["_meta"] = json!({ META: meta });
    }
    ask(link, 1, "initialize", params).expect("initialized");
    let (made, _) = ask(
        link,
        2,
        "session/new",
        json!({"cwd": work.to_string_lossy(), "mcpServers": []}),
    )
    .expect("a session");
    made["sessionId"].as_str().expect("an id").to_owned()
}

fn say(link: &canoa_host::Link, id: u64, session: &str, text: &str) -> String {
    let (_, updates) = ask(
        link,
        id,
        "session/prompt",
        json!({"sessionId": session, "prompt": [{"type": "text", "text": text}]}),
    )
    .expect("the turn is answered");
    said(&updates)
}

#[test]
#[ignore = "needs an OpenSSH server: CANOA_TEST_SSH=<path of an sshd>, and ssh-keygen on PATH"]
fn a_machine_over_the_secure_shell_is_added_runs_the_agent_opens_a_shell_serves_files_and_refuses_another_host_key()
 {
    let scratch = Scratch::new();
    let server = Server::start(&scratch.0);
    let work = scratch.0.join("work");
    std::fs::create_dir_all(&work).expect("a folder");
    std::fs::write(work.join("a.txt"), "one\ntwo\n").expect("a file");

    // The environments are added through the host, which judges them with their provider first.
    let host = Hosted::start(&entry("plain", "args = [\"--scripted\"]"));
    let control = host.local.open("@control").expect("a link");
    let (offered, _) = ask(&control, 1, "environments/offers", json!({})).expect("offered");
    assert!(
        offered["offers"]
            .as_array()
            .expect("offers")
            .iter()
            .any(|offer| offer["kind"] == "ssh"),
        "{offered}"
    );
    let refused = ask(
        &control,
        2,
        "environments/set",
        json!({"name": "box", "kind": "ssh", "settings": {"host": "-oProxyCommand=x", "user": "someone"}}),
    );
    assert!(
        refused.is_err(),
        "a host the secure shell would read as an option: {refused:?}"
    );
    for (id, name, pin) in [
        (3, "box", server.pin.clone()),
        (4, "stranger", format!("sha256:{}", "0".repeat(64))),
    ] {
        let (made, _) = ask(
            &control,
            id,
            "environments/set",
            json!({"name": name, "kind": "ssh", "settings": server.settings(&pin)}),
        )
        .expect("made");
        assert_eq!(made["restart"], true, "{made}");
    }
    host.stop();

    // The host reads its environments when it starts: the table `environments/set` wrote, and an entry of the scripted agent that
    // runs in the machine.
    let Hosted { scratch, ended, .. } = host;
    let _ = ended.join();
    let host = Hosted::start_in_setup(
        scratch,
        |dir| {
            let written = std::fs::read_to_string(dir.join("canoa.cfg")).expect("canoa.cfg");
            assert!(written.contains("[host.environments.box]"), "{written}");
            format!(
                "{written}\n{}",
                entry("placed", "args = [\"--scripted\"]\nenvironment = \"box\""),
            )
        },
        &[],
    );
    let control = host.local.open("@control").expect("a link");
    let (listed, _) = ask(&control, 1, "environments/list", json!({})).expect("listed");
    let machine = row_named(&listed, "box");
    assert_eq!(machine["state"], "ready", "{machine}");
    assert_eq!(machine["kind"], "ssh");
    assert_eq!(machine["active"], true, "{machine}");
    assert_eq!(machine["agents"], json!(["placed"]), "{machine}");
    let offers: Vec<&str> = machine["offers"]
        .as_array()
        .expect("offers")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    for wanted in ["exec", "terminal", "fs.read", "fs.write"] {
        assert!(offers.contains(&wanted), "{wanted} in {offers:?}");
    }

    // A host key that is not the server's: the environment is down and says why, and nothing runs in it.
    let stranger = row_named(&listed, "stranger");
    assert_ne!(stranger["state"], "ready", "{stranger}");
    assert!(
        stranger["detail"]
            .as_str()
            .is_some_and(|why| !why.is_empty()),
        "{stranger}"
    );
    let shell = ask(
        &control,
        2,
        "terminal/open",
        json!({"environment": "stranger"}),
    );
    assert!(
        shell.is_err(),
        "a shell opened on a machine whose key is not the pinned one: {shell:?}"
    );

    // The agent runs in the machine: its program is started through the secure shell.
    let link = host.local.open("placed").expect("a link");
    let id = session(&link, &Value::Null, &work);
    assert!(say(&link, 3, &id, "Pid").starts_with("pid: "));
    assert!(
        server.log().contains("Accepted publickey"),
        "the server saw the host sign in: {}",
        server.log()
    );

    // A shell opens in the machine, and what is typed runs there.
    let (opened, pushed) =
        ask(&control, 3, "terminal/open", json!({"environment": "box"})).expect("opened");
    assert_eq!(opened["environment"], "box", "{opened}");
    let terminal = opened["id"].as_u64().expect("an id");
    let typed = data_encoding::BASE64.encode(b"echo typed-over-ssh\r\n");
    let (_, more) = ask(
        &control,
        4,
        "terminal/write",
        json!({"id": terminal, "data": typed}),
    )
    .expect("typed");
    let mut seen = pushed;
    seen.extend(more);
    let output = terminal_until(&control, &seen, "typed-over-ssh");
    assert!(output.contains("typed-over-ssh"), "{output}");
    ask(&control, 5, "terminal/close", json!({"id": terminal})).expect("closed");

    // An agent that runs here has its file calls answered from the machine, over SFTP.
    let here = host.local.open("plain").expect("a link");
    let id = session(&here, &json!({"serve": "box"}), &work);
    assert_eq!(
        say(
            &here,
            3,
            &id,
            &format!("ClientRead {}", work.join("a.txt").display())
        ),
        "one\ntwo\n"
    );
    let out = work.join("out.txt");
    assert_eq!(
        say(
            &here,
            4,
            &id,
            &format!("ClientWrite {} hello", out.display())
        ),
        "written"
    );
    assert_eq!(
        std::fs::read_to_string(&out).expect("written there"),
        "hello"
    );
    host.stop();
}
