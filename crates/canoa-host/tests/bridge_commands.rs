//! The commands `canoa` runs from the bridge library, as a person types them: `id --identity`, `grant`, `discover`, `dial`,
//! `forward`, `pair --origin` and `--join`, `mcp-config` and `serve --program`. The library's own suite proves what each does;
//! these show that the program reaches it, on its own home, with its flags.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]
#![allow(
    deprecated,
    reason = "rustls deprecates the ring provider from 0.23.48; Canoa stays on it"
)]

mod support;

use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::TcpStream;
use std::path::Path;
use std::process::{Child, Command, Output, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde_json::Value;
use support::{Scratch, WAIT, example, host_command};

fn canoa(home: &Path) -> Command {
    // The program reads no canoa.cfg of the person's who runs the test: it is given an empty one of its own.
    let config = home.join("empty.cfg");
    if !config.exists() {
        std::fs::write(&config, "").expect("an empty canoa.cfg");
    }
    let mut command = host_command();
    command
        .env("AGENTIC_PEER_HOME", home)
        .env("COQUI_ACP_DESCRIPTORS", home.join("descriptors"))
        .env("CANOA_CONFIG", &config);
    command
}

fn run(command: &mut Command) -> Output {
    command.output().expect("canoa runs")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).trim().to_owned()
}

/// A running program whose standard error is read line by line.
struct Running {
    child: Child,
    lines: mpsc::Receiver<String>,
    said: Vec<String>,
}

impl Running {
    fn start(mut command: Command) -> Self {
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("canoa starts");
        let (send, lines) = mpsc::channel();
        for stream in [
            child
                .stderr
                .take()
                .map(|s| Box::new(s) as Box<dyn std::io::Read + Send>),
            child
                .stdout
                .take()
                .map(|s| Box::new(s) as Box<dyn std::io::Read + Send>),
        ]
        .into_iter()
        .flatten()
        {
            let send = send.clone();
            std::thread::spawn(move || {
                for line in BufReader::new(stream).lines().map_while(Result::ok) {
                    if send.send(line).is_err() {
                        return;
                    }
                }
            });
        }
        Self {
            child,
            lines,
            said: Vec::new(),
        }
    }

    /// The first line containing `needle`, within [`WAIT`].
    fn until(&mut self, needle: &str) -> String {
        let end = Instant::now() + WAIT;
        loop {
            if let Some(line) = self.said.iter().find(|line| line.contains(needle)) {
                return line.clone();
            }
            let left = end.saturating_duration_since(Instant::now());
            match self.lines.recv_timeout(left) {
                Ok(line) => self.said.push(line),
                Err(_) => panic!("no line with {needle:?}; saw {:?}", self.said),
            }
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .expect("a port")
        .local_addr()
        .expect("its address")
        .port()
}

#[test]
fn id_with_an_identity_file_makes_the_key_once_and_names_it_after() {
    let scratch = Scratch::new();
    let key = scratch.0.join("agent.key");
    let first = run(canoa(&scratch.0).arg("id").arg("--identity").arg(&key));
    assert!(first.status.success(), "{}", text(&first.stderr));
    let peer = text(&first.stdout);
    assert!(peer.starts_with("sha256:"), "{peer}");
    assert!(key.exists());
    let again = run(canoa(&scratch.0).arg("id").arg("--identity").arg(&key));
    assert!(again.status.success(), "{}", text(&again.stderr));
    assert_eq!(text(&again.stdout), peer);
    // The home's own key is another one.
    let own = run(canoa(&scratch.0).arg("id"));
    assert_ne!(text(&own.stdout), peer);
}

#[test]
fn grant_adds_and_takes_away_a_protocol_in_this_homes_grants() {
    let scratch = Scratch::new();
    let peer = format!("sha256:{}", "ab".repeat(32));
    let given = run(canoa(&scratch.0).args(["grant", &peer, "tcp/1:127.0.0.1:9"]));
    assert!(given.status.success(), "{}", text(&given.stderr));
    let grants =
        std::fs::read_to_string(scratch.0.join("grants.json")).expect("this home's grants");
    assert!(grants.contains("tcp/1:127.0.0.1:9"), "{grants}");
    let taken = run(canoa(&scratch.0).args(["grant", &peer, "tcp/1:127.0.0.1:9", "--revoke"]));
    assert!(taken.status.success(), "{}", text(&taken.stderr));
    let grants = std::fs::read_to_string(scratch.0.join("grants.json")).expect("grants");
    assert!(!grants.contains("tcp/1:127.0.0.1:9"), "{grants}");
    // Being paired gives acp/1, so taking it away would say it worked and change nothing.
    let refused = run(canoa(&scratch.0).args(["grant", &peer, "acp/1", "--revoke"]));
    assert_eq!(refused.status.code(), Some(2), "{}", text(&refused.stderr));
}

/// The descriptor `serve --advertise LABEL` left in this home, which is what a search on this machine reads.
fn advertised(home: &Path, label: &str) -> Value {
    std::fs::read_dir(home.join("descriptors"))
        .expect("a descriptor folder")
        .flatten()
        .filter_map(|entry| std::fs::read_to_string(entry.path()).ok())
        .filter_map(|text| serde_json::from_str::<Value>(&text).ok())
        .find(|descriptor| descriptor["label"] == label)
        .unwrap_or_else(|| panic!("no descriptor of {label:?}"))
}

#[test]
fn serve_program_advertises_itself_and_dial_keeps_its_agent() {
    let scratch = Scratch::new();
    let agent = example("stdio_agent", false);
    let key = scratch.0.join("agent.key");
    let server_key = scratch.0.join("server.key");
    let client = text(&run(canoa(&scratch.0).arg("id").arg("--identity").arg(&key)).stdout);
    let port = free_port();
    let mut command = canoa(&scratch.0);
    command
        .args(["serve", "--program", "--identity"])
        .arg(&server_key)
        .args(["--allow", &client, "--listen"])
        .arg(format!("127.0.0.1:{port}"))
        .args(["--advertise", "Bridge command", "--"])
        .arg(&agent);
    // The server's key is made first, as `keygen` did.
    let made = run(canoa(&scratch.0)
        .arg("id")
        .arg("--identity")
        .arg(&server_key));
    let server_peer = text(&made.stdout);
    let mut server = Running::start(command);
    server.until("listening on");
    let mine = advertised(&scratch.0, "Bridge command");
    assert_eq!(mine["peer"], server_peer.as_str());

    let mut dial = canoa(&scratch.0);
    dial.arg("dial")
        .arg(format!("ws://127.0.0.1:{port}"))
        .arg("--identity")
        .arg(&key)
        .args(["--peer", &server_peer, "--"])
        .arg(&agent);
    let mut dialing = Running::start(dial);
    dialing.until("connected");
}

#[test]
fn serve_flags_that_belong_to_program_are_refused_without_it() {
    let scratch = Scratch::new();
    let refused = run(canoa(&scratch.0).args(["serve", "--listen", "127.0.0.1:1"]));
    assert_eq!(refused.status.code(), Some(2), "{}", text(&refused.stderr));
    assert!(
        text(&refused.stderr).contains("--program"),
        "{}",
        text(&refused.stderr)
    );
    let alone = run(canoa(&scratch.0).args(["serve", "--program"]));
    assert_eq!(alone.status.code(), Some(2), "{}", text(&alone.stderr));
}

#[test]
fn forward_refuses_a_listener_that_is_not_loopback() {
    let scratch = Scratch::new();
    let refused = run(canoa(&scratch.0).args([
        "forward",
        "ws://127.0.0.1:1",
        "--paired",
        "--local",
        "0.0.0.0:7=127.0.0.1:8",
    ]));
    assert_eq!(refused.status.code(), Some(2), "{}", text(&refused.stderr));
    assert!(
        text(&refused.stderr).contains("not loopback"),
        "{}",
        text(&refused.stderr)
    );
}

/// What a browser sends to open a WebSocket, with its origin.
fn upgrade(port: u16, origin: Option<&str>) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("the listener");
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .expect("a timeout");
    let origin = origin.map_or_else(String::new, |origin| format!("Origin: {origin}\r\n"));
    write!(
        stream,
        "GET / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{origin}Upgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n"
    )
    .expect("written");
    let mut head = [0_u8; 64];
    let read = stream.read(&mut head).unwrap_or(0);
    String::from_utf8_lossy(&head[..read]).into_owned()
}

#[test]
fn pair_takes_a_browser_only_from_the_origin_it_was_given() {
    let scratch = Scratch::new();
    let allowed = "chrome-extension://abcdefghijklmnopabcdefghijklmnop";
    let mut waiting = Running::start({
        let mut command = canoa(&scratch.0);
        command
            .args(["pair", "--listen", "127.0.0.1:0", "--origin", allowed])
            .args(["--timeout-seconds", "60"]);
        command
    });
    let line = waiting.until("\"pin\"");
    let shown: Value = serde_json::from_str(&line).expect("the PIN line");
    let url = shown["url"].as_str().expect("its url");
    let port: u16 = url
        .rsplit(':')
        .next()
        .and_then(|port| port.parse().ok())
        .expect("a port");
    assert!(
        upgrade(port, Some(allowed)).starts_with("HTTP/1.1 101"),
        "the named origin is let in"
    );
    assert!(
        !upgrade(port, Some("https://example.com")).starts_with("HTTP/1.1 101"),
        "another origin is not"
    );
    assert!(
        upgrade(port, None).starts_with("HTTP/1.1 101"),
        "a native client sends none"
    );

    // Without --origin a browser stays refused.
    let other = Scratch::new();
    let mut plain = Running::start({
        let mut command = canoa(&other.0);
        command.args(["pair", "--listen", "127.0.0.1:0", "--timeout-seconds", "60"]);
        command
    });
    let line = plain.until("\"pin\"");
    let shown: Value = serde_json::from_str(&line).expect("the PIN line");
    let url = shown["url"].as_str().expect("its url");
    let port: u16 = url
        .rsplit(':')
        .next()
        .and_then(|port| port.parse().ok())
        .expect("a port");
    assert!(
        !upgrade(port, Some(allowed)).starts_with("HTTP/1.1 101"),
        "a browser is refused with no --origin"
    );
}

#[test]
fn pair_join_pairs_with_a_waiting_pair_and_names_it() {
    let host = Scratch::new();
    let joiner = Scratch::new();
    let mut waiting = Running::start({
        let mut command = canoa(&host.0);
        command.args(["pair", "--listen", "127.0.0.1:0", "--timeout-seconds", "60"]);
        command
    });
    let line = waiting.until("\"pin\"");
    let shown: Value = serde_json::from_str(&line).expect("the PIN line");
    let (pin, url) = (
        shown["pin"].as_str().expect("a PIN"),
        shown["url"].as_str().expect("a url"),
    );
    let file = joiner.0.join("pin.txt");
    std::fs::write(&file, format!("{pin}\n")).expect("the PIN file");
    let joined = run(canoa(&joiner.0)
        .args(["pair", "--join", url, "--pin-file"])
        .arg(&file));
    assert!(joined.status.success(), "{}", text(&joined.stderr));
    assert_eq!(
        text(&joined.stdout),
        shown["peer"].as_str().expect("its peer")
    );
    waiting.until("paired");
}

#[test]
fn mcp_config_names_this_program_this_home_and_the_peer() {
    let scratch = Scratch::new();
    let peer = format!("sha256:{}", "cd".repeat(32));
    let printed = run(canoa(&scratch.0).args(["mcp-config", "--peer", &peer]));
    assert!(printed.status.success(), "{}", text(&printed.stderr));
    let config: Value = serde_json::from_str(&text(&printed.stdout)).expect("JSON");
    let server = &config["mcpServers"]["canoa-browser"];
    assert_eq!(
        server["args"],
        serde_json::json!(["mcp-shim", "--peer", peer])
    );
    assert_eq!(
        server["env"]["AGENTIC_PEER_HOME"].as_str(),
        scratch.0.to_str()
    );
    let program = server["command"].as_str().expect("a command");
    assert!(
        Path::new(program)
            .file_stem()
            .is_some_and(|stem| stem.eq_ignore_ascii_case("canoa")),
        "{program}"
    );
}

/// A home named by nobody is this host's `.canoa` in the person's folder, which is where the library's commands keep what they
/// write, not the folder the library would choose for itself.
#[test]
fn the_commands_keep_their_files_in_this_hosts_own_home_when_none_is_named() {
    let scratch = Scratch::new();
    let person = scratch.0.join("person");
    let elsewhere = scratch.0.join("elsewhere");
    std::fs::create_dir_all(&person).expect("a folder");
    let peer = format!("sha256:{}", "ef".repeat(32));
    let mut command = host_command();
    command
        .env_remove("AGENTIC_PEER_HOME")
        .env_remove("CANOA_CONFIG")
        .env("HOME", &person)
        .env("USERPROFILE", &person)
        .env("LOCALAPPDATA", &elsewhere)
        .env("XDG_CONFIG_HOME", &elsewhere)
        .args(["grant", &peer, "tcp/1:127.0.0.1:9"]);
    let given = run(&mut command);
    assert!(given.status.success(), "{}", text(&given.stderr));
    assert!(
        person.join(".canoa").join("grants.json").exists(),
        "the grants are in this host's home"
    );
    assert!(
        !elsewhere.exists(),
        "and nowhere the library would have put them"
    );
}

fn agent_entry(extra: &str) -> String {
    format!(
        "[host.agents.fixture]\nprogram = {}\n{extra}\n",
        support::quoted(&example("stdio_agent", false).to_string_lossy())
    )
}

fn accept(home: &Path, identity: &cabuya::auth::Identity) {
    let store = coqui_peer_webcrypto::TrustStore::open(&home.join("peers")).expect("a store");
    store
        .accept_key(&identity.key_material())
        .expect("the key is accepted");
}

#[test]
fn serve_program_paired_leaves_out_a_key_canoa_cfg_limits_to_entries() {
    let scratch = Scratch::new();
    let home = scratch.0.join("home");
    let limited = support::key();
    let free = support::key();
    accept(&home, &limited);
    accept(&home, &free);
    let config = scratch.0.join("canoa.cfg");
    std::fs::write(
        &config,
        agent_entry(&format!("peers = [\"{}\"]", limited.peer_id())),
    )
    .expect("canoa.cfg");
    let port = free_port();
    let mut command = canoa(&home);
    command
        .env("AGENTIC_PEER_HOME", &home)
        .args([
            "serve",
            "--program",
            "--paired",
            "--method",
            support::method().name(),
            "--config",
        ])
        .arg(&config)
        .args(["--listen", &format!("127.0.0.1:{port}"), "--"])
        .arg(example("stdio_agent", false));
    let mut server = Running::start(command);
    let host = server.until("sha256:");
    server.until("listening on");
    let host: coqui_peer_webcrypto::PeerId = host.trim().parse().expect("the host's id");
    let url = format!("ws://127.0.0.1:{port}");
    let turned_away = support::with_link(&url, &limited, host, |rpc| rpc.initialize());
    assert!(
        !matches!(turned_away, Ok(Ok(_))),
        "a key limited to an entry is not served the program: {turned_away:?}"
    );
    let served = support::with_link(&url, &free, host, |rpc| rpc.initialize());
    assert!(matches!(served, Ok(Ok(_))), "{served:?}");
}

#[test]
fn pair_join_records_the_server_apart_from_the_keys_this_host_serves() {
    let host = Scratch::new();
    let joiner = Scratch::new();
    let mut waiting = Running::start({
        let mut command = canoa(&host.0);
        command.args(["pair", "--listen", "127.0.0.1:0", "--timeout-seconds", "60"]);
        command
    });
    let shown: Value = serde_json::from_str(&waiting.until("\"pin\"")).expect("the PIN line");
    let file = joiner.0.join("pin.txt");
    std::fs::write(
        &file,
        format!("{}\n", shown["pin"].as_str().expect("a PIN")),
    )
    .expect("pin");
    let joined = run(canoa(&joiner.0)
        .args([
            "pair",
            "--join",
            shown["url"].as_str().expect("url"),
            "--pin-file",
        ])
        .arg(&file));
    assert!(joined.status.success(), "{}", text(&joined.stderr));
    let server: coqui_peer_webcrypto::PeerId =
        shown["peer"].as_str().expect("peer").parse().expect("id");
    let dialed = coqui_peer_webcrypto::TrustStore::open(&joiner.0.join("dialed")).expect("store");
    assert!(
        dialed.is_accepted(&server),
        "the dial-only store holds the server"
    );
    let served = coqui_peer_webcrypto::TrustStore::open(&joiner.0.join("peers")).expect("store");
    assert!(
        !served.is_accepted(&server),
        "this host's entries do not admit it"
    );
}

#[test]
fn a_flag_of_the_library_is_refused_without_program_even_at_its_default() {
    let scratch = Scratch::new();
    let refused = run(canoa(&scratch.0).args(["serve", "--max-peers", "4"]));
    assert_eq!(refused.status.code(), Some(2), "{}", text(&refused.stderr));
    assert!(
        text(&refused.stderr).contains("--program"),
        "{}",
        text(&refused.stderr)
    );
}

#[test]
fn an_origin_must_be_scheme_host_and_port() {
    let scratch = Scratch::new();
    for bad in [
        "null",
        "https://example.com/path",
        "example.com",
        "https://",
    ] {
        let pair = run(canoa(&scratch.0).args(["pair", "--origin", bad, "--timeout-seconds", "5"]));
        assert_eq!(pair.status.code(), Some(2), "{bad}: {}", text(&pair.stderr));
        let serve = run(canoa(&scratch.0)
            .args([
                "serve",
                "--program",
                "--no-peer-proof",
                "--origin",
                bad,
                "--",
            ])
            .arg(example("stdio_agent", false)));
        assert_eq!(
            serve.status.code(),
            Some(2),
            "{bad}: {}",
            text(&serve.stderr)
        );
    }
    let two = run(canoa(&scratch.0).args([
        "pair",
        "--origin",
        "https://a.example",
        "--origin",
        "https://b.example",
        "--timeout-seconds",
        "5",
    ]));
    assert_eq!(two.status.code(), Some(2), "{}", text(&two.stderr));
}

#[test]
fn pair_origin_records_the_origin_beside_the_key_it_paired() {
    let host = Scratch::new();
    let joiner = Scratch::new();
    let origin = "https://app.example";
    let mut waiting = Running::start({
        let mut command = canoa(&host.0);
        command.args([
            "pair",
            "--listen",
            "127.0.0.1:0",
            "--origin",
            origin,
            "--timeout-seconds",
            "60",
        ]);
        command
    });
    let shown: Value = serde_json::from_str(&waiting.until("\"pin\"")).expect("the PIN line");
    let file = joiner.0.join("pin.txt");
    std::fs::write(
        &file,
        format!("{}\n", shown["pin"].as_str().expect("a PIN")),
    )
    .expect("pin");
    let joined = run(canoa(&joiner.0)
        .args([
            "pair",
            "--join",
            shown["url"].as_str().expect("url"),
            "--pin-file",
        ])
        .arg(&file));
    assert!(joined.status.success(), "{}", text(&joined.stderr));
    waiting.until("paired");
    let joiner_peer = text(&run(canoa(&joiner.0).arg("id")).stdout);
    let joiner_peer = joiner_peer.trim();
    assert!(
        canoa_host::native::origin_allows(&host.0, joiner_peer, origin),
        "the origin is a row of the host's state database beside the key"
    );
    assert!(!canoa_host::native::origin_allows(
        &host.0,
        joiner_peer,
        "https://elsewhere.example"
    ));
}

#[test]
fn the_library_commands_hold_to_the_method_a_running_host_keeps() {
    let host = support::Host::start(&agent_entry(""), 1);
    let other = cabuya::auth::Method::ALL
        .into_iter()
        .find(|method| *method != support::method())
        .expect("another method");
    let refused = run(canoa(&host.home()).args([
        "pair",
        "--join",
        "ws://127.0.0.1:1",
        "--method",
        other.name(),
    ]));
    assert_eq!(refused.status.code(), Some(3), "{}", text(&refused.stderr));
}

#[test]
fn mcp_shim_looks_for_its_door_in_this_hosts_home() {
    let scratch = Scratch::new();
    let person = scratch.0.join("person");
    let offers = person.join(".canoa").join("offers");
    std::fs::create_dir_all(&offers).expect("offers");
    let peer = format!("sha256:{}", "ab".repeat(32));
    let door = offers.join(format!("standing-{}.json", "ab".repeat(32)));
    std::fs::write(
        &door,
        r#"{"address":"10.0.0.1:9","token":"x","answer":"y"}"#,
    )
    .expect("a door");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&offers, std::fs::Permissions::from_mode(0o700)).expect("mode");
        std::fs::set_permissions(&door, std::fs::Permissions::from_mode(0o600)).expect("mode");
    }
    let mut command = host_command();
    command
        .env_remove("AGENTIC_PEER_HOME")
        .env("HOME", &person)
        .env("USERPROFILE", &person)
        .env("LOCALAPPDATA", scratch.0.join("elsewhere"))
        .env("XDG_CONFIG_HOME", scratch.0.join("elsewhere"))
        .args(["mcp-shim", "--peer", &peer])
        .stdin(Stdio::null());
    let output = run(&mut command);
    let said = format!("{}{}", text(&output.stderr), text(&output.stdout));
    assert!(
        said.contains("not on this machine"),
        "the shim read the door in this host's home: {said}"
    );
}

/// One DER element: its tag, its content, and what follows it.
fn der(bytes: &[u8]) -> (u8, &[u8], &[u8]) {
    let tag = bytes[0];
    let (length, header) = match bytes[1] {
        short if short < 0x80 => (usize::from(short), 2),
        long => {
            let count = usize::from(long & 0x7f);
            let length = bytes[2..2 + count]
                .iter()
                .fold(0_usize, |sum, byte| (sum << 8) | usize::from(*byte));
            (length, 2 + count)
        }
    };
    (
        tag,
        &bytes[header..header + length],
        &bytes[header + length..],
    )
}

/// Unix seconds of a certificate's `UTCTime` or `GeneralizedTime`, which are both whole seconds in UTC.
fn der_time(tag: u8, content: &[u8]) -> i64 {
    let text = std::str::from_utf8(content).expect("a time");
    let (year, rest) = if tag == 0x17 {
        let two: i64 = text[..2].parse().expect("a year");
        (if two >= 50 { 1900 + two } else { 2000 + two }, &text[2..])
    } else {
        (text[..4].parse().expect("a year"), &text[4..])
    };
    let field = |at: usize| -> i64 { rest[at..at + 2].parse().expect("a number") };
    let (month, day) = (field(0), field(2));
    // Days from the civil date, as Howard Hinnant's algorithm counts them.
    let shifted = if month <= 2 { year - 1 } else { year };
    let era = shifted.div_euclid(400);
    let of_year = shifted - era * 400;
    let of_day = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day - 1;
    let of_era = of_year * 365 + of_year / 4 - of_year / 100 + of_day;
    let days = era * 146_097 + of_era - 719_468;
    days * 86_400 + field(4) * 3_600 + field(6) * 60 + field(8)
}

/// What the browser's `serverCertificateHashes` looks at in a certificate: the object identifiers of its key's curve and of its
/// signature, and the first and last second it is valid.
struct Pinnable {
    curve: Vec<u8>,
    signature: Vec<u8>,
    not_before: i64,
    not_after: i64,
}

fn read_certificate(certificate: &[u8]) -> Pinnable {
    let (_, certificate, _) = der(certificate);
    let (_, tbs, _) = der(certificate);
    let (mut tag, _, mut rest) = der(tbs);
    if tag == 0xA0 {
        (tag, _, rest) = der(rest);
    }
    assert_eq!(tag, 0x02, "the serial number");
    let (_, signature, rest) = der(rest);
    let (_, signature, _) = der(signature);
    let (_, _issuer, rest) = der(rest);
    let (_, validity, rest) = der(rest);
    let (_, _subject, rest) = der(rest);
    let (_, key, _) = der(rest);
    let (_, algorithm, _) = der(key);
    let (_, _public_key_oid, curve) = der(algorithm);
    let (_, curve, _) = der(curve);
    let (before_tag, before, rest) = der(validity);
    let (after_tag, after, _) = der(rest);
    Pinnable {
        curve: curve.to_vec(),
        signature: signature.to_vec(),
        not_before: der_time(before_tag, before),
        not_after: der_time(after_tag, after),
    }
}

/// The rule a browser applies to a certificate named in `serverCertificateHashes`: ECDSA over P-256 with SHA-256, valid for 14
/// days at most, and the published hash the SHA-256 of its DER.
fn assert_pinnable(certificate: &[u8], published: &str) {
    use sha2::{Digest as _, Sha256};
    const P256: &[u8] = &[0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x03, 0x01, 0x07];
    const ECDSA_SHA256: &[u8] = &[0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x04, 0x03, 0x02];
    let read = read_certificate(certificate);
    assert_eq!(read.curve, P256, "the key is not on P-256");
    assert_eq!(
        read.signature, ECDSA_SHA256,
        "the signature is not ECDSA with SHA-256"
    );
    let span = read.not_after - read.not_before;
    assert!(
        (1..=14 * 86_400).contains(&span),
        "valid for {span} seconds, over 14 days"
    );
    let digest: String = Sha256::digest(certificate)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    assert_eq!(published, format!("sha256:{digest}"));
}

/// The certificate a TLS server at `address` presents, taken whatever it is: the handshake is all that is read.
fn presented_certificate(address: std::net::SocketAddr) -> Vec<u8> {
    use std::sync::Arc;

    use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
    use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
    use rustls::{DigitallySignedStruct, SignatureScheme};

    #[derive(Debug)]
    struct Anything(Arc<rustls::crypto::CryptoProvider>);
    impl ServerCertVerifier for Anything {
        fn verify_server_cert(
            &self,
            _: &CertificateDer<'_>,
            _: &[CertificateDer<'_>],
            _: &ServerName<'_>,
            _: &[u8],
            _: UnixTime,
        ) -> Result<ServerCertVerified, rustls::Error> {
            Ok(ServerCertVerified::assertion())
        }
        fn verify_tls12_signature(
            &self,
            _: &[u8],
            _: &CertificateDer<'_>,
            _: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, rustls::Error> {
            Ok(HandshakeSignatureValid::assertion())
        }
        fn verify_tls13_signature(
            &self,
            _: &[u8],
            _: &CertificateDer<'_>,
            _: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, rustls::Error> {
            Ok(HandshakeSignatureValid::assertion())
        }
        fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
            self.0.signature_verification_algorithms.supported_schemes()
        }
    }

    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .expect("protocol versions")
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(Anything(provider)))
        .with_no_client_auth();
    let name = ServerName::try_from("localhost").expect("a name");
    let mut connection = rustls::ClientConnection::new(Arc::new(config), name).expect("a client");
    let mut stream = TcpStream::connect(address).expect("the listener");
    stream.set_read_timeout(Some(WAIT)).expect("a read timeout");
    while connection.is_handshaking() {
        connection
            .complete_io(&mut stream)
            .expect("the TLS handshake");
    }
    connection
        .peer_certificates()
        .and_then(|chain| chain.first())
        .expect("a certificate")
        .as_ref()
        .to_vec()
}

fn free_udp_port() -> u16 {
    std::net::UdpSocket::bind("127.0.0.1:0")
        .expect("a port")
        .local_addr()
        .expect("its address")
        .port()
}

#[test]
fn the_certificate_serve_program_makes_for_webtransport_is_one_a_browser_pins() {
    let scratch = Scratch::new();
    let agent = example("stdio_agent", false);
    let key = scratch.0.join("agent.key");
    let server_key = scratch.0.join("server.key");
    let client = text(&run(canoa(&scratch.0).arg("id").arg("--identity").arg(&key)).stdout);
    run(canoa(&scratch.0)
        .arg("id")
        .arg("--identity")
        .arg(&server_key));
    let port = free_port();
    let webtransport = free_udp_port();
    let mut command = canoa(&scratch.0);
    command
        .args(["serve", "--program", "--identity"])
        .arg(&server_key)
        .args(["--allow", &client, "--tls-short-lived", "--listen"])
        .arg(format!("127.0.0.1:{port}"))
        .args(["--webtransport-port", &webtransport.to_string()])
        .args(["--advertise", "Pinnable certificate", "--"])
        .arg(&agent);
    let mut server = Running::start(command);
    server.until("listening on");
    let line = server.until("certificate sha256:");
    let announced = line
        .split_whitespace()
        .nth(1)
        .expect("the hash")
        .trim_end_matches(',')
        .to_owned();

    // The hash a client finds is the one the server announced, and it names the certificate the server presents.
    let mine = advertised(&scratch.0, "Pinnable certificate");
    assert_eq!(mine["wt"], webtransport);
    let published = mine["wth"].as_str().expect("a published hash");
    assert_eq!(published, announced);
    let certificate = presented_certificate(std::net::SocketAddr::from(([127, 0, 0, 1], port)));
    assert_pinnable(&certificate, published);
}

/// The search looks on the link too, which is mDNS: it binds UDP 5353 on every address.
#[test]
#[cfg_attr(
    windows,
    ignore = "listens beyond loopback, which makes Windows Firewall ask on the screen"
)]
fn discover_finds_what_serve_program_advertises() {
    let scratch = Scratch::new();
    let agent = example("stdio_agent", false);
    let key = scratch.0.join("agent.key");
    let server_key = scratch.0.join("server.key");
    let client = text(&run(canoa(&scratch.0).arg("id").arg("--identity").arg(&key)).stdout);
    let made = run(canoa(&scratch.0)
        .arg("id")
        .arg("--identity")
        .arg(&server_key));
    let server_peer = text(&made.stdout);
    let webtransport = free_udp_port();
    let mut command = canoa(&scratch.0);
    command
        .args(["serve", "--program", "--identity"])
        .arg(&server_key)
        .args(["--allow", &client, "--tls-short-lived", "--listen"])
        .arg(format!("127.0.0.1:{}", free_port()))
        .args(["--webtransport-port", &webtransport.to_string()])
        .args(["--advertise", "Searched for", "--"])
        .arg(&agent);
    let mut server = Running::start(command);
    server.until("listening on");

    let found = run(canoa(&scratch.0).args(["discover", "--seconds", "0"]));
    assert!(found.status.success(), "{}", text(&found.stderr));
    let candidates: Vec<Value> = text(&found.stdout)
        .lines()
        .map(|line| serde_json::from_str(line).expect("a JSON line"))
        .collect();
    let mine = candidates
        .iter()
        .find(|candidate| candidate["label"] == "Searched for")
        .unwrap_or_else(|| panic!("{candidates:?}"));
    assert_eq!(mine["peer"], server_peer.as_str());
    assert_eq!(mine["webtransport"], webtransport);
    assert_eq!(
        mine["webtransportHash"],
        advertised(&scratch.0, "Searched for")["wth"]
    );
}
