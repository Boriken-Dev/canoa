//! A Bohío node, offered as Canoa's `environment` kind, against a real `bohio serve` on loopback with a test peers file and a
//! client key made for the test, in a private folder: never a person's key, home or node. `CANOA_TEST_BOHIO` names the `bohio`
//! program, built from the revision `agentic-host-bohio` pins (`cargo install --git https://github.com/Boriken-Dev/bohio --rev
//! REV --no-default-features --features cli --locked bohio`).
#![cfg(all(unix, feature = "node"))]
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

mod common;

use std::io::Read;
use std::net::{SocketAddr, TcpStream};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use cabuya::auth::{Identity, Method};
use canoa::environment::{Call, Environment, State, capability};

const DEADLINE: Duration = Duration::from_secs(60);
const ALLOWED: &str = "\"info\", \"fs.read\", \"fs.write\", \"exec\", \"shell\"";

/// A folder only this account may use, removed when it goes out of scope.
struct Private(PathBuf);

impl Private {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("canoa-agentic-host-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("a folder");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).expect("private");
        Self(path)
    }
}

impl Drop for Private {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A child whose output is read on a thread and which is killed when dropped.
struct Proc {
    child: Child,
    stdout: Arc<Mutex<Vec<u8>>>,
    reader: Option<JoinHandle<()>>,
}

impl Proc {
    fn start(program: &str, args: &[&str]) -> Self {
        let mut child = Command::new(program)
            .args(args)
            .env_remove("BOHIO_CONFIG")
            .env("BOHIO_LOG", "warn")
            .env("NO_COLOR", "1")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("the program starts");
        let stdout = Arc::new(Mutex::new(Vec::new()));
        let (mut source, sink) = (child.stdout.take().expect("piped"), Arc::clone(&stdout));
        let reader = thread::spawn(move || {
            let mut buffer = [0_u8; 4096];
            while let Ok(count) = source.read(&mut buffer) {
                if count == 0 {
                    break;
                }
                sink.lock()
                    .expect("a lock")
                    .extend_from_slice(&buffer[..count]);
            }
        });
        Self {
            child,
            stdout,
            reader: Some(reader),
        }
    }

    fn expect_line(&mut self, prefix: &str) -> String {
        let until = Instant::now() + DEADLINE;
        loop {
            let out = String::from_utf8_lossy(&self.stdout.lock().expect("a lock")).into_owned();
            if let Some(rest) = out.lines().find_map(|line| line.strip_prefix(prefix)) {
                return rest.trim().to_owned();
            }
            assert!(
                self.child.try_wait().expect("asked").is_none(),
                "ended before `{prefix}`: {out}"
            );
            assert!(Instant::now() < until, "no `{prefix}` line: {out}");
            thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for Proc {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
    }
}

struct Serving {
    _node: Proc,
    endpoint: String,
    host: String,
}

fn quoted(path: &Path) -> String {
    format!("'{}'", path.display())
}

fn serve(dir: &Path, client: &str, roots: &Path) -> Serving {
    let program =
        std::env::var("CANOA_TEST_BOHIO").expect("CANOA_TEST_BOHIO names the bohio program");
    let config = dir.join("host.cfg");
    std::fs::write(
        &config,
        format!(
            "[service]\nname = \"test-host\"\ndata_dir = {}\n[link]\nrecheck = \"1s\"\n",
            quoted(&dir.join("host-data"))
        ),
    )
    .expect("a configuration");
    let peers = dir.join("peers.cfg");
    std::fs::write(
        &peers,
        format!(
            "[peer.\"{client}\"]\nallow = [{ALLOWED}]\nfs_roots = [{}]\n",
            quoted(roots)
        ),
    )
    .expect("a peers file");
    let mut node = Proc::start(
        &program,
        &[
            "serve",
            "--config",
            &config.to_string_lossy(),
            "--config",
            &peers.to_string_lossy(),
            "--listen",
            "tcp://127.0.0.1:0",
        ],
    );
    let endpoint = node.expect_line("listening ");
    let host = node.expect_line("host ");
    let address: SocketAddr = endpoint
        .strip_prefix("tcp://")
        .expect("a tcp endpoint")
        .parse()
        .expect("an address");
    let until = Instant::now() + DEADLINE;
    while !TcpStream::connect_timeout(&address, Duration::from_secs(2))
        .is_ok_and(|stream| stream.local_addr().ok() != stream.peer_addr().ok())
    {
        assert!(
            Instant::now() < until,
            "the node does not answer on {address}"
        );
        thread::sleep(Duration::from_millis(50));
    }
    Serving {
        _node: node,
        endpoint,
        host,
    }
}

fn client_key(identity: &Path) -> String {
    Identity::open_or_create(identity, Method::DEFAULT)
        .expect("a client key")
        .peer_id()
        .to_string()
}

fn environment(serving: &Serving, identity: &Path, state: Option<&Path>) -> impl Environment {
    let mut settings = serde_json::json!({
        "endpoint": serving.endpoint,
        "server": serving.host,
        "identity": identity.to_string_lossy(),
    });
    if let Some(state) = state {
        settings["state_dir"] = serde_json::json!(state.to_string_lossy());
    }
    common::made(
        canoa_agentic_host::node::LIBRARY,
        canoa_agentic_host::node::library,
        "bohio",
        &settings,
    )
}

#[test]
#[ignore = "needs CANOA_TEST_BOHIO: a bohio program built from the pinned revision"]
fn a_node_is_described_and_its_files_and_programs_work() {
    let dir = Private::new("node");
    let root = dir.0.join("root");
    let (files, state) = (root.join("files"), root.join("state"));
    for each in [&files, &state] {
        std::fs::create_dir_all(each).expect("a folder");
    }
    let identity = dir.0.join("client-identity");
    let serving = serve(&dir.0, &client_key(&identity), &root);
    let env = environment(&serving, &identity, Some(&state));

    let info = env.describe().expect("a description");
    assert_eq!(info.problem(), None);
    assert_eq!(info.state, State::Ready, "{:?}", info.detail);
    assert!(!info.local);
    assert_eq!(info.os, std::env::consts::OS);
    for name in [
        capability::EXEC,
        capability::TERMINAL,
        capability::FS_READ,
        capability::FS_WRITE,
        capability::FS_LIST,
        "stats",
        "which",
    ] {
        assert!(info.offers(name), "offers {name}");
    }
    common::files_work(&env, &files.to_string_lossy());
    let text = common::run_text(&env, "sh", &["-c", "echo from-the-node"]);
    assert!(text.contains("from-the-node"), "{text:?}");
    let which = env
        .call(Call::new("which", r#"{"names": ["sh"]}"#))
        .expect("a node's own capability is reached through call");
    assert!(which.text.contains("sh"), "{}", which.text);
}

#[test]
#[ignore = "needs CANOA_TEST_BOHIO: a bohio program built from the pinned revision"]
fn a_key_the_node_has_not_approved_is_waiting_and_a_closed_port_is_down() {
    let dir = Private::new("node-waiting");
    let root = dir.0.join("root");
    std::fs::create_dir_all(&root).expect("a folder");
    let identity = dir.0.join("client-identity");
    let serving = serve(&dir.0, &client_key(&identity), &root);

    let stranger = dir.0.join("stranger-identity");
    let info = environment(&serving, &stranger, None)
        .describe()
        .expect("a description");
    assert_eq!(info.state, State::Waiting, "{:?}", info.detail);
    assert!(info.detail.is_some());

    let closed = Serving {
        _node: Proc::start("sleep", &["60"]),
        endpoint: "tcp://127.0.0.1:1".to_owned(),
        host: serving.host.clone(),
    };
    let info = environment(&closed, &identity, None)
        .describe()
        .expect("a description");
    assert_eq!(info.state, State::Down, "{:?}", info.detail);
}
