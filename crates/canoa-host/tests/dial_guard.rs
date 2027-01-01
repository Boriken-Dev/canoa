//! The guard that keeps a test from reaching a real server holds whichever comes first, a network or the test's isolation.
//!
//! The address a test dials is this machine's own on its first interface: a request to it is not loopback to the guard (its
//! exempt names are `localhost`, `127.0.0.1` and `::1`) and never leaves the computer, where a listener of the test's own
//! answers. On Windows it is an address kept for documentation, with no listener (see [`own_address`]).
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

mod support;

use std::io::{Read as _, Write as _};
use std::net::{IpAddr, TcpListener};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use batey_net::network::Network;
use batey_net::settings::{NetworkSettings, ProxyChoice};
use canoa::network::guard;

/// The variable that makes a run of this file the one that dials with the guard ending the process.
const CHILD: &str = "CANOA_DIAL_GUARD_CHILD";

/// Held by the test that fills the guard's memory of who asked, and by the one that reads a name back from it: the oldest names
/// are forgotten, so the first would push out the second's.
static ASKERS: Mutex<()> = Mutex::new(());

/// This machine's address on the interface a route to the outside would use, found without sending a packet (a datagram socket
/// only chooses its local address when it is connected).
#[cfg(not(windows))]
fn own_address() -> Option<IpAddr> {
    let socket = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    let address = socket.local_addr().ok()?.ip();
    (!address.is_loopback() && !address.is_unspecified()).then_some(address)
}

/// Windows Firewall asks on the screen about a listener on this machine's address, so there the address is one kept for
/// documentation, which is no machine's: the guard's record is then the proof that the request did not go straight out.
#[cfg(windows)]
#[allow(
    clippy::unnecessary_wraps,
    reason = "the other systems' may find no address"
)]
fn own_address() -> Option<IpAddr> {
    Some(IpAddr::V4(std::net::Ipv4Addr::new(192, 0, 2, 1)))
}

/// The port to dial at [`own_address`], and the count of what arrived on it.
#[cfg(not(windows))]
fn stand_in(address: IpAddr) -> (u16, Arc<AtomicUsize>) {
    listener(address)
}

/// No listener there, so nothing to count: a port of each caller's own, which is what [`caught_for`] tells dials apart by.
#[cfg(windows)]
fn stand_in(_address: IpAddr) -> (u16, Arc<AtomicUsize>) {
    static PORT: std::sync::atomic::AtomicU16 = std::sync::atomic::AtomicU16::new(40_000);
    (PORT.fetch_add(1, Ordering::SeqCst), Arc::default())
}

/// A listener, answering each connection and counting it.
fn listener(address: IpAddr) -> (u16, Arc<AtomicUsize>) {
    let socket = TcpListener::bind((address, 0)).expect("a listener");
    let port = socket.local_addr().expect("its address").port();
    let seen = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&seen);
    std::thread::spawn(move || {
        for mut stream in socket.incoming().flatten() {
            let mut buffer = [0_u8; 1024];
            drop(stream.read(&mut buffer));
            count.fetch_add(1, Ordering::SeqCst);
            drop(
                stream.write_all(
                    b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\nok",
                ),
            );
        }
    });
    (port, seen)
}

fn get(network: &Network, url: &str) -> Result<(), String> {
    let agent = network
        .agent(ureq::Agent::config_builder().build())
        .map_err(|error| error.to_string())?;
    agent
        .get(url)
        .call()
        .map(|_| ())
        .map_err(|error| error.to_string())
}

fn caught_for(port: u16) -> Vec<guard::Dial> {
    guard::caught()
        .into_iter()
        .filter(|dial| dial.request.contains(&format!(":{port}")))
        .collect()
}

#[test]
fn a_network_made_before_the_isolation_goes_to_the_guard() {
    guard::record();
    let early = canoa::network::current();
    support::memory_credentials();
    let Some(address) = own_address() else {
        return;
    };
    let (port, seen) = stand_in(address);
    drop(get(&early, &format!("http://{address}:{port}/")));
    assert_eq!(
        seen.load(Ordering::SeqCst),
        0,
        "the request went straight out"
    );
    assert_eq!(caught_for(port).len(), 1, "{:?}", guard::caught());
}

#[test]
fn a_network_made_after_the_isolation_goes_to_the_guard() {
    guard::record();
    support::memory_credentials();
    let Some(address) = own_address() else {
        return;
    };
    let (port, seen) = stand_in(address);
    drop(get(
        &canoa::network::system(),
        &format!("http://{address}:{port}/"),
    ));
    let mut settings = NetworkSettings::default();
    settings.proxy = ProxyChoice::None;
    // No proxy at all is a setting the guard replaces: it is a request that leaves directly.
    let none = canoa::network::from_settings(&settings).expect("a network");
    drop(get(&none, &format!("http://{address}:{port}/")));
    assert_eq!(seen.load(Ordering::SeqCst), 0);
    assert_eq!(caught_for(port).len(), 2, "{:?}", guard::caught());
}

#[test]
fn a_request_to_loopback_is_not_caught() {
    guard::record();
    support::memory_credentials();
    let (port, seen) = listener("127.0.0.1".parse().expect("an address"));
    get(
        &canoa::network::current(),
        &format!("http://127.0.0.1:{port}/"),
    )
    .expect("answered");
    get(
        &canoa::network::system(),
        &format!("http://localhost:{port}/"),
    )
    .expect("answered");
    assert_eq!(seen.load(Ordering::SeqCst), 2);
    assert!(caught_for(port).is_empty(), "{:?}", guard::caught());
}

#[test]
fn a_proxy_on_loopback_a_test_made_is_kept() {
    guard::record();
    let (port, seen) = listener("127.0.0.1".parse().expect("an address"));
    let mut settings = NetworkSettings::default();
    settings.proxy = ProxyChoice::Proxy(format!("http://127.0.0.1:{port}"));
    let network = canoa::network::from_settings(&settings).expect("a network");
    drop(get(&network, "http://198.51.100.1:81/"));
    assert_eq!(
        seen.load(Ordering::SeqCst),
        1,
        "the stand-in proxy was asked"
    );
    assert!(caught_for(port).is_empty());
}

#[test]
fn a_thread_a_test_started_is_named_when_it_dials() {
    let _alone = ASKERS.lock().unwrap_or_else(PoisonError::into_inner);
    guard::record();
    support::memory_credentials();
    let Some(address) = own_address() else {
        return;
    };
    let (port, seen) = stand_in(address);
    let url = format!("http://{address}:{port}/");
    std::thread::Builder::new()
        .name("a-worker-of-the-test".into())
        .spawn(move || drop(get(&canoa::network::current(), &url)))
        .expect("a thread")
        .join()
        .expect("it ends");
    assert_eq!(seen.load(Ordering::SeqCst), 0);
    let dials = caught_for(port);
    assert_eq!(dials.len(), 1, "{:?}", guard::caught());
    assert_eq!(dials[0].test.as_deref(), Some("a-worker-of-the-test"));
}

/// Dials, in the child process of `the_guard_ends_the_process_at_the_first_dial`; nothing in a run of its own.
#[test]
fn the_dial_of_the_child() {
    if std::env::var_os(CHILD).is_none() {
        return;
    }
    support::memory_credentials();
    let url = "http://203.0.113.7:8080/";
    drop(get(&canoa::network::current(), url));
    std::thread::sleep(std::time::Duration::from_secs(30));
}

#[test]
fn the_guard_ends_the_process_at_the_first_dial_and_says_who() {
    let output = Command::new(std::env::current_exe().expect("this test's program"))
        .args([
            "--exact",
            "the_dial_of_the_child",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(CHILD, "1")
        .env_remove(guard::LOG_VARIABLE)
        .output()
        .expect("runs");
    let text = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "the process went on: {text}");
    assert!(
        text.contains("a test dialled out: CONNECT 203.0.113.7:8080")
            && text.contains("from the thread"),
        "{text}"
    );
}

/// Runs the built `canoa` program on a request that makes it connect to a name that is not loopback through the proxy
/// variables, which name `proxy` (a stand-in on loopback of this test, so nothing leaves the computer). `is_test` is what the
/// environment says of the process: the guard's variable, which a test process sets for itself and its children.
fn program_connects(proxy: u16, is_test: bool, log: &std::path::Path) -> String {
    support::memory_credentials();
    let folder = std::env::temp_dir().join(format!(
        "canoa-dial-guard-program-{}-{is_test}",
        std::process::id()
    ));
    drop(std::fs::create_dir_all(&folder));
    let config = folder.join("canoa.cfg");
    std::fs::write(&config, "").expect("a configuration");
    let request = serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "network/tunnel",
        "params": {"url": "http://not-loopback.example.test:8080/", "seconds": 1}})
    .to_string();
    let mut command = Command::new(env!("CARGO_BIN_EXE_canoa"));
    command
        .args(["control", "--config"])
        .arg(&config)
        .arg(request)
        .env("AGENTIC_PEER_HOME", folder.join("home"))
        .env("GUACARA_NO_REAL_STORE", "1")
        .env(guard::LOG_VARIABLE, log)
        .env_remove("NO_PROXY")
        .env_remove("no_proxy");
    for name in ["ALL_PROXY", "HTTPS_PROXY", "HTTP_PROXY"] {
        command.env(name, format!("http://127.0.0.1:{proxy}"));
    }
    if is_test {
        command.env(guard::TEST_VARIABLE, "1");
    } else {
        command.env_remove(guard::TEST_VARIABLE);
    }
    let output = command.output().expect("runs");
    let text = String::from_utf8_lossy(&output.stderr).into_owned();
    drop(std::fs::remove_dir_all(&folder));
    text
}

#[test]
fn the_program_a_person_runs_connects_as_its_settings_say_and_a_test_s_host_is_refused() {
    let log = std::env::temp_dir().join(format!("canoa-dial-guard-log-{}", std::process::id()));
    drop(std::fs::remove_file(&log));
    // A program started with no word of a test goes where the proxy variables say: the stand-in, which is not the guard.
    let (port, seen) = listener("127.0.0.1".parse().expect("an address"));
    let said = program_connects(port, false, &log);
    assert_eq!(
        seen.load(Ordering::SeqCst),
        1,
        "the stand-in proxy of the test was not asked: {said}"
    );
    assert!(
        !log.exists(),
        "the guard was on in a program: {}",
        std::fs::read_to_string(&log).unwrap_or_default()
    );
    // The same program with the environment of a test goes to the guard, which writes it down and refuses.
    let (port, seen) = listener("127.0.0.1".parse().expect("an address"));
    let said = program_connects(port, true, &log);
    assert_eq!(
        seen.load(Ordering::SeqCst),
        0,
        "a host a test started reached the proxy of its settings: {said}"
    );
    let written = std::fs::read_to_string(&log).unwrap_or_default();
    drop(std::fs::remove_file(&log));
    assert!(
        written.contains("CONNECT not-loopback.example.test:8080"),
        "{written} / {said}"
    );
}

/// The unit that decides what a `no_proxy` entry of a setting may let go direct.
#[test]
fn a_setting_cannot_send_a_real_name_straight_out_past_the_guard() {
    guard::record();
    support::memory_credentials();
    let Some(address) = own_address() else {
        return;
    };
    let (port, seen) = stand_in(address);
    let mut settings = NetworkSettings::default();
    settings.no_proxy = Some(vec![address.to_string(), "*".into(), "127.0.0.1".into()]);
    let network = canoa::network::from_settings(&settings).expect("a network");
    drop(get(&network, &format!("http://{address}:{port}/")));
    assert_eq!(seen.load(Ordering::SeqCst), 0, "went straight out");
    assert_eq!(caught_for(port).len(), 1, "{:?}", guard::caught());
    // What the settings say of a route is still what they say.
    assert!(network.goes_direct(&format!("http://{address}:{port}/")));
    let (loop_port, loop_seen) = listener("127.0.0.1".parse().expect("an address"));
    get(&network, &format!("http://127.0.0.1:{loop_port}/")).expect("answered");
    assert_eq!(loop_seen.load(Ordering::SeqCst), 1);
}

/// A network a test builds from a resolver of its own (no proxy at all) reaches the guard too.
#[test]
fn a_network_made_with_a_resolver_of_the_tests_goes_to_the_guard() {
    guard::record();
    support::memory_credentials();
    let Some(address) = own_address() else {
        return;
    };
    let (port, seen) = stand_in(address);
    let resolver = coqui_syshttp::Resolver::builder()
        .environment(coqui_syshttp::Environment::from_pairs([("PATH", "x")]))
        .system(false)
        .build();
    let network =
        canoa::network::with_resolver(resolver, coqui_syshttp::tls::TlsBuilder::default());
    drop(get(&network, &format!("http://{address}:{port}/")));
    assert_eq!(seen.load(Ordering::SeqCst), 0, "went straight out");
    assert_eq!(caught_for(port).len(), 1, "{:?}", guard::caught());
}

#[test]
fn the_addresses_the_guard_remembers_are_bounded() {
    let _alone = ASKERS.lock().unwrap_or_else(PoisonError::into_inner);
    guard::record();
    let probe = guard::builder(&[]).build();
    for number in 0..2_000 {
        drop(probe.lookup(&format!("http://remembered-{number}.example.test:81/")));
    }
    assert!(
        guard::remembered() <= 256,
        "{} addresses kept",
        guard::remembered()
    );
}

/// A build of the host or of the C ABI that a person runs has nothing of the guard: its features, without those of the
/// dev-dependencies a test build adds, name no `test-guard`. Asked of this machine's target: the other systems' crates are not in an offline copy.
#[test]
fn a_release_build_of_the_host_and_the_library_has_no_guard() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for package in ["canoa-host", "canoa-ffi"] {
        let output = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
            .args(["tree", "--offline", "--locked", "--manifest-path"])
            .arg(root.join("Cargo.toml"))
            .args(["-p", package, "-e", "normal,build,features", "-i", "canoa"])
            .arg("--all-features")
            .output()
            .expect("cargo tree runs");
        let text = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() || text.contains("canoa"),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            text.contains("feature \"network\"") && !text.contains("test-guard"),
            "the build of {package} that a person runs carries the guard, or the question was not asked of it: {text}"
        );
    }
}

/// What a source file may do that opens a connection by a way the guard cannot see (a socket of its own, a name looked up, a
/// program that reads the proxy variables itself), and why that is safe for a test.
const OTHER_WAYS: &[(&str, &str)] = &[
    (
        "crates/canoa-host/src/child.rs",
        "a test's connection to its own listener",
    ),
    (
        "crates/canoa-host/src/control/tunnel.rs",
        "tests connect to their own listeners; the tunnel itself goes through `Network::secure_tunnel`",
    ),
    (
        "crates/canoa-host/src/daemons.rs",
        "probes a daemon's own loopback port",
    ),
    (
        "crates/canoa-host/src/delegate/bridge.rs",
        "a peer's address that does not resolve to loopback is refused before it is dialled",
    ),
    (
        "crates/canoa-host/src/launcher/login.rs",
        "the loopback address of the host being started",
    ),
    (
        "crates/canoa-host/src/network/routes/command.rs",
        "waits for the address a route's program was told to listen on",
    ),
    (
        "crates/canoa-host/src/network/session.rs",
        "the session's own address, which a test points at a stand-in on loopback; the name is looked up (DNS alone is not seen)",
    ),
    (
        "crates/canoa-host/src/network/session/ended.rs",
        "test code: a probe of a listener of its own",
    ),
    (
        "crates/canoa-host/src/portal/instance.rs",
        "looks up the name of a person's host (DNS alone is not seen)",
    ),
    (
        "crates/canoa-host/src/portal_link.rs",
        "the link to the portal's address, which a test points at a listener of its own",
    ),
    (
        "crates/canoa-host/src/profile/hosted/hooks/forward.rs",
        "the host's own loopback socket",
    ),
    (
        "crates/canoa-host/src/provider.rs",
        "refuses an address that is not loopback",
    ),
    (
        "crates/canoa-host/src/worktree.rs",
        "git on a repository of the test's own; a remote reads the proxy variables, which the isolation sets",
    ),
    (
        "crates/canoa/src/loopback.rs",
        "tests connect to the loopback server they started",
    ),
    (
        "crates/canoa/src/loopback/owner.rs",
        "tests connect to the loopback server they started",
    ),
    (
        "extensions/canoa-antigravity/src/usage.rs",
        "a test's connection that wakes its own listener",
    ),
    (
        "extensions/canoa-containers/src/api.rs",
        "the engine's TCP address, a stand-in on loopback in a test",
    ),
    (
        "extensions/canoa-foundry/src/daemon.rs",
        "a direct agent only when the network says the address goes direct, which for a guarded network is loopback",
    ),
    (
        "extensions/canoa-foundry/src/providers.rs",
        "test helper that asks its own gateway on loopback",
    ),
    (
        "extensions/canoa-openai/src/voices.rs",
        "an ignored test fetches the real description with curl, which reads the proxy variables only a process that set them up has",
    ),
    (
        "extensions/canoa-proxy/src/server.rs",
        "the proxy's own upstream connection, a stand-in on loopback in a test",
    ),
];

const OPENERS: &[&str] = &[
    "TcpStream::connect",
    "connect_timeout(",
    "UdpSocket::",
    "to_socket_addrs",
    "ureq::Agent::new",
    "Agent::new_with_config",
    "ureq::get(",
    "ureq::post(",
    "reqwest::Client",
    "reqwest::blocking",
    "Command::new(\"curl\")",
    "Command::new(\"git\")",
    "Command::new(\"npm\")",
    "Command::new(\"pip\")",
];

fn sources(folder: &std::path::Path, found: &mut Vec<std::path::PathBuf>) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            sources(&path, found);
            continue;
        }
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned());
        let name = name.unwrap_or_default();
        let test_file = name == "tests.rs" || name.ends_with("_tests.rs") || name == "standins.rs";
        if name.ends_with(".rs") && !test_file {
            found.push(path);
        }
    }
}

#[test]
fn the_places_that_open_a_connection_by_a_way_the_guard_cannot_see_are_listed() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    for group in ["crates", "extensions"] {
        let Ok(crates) = std::fs::read_dir(root.join(group)) else {
            continue;
        };
        for each in crates.flatten() {
            sources(&each.path().join("src"), &mut files);
        }
    }
    let mut hits = std::collections::BTreeMap::<String, String>::new();
    for file in files {
        let relative = file
            .strip_prefix(&root)
            .unwrap_or(&file)
            .to_string_lossy()
            .replace('\\', "/")
            .replace("/../..", "");
        let relative = relative.trim_start_matches("../").to_owned();
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        for (number, line) in text.lines().enumerate() {
            if line.trim_start().starts_with("//") {
                continue;
            }
            if let Some(opener) = OPENERS.iter().find(|opener| line.contains(**opener)) {
                hits.entry(relative.clone())
                    .or_insert_with(|| format!("line {}: {opener}", number + 1));
            }
        }
    }
    let unlisted: Vec<_> = hits
        .iter()
        .filter(|(file, _)| !OTHER_WAYS.iter().any(|(listed, _)| file.ends_with(listed)))
        .collect();
    assert!(
        unlisted.is_empty(),
        "a place opens a connection the guard cannot see; make it go through `Network`, or list it with its reason: {unlisted:?}"
    );
    let stale: Vec<_> = OTHER_WAYS
        .iter()
        .filter(|(listed, _)| !hits.keys().any(|file| file.ends_with(listed)))
        .map(|(listed, _)| *listed)
        .collect();
    assert!(stale.is_empty(), "listed and no longer there: {stale:?}");
}

/// The tests whose settings name a PAC script. The guard does not see what a script answers (its answer is the test's own), so each
/// is listed here with why none of them dials: the scripts send a name to a proxy or a SOCKS server on loopback that the test
/// started, and answer `DIRECT` only for names under `.test` or `.example`, which never resolve.
const PAC_USERS: &[&str] = &[
    "crates/canoa-host/src/network/routes/tests.rs",
    "crates/canoa-host/src/network/session/tests.rs",
    "crates/canoa-host/src/network/tests.rs",
];

#[test]
fn the_pac_scripts_of_the_tests_name_a_proxy_a_test_started_and_names_that_never_resolve() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut users = Vec::new();
    let mut found = Vec::new();
    for group in ["crates", "extensions"] {
        let Ok(crates) = std::fs::read_dir(root.join(group)) else {
            continue;
        };
        for each in crates.flatten() {
            let mut files = Vec::new();
            all_rust_files(&each.path(), &mut files);
            for file in files {
                let text = std::fs::read_to_string(&file).unwrap_or_default();
                let relative = file
                    .strip_prefix(&root)
                    .unwrap_or(&file)
                    .to_string_lossy()
                    .replace('\\', "/")
                    .replace("/../..", "");
                let relative = relative.trim_start_matches("../").to_owned();
                for line in text.lines().filter(|line| {
                    line.contains("FindProxyForURL") && line.trim_start().starts_with('"')
                }) {
                    if !users.contains(&relative) {
                        users.push(relative.clone());
                    }
                    found.push(line.to_owned());
                }
            }
        }
    }
    users.sort();
    assert_eq!(
        users, PAC_USERS,
        "a test names a PAC script the guard does not see: make its proxy one on loopback and list the file"
    );
    assert_eq!(found.len(), 5, "the scripts are the five known ones");
    for line in &found {
        // A proxy or SOCKS server is a `{}` the test fills with the address of a listener of its own on loopback, or a name
        // under `.example` that is only asked about; a name that is compared or answered `DIRECT` is under `.test` or `.example`.
        for quoted in line.split('\'').skip(1).step_by(2) {
            if quoted.starts_with("PROXY ") || quoted.starts_with("SOCKS5 ") || quoted == "DIRECT" {
                let target = quoted.split_whitespace().nth(1).unwrap_or("{}");
                assert!(
                    target == "{}" || target.contains(".example:"),
                    "a script names a proxy that is not a stand-in: {line}"
                );
            } else {
                assert!(
                    quoted.ends_with(".test") || quoted.ends_with(".example"),
                    "a script compares a name that can resolve: {line}"
                );
            }
        }
        for target in line.split("PROXY ").skip(1) {
            let target = target.split([';', '"', '\'']).next().unwrap_or("").trim();
            assert!(
                target.starts_with('{') || target.contains(".example:"),
                "a script names a proxy that is not a stand-in: {line}"
            );
        }
    }
}

fn all_rust_files(folder: &std::path::Path, found: &mut Vec<std::path::PathBuf>) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if path.file_name().is_some_and(|name| name != "target") {
                all_rust_files(&path, found);
            }
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            found.push(path);
        }
    }
}
