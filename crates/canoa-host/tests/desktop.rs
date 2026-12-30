//! What Canoa's desktop app relies on when it runs the host as its child: the host ends with its input, and every agent it
//! started with it, and a native key pairs by a PIN the app shows.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

mod support;

use std::io::{BufRead as _, BufReader};
use std::process::Stdio;
use std::sync::mpsc;
use std::time::Duration;

use cabuya::auth::Identity;
use cabuya::{auth, pairing};
use coqui_peer::storage::Folder;
use coqui_peer_webcrypto::TrustStore;
use coqui_peer_webcrypto::pair::{CodeAlphabet, Pin};
use coqui_transport::Channel as _;
use coqui_transport_web::Dialer as _;
use coqui_transport_web::Kind;
use coqui_transport_web::websocket::{self, Frames};
use serde_json::{Value, json};
use support::{
    Host, Scratch, WAIT, example, host_command, max_message, quoted, running, with_link,
};

fn agent_entry() -> String {
    format!(
        "[host.agents.fixture]\nprogram = {}\n",
        quoted(&example("stdio_agent", false).to_string_lossy())
    )
}

type Link = std::thread::JoinHandle<Result<Result<Value, String>, String>>;

/// A host serving the fixture with `args`, a paired link to it held open, and the pid of the agent serving that link. The
/// agent stays after its own input closes, so only something else ending it can end it.
fn agent_running(args: &[&str]) -> (Host, u32, Link) {
    let host = Host::start_with(&agent_entry(), 1, args, &[("CANOA_TEST_AGENT_STAYS", "1")]);
    let client = support::key();
    host.pair(&client);
    let (pids, pid) = mpsc::channel();
    let (url, peer) = (host.url("fixture").to_owned(), host.peer);
    let link = std::thread::spawn(move || {
        with_link(&url, &client, peer, |rpc| {
            rpc.initialize().expect("initialize is answered");
            let said = rpc
                .request("_fixture/pid", json!({}))
                .expect("the agent answers");
            pids.send(said["pid"].as_u64().expect("a pid"))
                .expect("the test waits");
            // Held until the host ends it.
            rpc.next_message(Duration::from_secs(30))
        })
    });
    let pid = u32::try_from(pid.recv_timeout(WAIT).expect("the agent's pid")).expect("a pid");
    assert!(running(pid), "the agent runs while the host does");
    (host, pid, link)
}

fn ends_within_five_seconds(pid: u32) -> bool {
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while running(pid) && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(100));
    }
    !running(pid)
}

#[test]
fn closing_its_input_ends_the_host_and_every_agent_it_started() {
    let (mut host, pid, link) = agent_running(&["--until-stdin-closes"]);
    host.close_input();
    let status = host
        .ended_within(Duration::from_secs(10))
        .expect("the host ends when its input closes");
    assert!(status.success(), "{status:?}");
    let ended = link.join().expect("the link's thread");
    assert!(
        matches!(ended, Ok(Err(_))),
        "the link ends with the host: {ended:?}"
    );
    assert!(
        ends_within_five_seconds(pid),
        "the agent ended with the host"
    );
}

/// On Windows each agent is in a job object the host holds, which the system closes with the host however it ends.
#[cfg(windows)]
#[test]
fn killing_the_host_on_windows_ends_its_agents() {
    let (mut host, pid, link) = agent_running(&[]);
    host.kill();
    let _ = link.join();
    assert!(
        ends_within_five_seconds(pid),
        "the agent ended with the host"
    );
}

#[test]
fn without_the_flag_closing_its_input_leaves_the_host_serving() {
    let mut host = Host::start(&agent_entry(), 1);
    host.close_input();
    assert!(
        host.ended_within(Duration::from_secs(2)).is_none(),
        "only the desktop app's flag ties the host to its input"
    );
}

/// A host serving the echo provider with `args`, a paired link to it held open, and the pid of a process the provider started.
/// The provider's own process ends when its link to the host does; what it starts ends only if the host ends it.
fn provider_running(args: &[&str]) -> (Host, u32, Link) {
    let entry = format!(
        "[host.providers.echo]\nlibrary = {}\nprovider = \"echo_provider\"\n",
        quoted(&example("echo_provider", true).to_string_lossy())
    );
    let host = Host::start_with(&entry, 1, args, &[]);
    let client = support::key();
    host.pair(&client);
    let (pids, pid) = mpsc::channel();
    let (url, peer) = (host.url("echo").to_owned(), host.peer);
    let dir = support::cwd(&host.scratch);
    let link = std::thread::spawn(move || {
        with_link(&url, &client, peer, |rpc| {
            rpc.initialize().expect("initialize is answered");
            let session = rpc
                .request("session/new", json!({"cwd": dir, "mcpServers": []}))
                .expect("a session opens");
            let said = rpc
                .prompt(session["sessionId"].as_str().expect("an id"), "spawn")
                .expect("the turn ends");
            let pid = said.strip_prefix("echo: ").expect("the echo's answer");
            pids.send(pid.parse::<u64>().expect("a pid"))
                .expect("the test waits");
            // Held until the host ends it.
            rpc.next_message(Duration::from_secs(30))
        })
    });
    let pid =
        u32::try_from(pid.recv_timeout(WAIT).expect("the started process's pid")).expect("a pid");
    assert!(
        running(pid),
        "what the provider started runs while the host does"
    );
    (host, pid, link)
}

#[test]
fn closing_its_input_ends_the_host_and_what_each_provider_started() {
    let (mut host, pid, link) = provider_running(&["--until-stdin-closes"]);
    host.close_input();
    let status = host
        .ended_within(Duration::from_secs(10))
        .expect("the host ends when its input closes");
    assert!(status.success(), "{status:?}");
    let _ = link.join();
    assert!(
        ends_within_five_seconds(pid),
        "what the provider started ended with the host"
    );
}

/// On Windows each provider process is in a job object the host holds, as each agent is.
#[cfg(windows)]
#[test]
fn killing_the_host_on_windows_ends_what_its_providers_started() {
    let (mut host, pid, link) = provider_running(&[]);
    host.kill();
    let _ = link.join();
    assert!(
        ends_within_five_seconds(pid),
        "what the provider started ended with the host"
    );
}

/// A host whose own route is a `command` one, and the pid of the program it started. The program listens only when told to
/// `{listen}`, so without that the route never finishes opening.
fn route_program_running(listens: bool) -> (Host, u32) {
    let scratch = Scratch::new();
    let file = scratch.0.join("route.pid");
    let mut command = vec![
        quoted(&example("stdio_agent", false).to_string_lossy()),
        quoted("--linger"),
        quoted(&file.to_string_lossy()),
    ];
    if listens {
        command.push(quoted("{listen}"));
    }
    let config = format!(
        "{}[network]\nroute = \"own\"\n[network.routes.own]\nprovider = \"command\"\n[network.routes.own.settings]\nstart_seconds = 60\ncommand = [{}]\n",
        agent_entry(),
        command.join(", ")
    );
    let host = Host::start_in_with(scratch, &config, 1, &["--until-stdin-closes"], &[]);
    let deadline = std::time::Instant::now() + WAIT;
    let pid = loop {
        if let Some(pid) = std::fs::read_to_string(&file)
            .ok()
            .and_then(|text| text.parse().ok())
        {
            break pid;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the route's program never started"
        );
        std::thread::sleep(Duration::from_millis(50));
    };
    assert!(running(pid), "the program runs while the host does");
    (host, pid)
}

fn the_route_program_ends_with_the_host(listens: bool) {
    let (mut host, pid) = route_program_running(listens);
    if listens {
        // Long enough for the host to have seen it listen.
        std::thread::sleep(Duration::from_secs(1));
    }
    host.close_input();
    let status = host
        .ended_within(Duration::from_secs(10))
        .expect("the host ends when its input closes");
    assert!(status.success(), "{status:?}");
    assert!(
        ends_within_five_seconds(pid),
        "the route's program ended with the host"
    );
}

#[test]
fn a_host_stopped_while_a_command_route_is_opening_ends_its_program() {
    the_route_program_ends_with_the_host(false);
}

#[test]
fn a_host_stopped_after_a_command_route_opened_ends_its_program() {
    the_route_program_ends_with_the_host(true);
}

/// `canoa pair` on a home of its own: what it printed first, and the process.
fn start_pairing(
    home: &std::path::Path,
    args: &[&str],
) -> (Value, std::process::Child, mpsc::Receiver<String>) {
    let mut child = host_command()
        .arg("pair")
        .args(args)
        .args(["--method", support::method().name()])
        .env("AGENTIC_PEER_HOME", home)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .expect("pair starts");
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
    let first = received.recv_timeout(WAIT).expect("pair says its PIN");
    (
        serde_json::from_str(&first).expect("one JSON object"),
        child,
        received,
    )
}

/// Joins a pairing at `url` with `pin`, as `canoa pair --join` does.
fn join(url: &str, identity: &Identity, pin: &str, store: &TrustStore) -> Result<String, String> {
    let channel = websocket::Dialer::builder()
        .frames(Frames::Binary)
        .limits(max_message(auth::MAX_PROOF_MESSAGE))
        .build()
        .expect("a dialer")
        .dial(Kind::WebSocket, &url::Url::parse(url).expect("a URL"), WAIT)
        .map_err(|failure| failure.to_string())?;
    let pin = Pin::parse(&CodeAlphabet::pin(), pin).map_err(|_| "not a PIN".to_owned())?;
    let paired =
        pairing::join(&channel, identity, pin, store, WAIT).map_err(|error| error.to_string());
    channel.close();
    paired.map(|paired| paired.peer.id().to_string())
}

fn accepted(home: &std::path::Path) -> Vec<String> {
    let listed = host_command()
        .args(["peers", "--format", "json"])
        .env("AGENTIC_PEER_HOME", home)
        .output()
        .expect("peers runs");
    String::from_utf8_lossy(&listed.stdout)
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).expect("JSON"))
        .filter(|peer| peer["state"] == "accepted")
        .map(|peer| peer["peer"].as_str().expect("an id").to_owned())
        .collect()
}

#[test]
fn pair_shows_a_pin_and_accepts_the_key_that_uses_it() {
    let scratch = Scratch::new();
    let home = scratch.0.join("home");
    let (shown, mut child, lines) = start_pairing(&home, &["--timeout-seconds", "60"]);
    let pin = shown["pin"].as_str().expect("a PIN");
    assert_eq!(pin.len(), 6, "{shown}");
    let url = shown["url"].as_str().expect("a URL");
    assert!(url.starts_with("ws://127.0.0.1:"), "{shown}");

    let joiner = support::key();
    let joiner_store = TrustStore::open(Folder::at(scratch.0.join("joiner")));
    let host = join(url, &joiner, pin, &joiner_store).expect("the PIN pairs");
    assert_eq!(host, shown["peer"].as_str().expect("the host's id"));
    let said: Value =
        serde_json::from_str(&lines.recv_timeout(WAIT).expect("pair says who paired"))
            .expect("JSON");
    assert_eq!(said, json!({"paired": joiner.peer_id().to_string()}));
    assert!(child.wait().expect("pair ends").success());
    assert_eq!(accepted(&home), [joiner.peer_id().to_string()]);
}

#[test]
fn one_wrong_pin_ends_the_pairing_and_accepts_nobody() {
    let scratch = Scratch::new();
    let home = scratch.0.join("home");
    let (shown, mut child, _lines) = start_pairing(&home, &["--timeout-seconds", "60"]);
    let pin = shown["pin"].as_str().expect("a PIN");
    let wrong = if pin == "000000" { "111111" } else { "000000" };
    let joiner = support::key();
    let joiner_store = TrustStore::open(Folder::at(scratch.0.join("joiner")));
    let url = shown["url"].as_str().expect("a URL");
    assert!(join(url, &joiner, wrong, &joiner_store).is_err());
    let status = child.wait().expect("pair ends");
    assert_eq!(status.code(), Some(1), "{status:?}");
    assert!(accepted(&home).is_empty());
    assert!(
        join(url, &joiner, pin, &joiner_store).is_err(),
        "the right PIN after a wrong one finds nobody"
    );
}

/// The status line a WebSocket upgrade to `url` gets, sent with `origin` as a browser's page would send it.
fn upgrade_status(url: &str, origin: Option<&str>) -> String {
    use std::io::{Read as _, Write as _};
    let address = url.trim_start_matches("ws://");
    let mut stream = std::net::TcpStream::connect(address).expect("pair listens");
    stream.set_read_timeout(Some(WAIT)).expect("a timeout");
    let origin = origin.map_or(String::new(), |origin| format!("Origin: {origin}\r\n"));
    write!(
        stream,
        "GET / HTTP/1.1\r\nHost: {address}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
         Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n{origin}\r\n"
    )
    .expect("the request is sent");
    let mut answer = [0_u8; 64];
    let read = stream.read(&mut answer).unwrap_or(0);
    String::from_utf8_lossy(&answer[..read])
        .lines()
        .next()
        .unwrap_or("")
        .to_owned()
}

#[test]
fn a_web_page_cannot_reach_pair_and_costs_the_pin_nothing() {
    let scratch = Scratch::new();
    let home = scratch.0.join("home");
    let (shown, mut child, _lines) = start_pairing(&home, &["--timeout-seconds", "60"]);
    let url = shown["url"].as_str().expect("a URL");
    let page = upgrade_status(url, Some("https://evil.example"));
    assert!(
        page.contains(" 403 "),
        "a page's upgrade is refused: {page}"
    );
    let opaque = upgrade_status(url, Some("null"));
    assert!(opaque.contains(" 403 "), "{opaque}");

    let joiner = support::key();
    let joiner_store = TrustStore::open(Folder::at(scratch.0.join("joiner")));
    let pin = shown["pin"].as_str().expect("a PIN");
    join(url, &joiner, pin, &joiner_store).expect("the PIN still pairs a native client");
    assert!(child.wait().expect("pair ends").success());
}

#[test]
fn pair_tied_to_its_input_ends_when_it_closes() {
    let scratch = Scratch::new();
    let mut child = host_command()
        .args(["pair", "--until-stdin-closes"])
        .env("AGENTIC_PEER_HOME", scratch.0.join("home"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("pair starts");
    let mut first = String::new();
    BufReader::new(child.stdout.take().expect("its output"))
        .read_line(&mut first)
        .expect("pair says its PIN");
    assert!(first.contains("\"pin\""), "{first}");
    drop(child.stdin.take());
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while child.try_wait().expect("its status").is_none() {
        assert!(
            std::time::Instant::now() < deadline,
            "pair outlived its input"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
#[cfg_attr(
    windows,
    ignore = "listens beyond loopback, which makes Windows Firewall ask on the screen"
)]
fn pair_listens_beyond_loopback_when_told_to_and_says_so_as_configuration() {
    let scratch = Scratch::new();
    let mut child = host_command()
        .args(["pair", "--listen", "0.0.0.0:0", "--until-stdin-closes"])
        .env("AGENTIC_PEER_HOME", scratch.0.join("home"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("pair starts");
    let mut first = String::new();
    BufReader::new(child.stdout.take().expect("its output"))
        .read_line(&mut first)
        .expect("pair says its PIN");
    assert!(first.contains("\"pin\""), "{first}");
    drop(child.stdin.take());
    let output = child.wait_with_output().expect("pair ends");
    let said = String::from_utf8_lossy(&output.stderr).into_owned();
    let line = said
        .lines()
        .find(|line| line.contains("pair --listen"))
        .unwrap_or_else(|| panic!("the log names the address: {said}"));
    assert!(
        line.contains("INFO"),
        "configuration, not a warning: {line}"
    );
    assert!(line.contains("non-default"), "{line}");
}

/// What a `[network]` setting stops the start with names the table the person wrote and the setting, and no other table.
#[test]
fn a_bad_route_setting_is_reported_under_its_own_table() {
    let said = |network: &str| {
        let scratch = Scratch::new();
        let config = scratch.0.join("canoa.cfg");
        let agent = example("stdio_agent", false);
        std::fs::write(
            &config,
            format!(
                "{network}\n[host.agents.echo]\nprogram = {}\n",
                quoted(&agent.display().to_string())
            ),
        )
        .expect("canoa.cfg is written");
        let output = host_command()
            .args(["serve", "--until-stdin-closes", "--config"])
            .arg(&config)
            .env("AGENTIC_PEER_HOME", scratch.0.join("home"))
            .stdin(std::process::Stdio::null())
            .output()
            .expect("canoa runs");
        assert!(!output.status.success(), "it started");
        String::from_utf8_lossy(&output.stderr).into_owned()
    };
    let unknown = said(
        "[network]\nroute = \"slow\"\n[network.routes.slow]\nprovider = \"pac\"\nsettings = { url = \"http://127.0.0.1:1/\" }",
    );
    assert!(
        unknown.contains("canoa: [network.routes.slow]: settings: ") && unknown.contains("url"),
        "{unknown}"
    );
    assert!(!unknown.contains("[host"), "{unknown}");
    let ghost = said("[network]\nroute = \"ghost\"");
    assert!(
        ghost.contains("canoa: [network]: route ghost: the host names it"),
        "{ghost}"
    );
    let nameless = said("[network.routes.bare]");
    assert!(
        nameless.contains("[network.routes.bare]: it names no provider")
            && !nameless.contains("[host"),
        "{nameless}"
    );
}
