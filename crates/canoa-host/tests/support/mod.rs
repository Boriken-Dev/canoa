//! The real host binary, run on a configuration in a directory of its own, and a client that dials it, proves a key and
//! speaks ACP inside the sealed session, as Canoa's chat does.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    dead_code,
    reason = "test support names what it uses from std, and not every test uses all of it"
)]

use std::collections::BTreeMap;
use std::io::{BufRead as _, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime};

use cabuya::auth::{self, Identity, Method, Proof, Sealed, Trust};
use coqui_peer_webcrypto::{PeerId, TrustStore};
use coqui_transport::Channel;
use coqui_transport_web::Dialer as _;
use coqui_transport_web::websocket::{self, Frames};
use coqui_transport_web::{Kind, Limits};
use serde_json::{Value, json};

/// How long the host or a link may take to answer: every wait is on an event, and this only ends one that never comes. One
/// answer can stand behind several programs, each of which takes tens of seconds to start on a machine running a whole suite
/// at once.
pub const WAIT: Duration = Duration::from_secs(300);
const MAX: usize = 16 * 1024 * 1024;

/// The default limits with one message size.
pub fn max_message(bytes: usize) -> Limits {
    let mut limits = Limits::default();
    limits.max_message = bytes;
    limits
}

/// The proof method a run of these tests uses: `CANOA_TEST_METHOD`, `noise` or `webcrypto`, else the default method. The
/// suite runs once per method.
pub fn method() -> Method {
    std::env::var("CANOA_TEST_METHOD")
        .ok()
        .filter(|name| !name.is_empty())
        .map_or(Method::DEFAULT, |name| {
            name.parse()
                .expect("CANOA_TEST_METHOD is noise or webcrypto")
        })
}

/// A new client key of this run's method.
pub fn key() -> Identity {
    Identity::generate(method()).expect("a key")
}

/// The same file the crate's unit tests use to keep a test process out of the person's folders.
#[path = "../../src/test_isolation.rs"]
pub mod isolation;

/// The process's environment made the test's own (`test_isolation`, the same file the crate's unit tests use): the folders of
/// Claude, Codex, Pi, Grok, the user's home and its data folders are fresh ones, no key that signs an agent in is set, and every
/// credential a host stores is kept in its memory (`CANOA_CREDENTIAL_STORE`) and out of the operating system's store. The hosts
/// a test starts inherit it, and one it runs in its own process reads it. Done once, before the first host or directory of the
/// run; a test that needs a login sets its variable after this.
pub fn memory_credentials() {
    isolation::ensure();
}

pub fn host_binary() -> &'static str {
    memory_credentials();
    env!("CARGO_BIN_EXE_canoa")
}

/// The host program as a command whose agents' login folders (`CLAUDE_CONFIG_DIR`, `CODEX_HOME`, `PI_CODING_AGENT_DIR`,
/// `GROK_HOME`, `HOME`, `USERPROFILE`) are an empty folder of this test run's own, so a test never reads the person's login; a
/// test that needs a login sets the variable after this.
pub fn host_command() -> Command {
    let logins = std::env::temp_dir().join(format!("ct-logins-{}", std::process::id()));
    let mut command = Command::new(host_binary());
    for name in [
        "CLAUDE_CONFIG_DIR",
        "CODEX_HOME",
        "PI_CODING_AGENT_DIR",
        "GROK_HOME",
        "HOME",
        "USERPROFILE",
    ] {
        let folder = logins.join(name);
        std::fs::create_dir_all(&folder).expect("a folder for logins");
        command.env(name, folder);
    }
    // A test run by an agent's program is not one itself.
    command.env_remove(canoa::brand::AGENT_STARTED);
    command
}

/// A fixture `cargo test` built into `target/<profile>/examples`.
pub fn example(name: &str, library: bool) -> PathBuf {
    let tests = std::env::current_exe().expect("the test knows where it is");
    let profile = tests
        .ancestors()
        .skip(1)
        .find(|dir| dir.join("examples").is_dir())
        .expect("a test binary is under target/<profile>");
    let file = if library {
        format!(
            "{}{name}{}",
            std::env::consts::DLL_PREFIX,
            std::env::consts::DLL_SUFFIX
        )
    } else {
        format!("{name}{}", std::env::consts::EXE_SUFFIX)
    };
    let path = profile.join("examples").join(file);
    assert!(path.exists(), "{} is built by `cargo test`", path.display());
    path
}

/// A TOML string for `text`.
pub fn quoted(text: &str) -> String {
    serde_json::to_string(text).expect("JSON")
}

/// The canoa.cfg block of an Antigravity entry that reads its login from a folder of the test's own and never from the operating
/// system's keyring: a test that lists the accounts of the bundled harnesses asks Antigravity's provider whether it is signed in, and
/// a keyring is the person's, so it is never looked at, not even for whether an entry is there. `program` is any file. The folder
/// is `dir/agy-home`.
pub fn antigravity_entry(dir: &Path, program: &Path) -> String {
    let home = dir.join("agy-home");
    std::fs::create_dir_all(home.join(".gemini")).expect("an Antigravity home");
    format!(
        "\n[host.agents.Antigravity]\nharness = \"antigravity\"\nexecutable = {}\naccount_settings = {{ home = {}, keyring = false }}\n",
        quoted(&program.to_string_lossy()),
        quoted(&home.to_string_lossy())
    )
}

/// Puts the stored login of Antigravity in the folder `antigravity_entry` reads: a token that never expires, of no account.
pub fn antigravity_login(dir: &Path) {
    let gemini = dir.join("agy-home").join(".gemini");
    std::fs::create_dir_all(&gemini).expect("an Antigravity home");
    std::fs::write(
        gemini.join("jetski-standalone-oauth-token"),
        r#"{"token":{"access_token":"fixture","token_type":"Bearer","refresh_token":"fixture","expiry":"0001-01-01T00:00:00Z"},"auth_method":"consumer","id_token_email":"a@example.test","project_id":"fixture-project","user_tier":"free-tier","tier_display_name":"Free"}"#,
    )
    .expect("a stored login");
}

/// A directory of the test's own, removed afterwards.
pub struct Scratch(pub PathBuf);

impl Scratch {
    pub fn new() -> Self {
        memory_credentials();
        static NEXT: AtomicU64 = AtomicU64::new(0);
        // A unix socket path holds about 100 bytes and tests put `run/entries/<name>.sock` under this folder, so its name stays short.
        let stamp = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |since| since.as_micros());
        let dir = std::env::temp_dir().join(format!(
            "ct{}-{stamp:x}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&dir).expect("a scratch directory");
        Self(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// `canoa serve` on a configuration, with a home of its own.
pub struct Host {
    child: Child,
    stdin: Option<ChildStdin>,
    pub urls: BTreeMap<String, String>,
    /// Each entry's whole line, by name.
    pub served: BTreeMap<String, Value>,
    pub peer: PeerId,
    pub scratch: Scratch,
    lines: mpsc::Receiver<String>,
}

impl Host {
    /// Writes `config` as canoa.cfg and serves it, waiting for one line per entry.
    pub fn start(config: &str, entries: usize) -> Self {
        Self::start_with(config, entries, &[], &[])
    }

    /// As [`Host::start`], with more arguments to `serve` and more environment, and its input kept open for
    /// [`Host::close_input`].
    pub fn start_with(config: &str, entries: usize, args: &[&str], env: &[(&str, &str)]) -> Self {
        let env: Vec<(&str, std::ffi::OsString)> = env
            .iter()
            .map(|(name, value)| (*name, std::ffi::OsString::from(value)))
            .collect();
        Self::launch(
            Scratch::new(),
            Some(config),
            entries,
            args,
            &env,
            Stdio::inherit(),
        )
    }

    /// As [`Host::start_in`], with the host's log written to `host.log` in `scratch` rather than the test's own.
    pub fn start_logged(
        scratch: Scratch,
        config: &str,
        entries: usize,
        env: &[(&str, std::ffi::OsString)],
    ) -> (Self, PathBuf) {
        let log = scratch.0.join("host.log");
        let file = std::fs::File::create(&log).expect("a log file");
        (
            Self::launch(scratch, Some(config), entries, &[], env, Stdio::from(file)),
            log,
        )
    }

    /// As [`Host::start_logged`], with more arguments to `serve`.
    pub fn start_logged_with(
        scratch: Scratch,
        config: &str,
        entries: usize,
        args: &[&str],
    ) -> (Self, PathBuf) {
        let log = scratch.0.join("host.log");
        let file = std::fs::File::create(&log).expect("a log file");
        (
            Self::launch(scratch, Some(config), entries, args, &[], Stdio::from(file)),
            log,
        )
    }

    /// As [`Host::start`], in `scratch`, with `env` added to the host's environment.
    pub fn start_in(
        scratch: Scratch,
        config: &str,
        entries: usize,
        env: &[(&str, std::ffi::OsString)],
    ) -> Self {
        Self::launch(scratch, Some(config), entries, &[], env, Stdio::inherit())
    }

    /// As [`Host::start_in`], with more arguments to `serve`.
    pub fn start_in_with(
        scratch: Scratch,
        config: &str,
        entries: usize,
        args: &[&str],
        env: &[(&str, std::ffi::OsString)],
    ) -> Self {
        Self::launch(scratch, Some(config), entries, args, env, Stdio::inherit())
    }

    /// As [`Host::start_in_with`], with no canoa.cfg written and none named: the files the host looks for itself are
    /// whatever `env` points them at.
    pub fn start_unconfigured(
        scratch: Scratch,
        entries: usize,
        args: &[&str],
        env: &[(&str, std::ffi::OsString)],
    ) -> Self {
        Self::launch(scratch, None, entries, args, env, Stdio::inherit())
    }

    /// As [`Host::start_in`], naming no method: the host proves by the one `scratch`'s home records.
    pub fn start_by_recorded_method(scratch: Scratch, config: &str, entries: usize) -> Self {
        let recorded = canoa_host::Home::at(scratch.0.join("home"))
            .recorded()
            .expect("the method file is read")
            .expect("the home records a method");
        Self::launch_by(
            None,
            recorded,
            scratch,
            Some(config),
            entries,
            &[],
            &[],
            Stdio::inherit(),
        )
    }

    fn launch(
        scratch: Scratch,
        config: Option<&str>,
        entries: usize,
        args: &[&str],
        env: &[(&str, std::ffi::OsString)],
        stderr: Stdio,
    ) -> Self {
        Self::launch_by(
            Some(method()),
            method(),
            scratch,
            config,
            entries,
            args,
            env,
            stderr,
        )
    }

    /// `named` is what `--method` says, and `proves` the method the host is to say it proves by.
    #[allow(clippy::too_many_arguments, reason = "one start, each part its own")]
    fn launch_by(
        named: Option<Method>,
        proves: Method,
        scratch: Scratch,
        config: Option<&str>,
        entries: usize,
        args: &[&str],
        env: &[(&str, std::ffi::OsString)],
        stderr: Stdio,
    ) -> Self {
        let mut command = Command::new(host_binary());
        command.arg("serve");
        if let Some(config) = config {
            let path = scratch.0.join("canoa.cfg");
            // Agent processes kept started ahead are on by default; a test that does not ask for them has the processes it counts
            // and the ends it waits for to itself.
            let config = if config.contains("[host.warm]") {
                config.to_owned()
            } else {
                format!("{config}\n[host.warm]\nahead = 0\n")
            };
            std::fs::write(&path, config).expect("canoa.cfg is written");
            command.arg("--config").arg(&path);
        }
        // The variables that say who a session is come from the host, never from the shell that runs the tests.
        for name in std::env::vars_os().filter_map(|(name, _)| name.into_string().ok()) {
            let upper = name.to_ascii_uppercase();
            if upper == "AGENT"
                || upper.starts_with("AGENTS_")
                || upper.starts_with("AOS_")
                || upper.ends_with("_OVERLAY_ROOT")
                || upper.ends_with("_OVERLAY_STATE")
            {
                command.env_remove(&name);
            }
        }
        // A key in the shell that runs the tests signs an agent in, so none reaches a host unless the test sets it.
        for name in [
            "ANTHROPIC_API_KEY",
            "CLAUDE_CODE_OAUTH_TOKEN",
            "ANTHROPIC_AUTH_TOKEN",
            "CODEX_API_KEY",
            "OPENAI_API_KEY",
        ] {
            command.env_remove(name);
        }
        // Where each agent keeps its login is the test's own folder, so no test reads the person's: a default home is the person's.
        for name in [
            "CLAUDE_CONFIG_DIR",
            "CODEX_HOME",
            "PI_CODING_AGENT_DIR",
            "GROK_HOME",
            "XDG_DATA_HOME",
            "HOME",
            "USERPROFILE",
        ] {
            if !env.iter().any(|(set, _)| *set == name) {
                let home = scratch.0.join("logins").join(name);
                // A host refuses a session on an agent nobody is signed in to, so the default folder holds a login: a file of no
                // content that matters, in the test's own folder.
                if let Some(file) = match name {
                    "CLAUDE_CONFIG_DIR" => Some(".credentials.json"),
                    "CODEX_HOME" | "PI_CODING_AGENT_DIR" | "GROK_HOME" => Some("auth.json"),
                    "XDG_DATA_HOME" => Some("opencode/auth.json"),
                    _ => None,
                } {
                    let file = home.join(file);
                    std::fs::create_dir_all(file.parent().expect("a folder"))
                        .expect("an agent home");
                    std::fs::write(file, "{\"fixture\":true}").expect("a login");
                }
                command.env(name, home);
            }
        }
        let mut child = command
            .args(args)
            .args(
                named
                    .into_iter()
                    .flat_map(|named| ["--method", named.name()]),
            )
            .envs(env.iter().map(|(name, value)| (name, value)))
            .env("AGENTIC_PEER_HOME", scratch.0.join("home"))
            .env("CANOA_LOG", "debug")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(stderr)
            .spawn()
            .expect("the host starts");
        let stdin = child.stdin.take();
        let stdout = child.stdout.take().expect("its output");
        let (lines, received) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { return };
                if lines.send(line).is_err() {
                    return;
                }
            }
        });
        let mut urls = BTreeMap::new();
        let mut served = BTreeMap::new();
        let mut peer = None;
        for _ in 0..entries {
            let line = received
                .recv_timeout(WAIT)
                .expect("the host says where each entry listens");
            let value: Value = serde_json::from_str(&line).expect("one JSON object per line");
            assert_eq!(value["method"], proves.name(), "the method it proves by");
            served.insert(
                value["name"].as_str().expect("a name").to_owned(),
                value.clone(),
            );
            urls.insert(
                value["name"].as_str().expect("a name").to_owned(),
                value["url"].as_str().expect("a url").to_owned(),
            );
            peer = Some(
                value["peer"]
                    .as_str()
                    .expect("a peer")
                    .parse()
                    .expect("a peer id"),
            );
        }
        Self {
            child,
            stdin,
            urls,
            served,
            peer: peer.expect("at least one entry"),
            scratch,
            lines: received,
        }
    }

    /// Ends the host process at once, as a crash would.
    pub fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    /// Closes the host's standard input, as its parent ending does.
    pub fn close_input(&mut self) {
        drop(self.stdin.take());
    }

    /// The host's exit status, once it has ended within `wait`.
    pub fn ended_within(&mut self, wait: Duration) -> Option<std::process::ExitStatus> {
        let until = Instant::now() + wait;
        loop {
            if let Some(status) = self.child.try_wait().expect("the host's status") {
                return Some(status);
            }
            if Instant::now() >= until {
                return None;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// The next line the host prints after its entries'.
    pub fn next_line(&self) -> String {
        self.lines
            .recv_timeout(WAIT)
            .expect("the host prints another line")
    }

    pub fn url(&self, entry: &str) -> &str {
        &self.urls[entry]
    }

    pub fn home(&self) -> PathBuf {
        self.scratch.0.join("home")
    }

    /// Another `canoa` command on this host's home.
    pub fn command(&self, args: &[&str]) -> Output {
        let named = ["--method", method().name()];
        let takes_method = matches!(args.first(), Some(&"id" | &"pair"));
        Command::new(host_binary())
            .args(args)
            .args(if takes_method { &named[..] } else { &[] })
            .env("AGENTIC_PEER_HOME", self.home())
            .output()
            .expect("the command runs")
    }

    /// Pairs `identity` as `canoa accept` would, without the round of being turned away first.
    pub fn pair(&self, identity: &Identity) {
        let store = TrustStore::open(&self.home().join("peers")).expect("the trust store opens");
        store
            .accept_key(&identity.key_material())
            .expect("the key is accepted");
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The host's log once it holds every one of `expected`, or as it is after [`WAIT`]: what a provider printed reaches it
/// from a thread of the host's own, a moment after the turn.
pub fn log_holding(log: &Path, expected: &[&str]) -> String {
    let until = Instant::now() + WAIT;
    loop {
        let written = std::fs::read_to_string(log).unwrap_or_default();
        if Instant::now() >= until || expected.iter().all(|text| written.contains(text)) {
            return written;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// The log line holding `text`, which carries its level.
pub fn line_saying<'a>(log: &'a str, text: &str) -> &'a str {
    log.lines()
        .find(|line| line.contains(text))
        .unwrap_or_else(|| panic!("the log says {text}: {log}"))
}

/// An ACP conversation inside a sealed session.
pub struct Rpc<'a, C: Channel> {
    channel: &'a Sealed<'a, C>,
    next: std::cell::Cell<u64>,
    pub updates: std::cell::RefCell<Vec<Value>>,
}

impl<C: Channel> Rpc<'_, C> {
    pub fn send(&self, message: &Value) -> Result<(), String> {
        self.channel
            .send(message.to_string().as_bytes())
            .map_err(|failure| failure.to_string())
    }

    /// The next message, or why there is none.
    pub fn next_message(&self, wait: Duration) -> Result<Value, String> {
        let until = Instant::now() + wait;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err("nothing arrived in time".to_owned());
            }
            match self.channel.receive(Some(left)) {
                Ok(Some(message)) => {
                    return serde_json::from_slice(&message).map_err(|error| error.to_string());
                }
                Ok(None) => return Err("the host closed the link".to_owned()),
                Err(coqui_transport::Failure::Timeout) => {}
                Err(failure) => return Err(failure.to_string()),
            }
        }
    }

    /// Sends a request and waits for its answer: `Ok(result)` or `Err(error)`, keeping notifications.
    pub fn request(&self, method: &str, params: Value) -> Result<Value, Value> {
        let id = self.next.get();
        self.next.set(id + 1);
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))
            .map_err(Value::String)?;
        loop {
            let message = self.next_message(WAIT).map_err(Value::String)?;
            if message.get("method").is_some() {
                self.updates.borrow_mut().push(message);
                continue;
            }
            if message["id"] == id {
                return match message.get("error") {
                    Some(error) => Err(error.clone()),
                    None => Ok(message["result"].clone()),
                };
            }
        }
    }

    pub fn initialize(&self) -> Result<Value, Value> {
        self.request(
            "initialize",
            json!({"protocolVersion": 1, "clientCapabilities": {}}),
        )
    }

    /// The text the agent sent during one prompt.
    pub fn prompt(&self, session: &str, text: &str) -> Result<String, Value> {
        self.updates.borrow_mut().clear();
        let answer = self.request(
            "session/prompt",
            json!({"sessionId": session, "prompt": [{"type": "text", "text": text}]}),
        )?;
        assert_eq!(answer["stopReason"], "end_turn", "{answer}");
        Ok(self
            .updates
            .borrow()
            .iter()
            .filter(|update| update["method"] == "session/update")
            .filter(|update| update["params"]["update"]["sessionUpdate"] == "agent_message_chunk")
            .filter_map(|update| update["params"]["update"]["content"]["text"].as_str())
            .collect())
    }
}

/// Dials `url`, proves `identity` to a host pinned as `host`, and runs `body` in the sealed session.
pub fn with_link<R>(
    url: &str,
    identity: &Identity,
    host: PeerId,
    body: impl FnOnce(&Rpc<'_, websocket::Channel>) -> R,
) -> Result<R, String> {
    let url = url::Url::parse(url).map_err(|error| error.to_string())?;
    let channel = websocket::Dialer::builder()
        .frames(Frames::Binary)
        .limits(max_message(identity.method().record_length(MAX)))
        .build()
        .expect("a dialer")
        .dial(Kind::WebSocket, &url, WAIT)
        .map_err(|failure| failure.to_string())?;
    let proof = Proof::builder(identity.clone())
        .responders(Trust::pinned([host]))
        .build()
        .map_err(|error| error.to_string())?;
    let established = auth::prove_out(&proof, &channel, WAIT, identity.method().record_length(MAX))
        .map_err(|error| error.to_string())?;
    let sealed = Sealed::new(&channel, established.session);
    let rpc = Rpc {
        channel: &sealed,
        next: std::cell::Cell::new(0),
        updates: std::cell::RefCell::new(Vec::new()),
    };
    let result = body(&rpc);
    sealed.close();
    channel.close();
    Ok(result)
}

/// As [`with_link`] for an entry on a pipe or Unix socket, `listen` being the text `serve` printed (`pipe:NAME` or `unix:PATH`).
pub fn with_pipe_link<R>(
    listen: &str,
    identity: &Identity,
    host: PeerId,
    body: impl FnOnce(&Rpc<'_, canoa_host::pipe::PipeChannel>) -> R,
) -> Result<R, String> {
    let name: canoa_host::pipe::PipeName = listen
        .parse()
        .map_err(|error: canoa_host::pipe::Error| error.to_string())?;
    let channel =
        canoa_host::pipe::PipeChannel::connect(&name, identity.method().record_length(MAX))
            .map_err(|error| error.to_string())?;
    let proof = Proof::builder(identity.clone())
        .responders(Trust::pinned([host]))
        .build()
        .map_err(|error| error.to_string())?;
    let established = auth::prove_out(&proof, &channel, WAIT, identity.method().record_length(MAX))
        .map_err(|error| error.to_string())?;
    let sealed = Sealed::new(&channel, established.session);
    let rpc = Rpc {
        channel: &sealed,
        next: std::cell::Cell::new(0),
        updates: std::cell::RefCell::new(Vec::new()),
    };
    let result = body(&rpc);
    sealed.close();
    channel.close();
    Ok(result)
}
/// Whether a process `pid` is running, asked of the system's own tools.
pub fn running(pid: u32) -> bool {
    if cfg!(windows) {
        let listed = Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"])
            .output()
            .expect("tasklist runs");
        String::from_utf8_lossy(&listed.stdout).contains(&format!("\"{pid}\""))
    } else {
        Command::new("kill")
            .args(["-0", &pid.to_string()])
            .stderr(Stdio::null())
            .status()
            .expect("kill runs")
            .success()
    }
}

/// A directory to work in, absolute, as ACP wants.
pub fn cwd(scratch: &Scratch) -> String {
    let dir = scratch.0.join("work");
    std::fs::create_dir_all(&dir).expect("a working directory");
    dir.to_string_lossy().into_owned()
}

/// `path`, a drive path, as the same place named through this machine's administrative share (`\\localhost\C$\...`), which
/// is how a test reaches a share with nothing on the network.
///
/// # Panics
///
/// `path` is not a drive path, or the share does not answer.
#[cfg(windows)]
pub fn on_share(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    let (drive, rest) = text.split_at(2);
    assert!(drive.ends_with(':'), "{text} is not a drive path");
    let shared = PathBuf::from(format!(r"\\localhost\{}${rest}", &drive[..1]));
    assert!(
        shared.is_dir(),
        "{} does not answer: this test needs the administrative share",
        shared.display()
    );
    shared
}

/// A directory named `work` in `scratch`, as a path on this machine's administrative share.
#[cfg(windows)]
pub fn shared_cwd(scratch: &Scratch) -> String {
    let dir = scratch.0.join("work");
    std::fs::create_dir_all(&dir).expect("a working directory");
    on_share(&dir).to_string_lossy().into_owned()
}

/// As [`with_link`] for a connection the caller made: any channel, framed however its transport frames, which this proves over.
pub fn with_channel<C: Channel, R>(
    channel: C,
    identity: &Identity,
    host: PeerId,
    body: impl FnOnce(&Rpc<'_, C>) -> R,
) -> Result<R, String> {
    let proof = Proof::builder(identity.clone())
        .responders(Trust::pinned([host]))
        .build()
        .map_err(|error| error.to_string())?;
    let established = auth::prove_out(&proof, &channel, WAIT, identity.method().record_length(MAX))
        .map_err(|error| error.to_string())?;
    let sealed = Sealed::new(&channel, established.session);
    let rpc = Rpc {
        channel: &sealed,
        next: std::cell::Cell::new(0),
        updates: std::cell::RefCell::new(Vec::new()),
    };
    let result = body(&rpc);
    sealed.close();
    channel.close();
    Ok(result)
}

/// As [`with_link`] to a `url` that wants headers with the upgrade, such as the cookie and origin a portal checks.
pub fn with_link_headers<R>(
    url: &str,
    headers: Vec<(String, String)>,
    identity: &Identity,
    host: PeerId,
    body: impl FnOnce(&Rpc<'_, websocket::Channel>) -> R,
) -> Result<R, String> {
    let url = url::Url::parse(url).map_err(|error| error.to_string())?;
    let channel = websocket::Dialer::builder()
        .frames(Frames::Binary)
        .headers(headers)
        .limits(max_message(method().record_length(MAX)))
        .build()
        .expect("a dialer")
        .dial(Kind::WebSocket, &url, WAIT)
        .map_err(|failure| failure.to_string())?;
    let proof = Proof::builder(identity.clone())
        .responders(Trust::pinned([host]))
        .build()
        .map_err(|error| error.to_string())?;
    let established = auth::prove_out(&proof, &channel, WAIT, method().record_length(MAX))
        .map_err(|error| error.to_string())?;
    let sealed = Sealed::new(&channel, established.session);
    let rpc = Rpc {
        channel: &sealed,
        next: std::cell::Cell::new(0),
        updates: std::cell::RefCell::new(Vec::new()),
    };
    let result = body(&rpc);
    sealed.close();
    channel.close();
    Ok(result)
}
