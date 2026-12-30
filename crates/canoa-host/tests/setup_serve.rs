//! `canoa serve` announces ready without waiting for slow setup checks or the default route, and reports unmet setup
//! asynchronously through the watcher.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

mod linked;
mod support;

use std::io::{BufRead as _, BufReader};
use std::process::Stdio;
use std::sync::{Mutex, PoisonError, mpsc};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use sha2::Digest as _;
use support::{Scratch, WAIT, example, host_command, quoted};

/// Process-wide route tests in this binary share `STATE` and `Network::current()`, so they run one at a time.
static ROUTE_LOCK: Mutex<()> = Mutex::new(());

/// A secret no store holds: the proxy extension is told to log in to its upstream with it.
const MISSING: &str = "canoa_test_setup_serve_upstream_pw_not_held";

fn startup_host() -> std::process::Command {
    #[allow(unused_mut)]
    let mut command = host_command();
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

fn identity() -> cabuya::auth::Identity {
    cabuya::auth::Identity::generate(cabuya::auth::Method::Noise).expect("a key")
}

fn trust(scratch: &Scratch) -> coqui_peer_webcrypto::TrustStore {
    canoa_host::Home::at(&scratch.0).store()
}

/// The lines `serve` prints until `stop` returns true, for a canoa.cfg of `config`.
fn lines_until(name: &str, config: &str, stop: impl Fn(&[Value]) -> bool) -> Vec<Value> {
    let scratch = Scratch::new();
    let path = scratch.0.join("canoa.cfg");
    std::fs::write(&path, config).expect("written");
    let mut stays = startup_host()
        .args(["serve", "--allow-empty", "--until-stdin-closes", "--config"])
        .arg(&path)
        .env("AGENTIC_PEER_HOME", scratch.0.join("home"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("it starts");
    let out = stays.stdout.take().expect("its output");
    let (send, receive) = mpsc::channel();
    let reader = std::thread::spawn(move || {
        for line in BufReader::new(out).lines().map_while(Result::ok) {
            if send.send(line).is_err() {
                break;
            }
        }
    });
    let until = Instant::now() + WAIT;
    let mut lines = Vec::new();
    while let Some(left) = until.checked_duration_since(Instant::now()) {
        let Ok(line) = receive.recv_timeout(left) else {
            break;
        };
        let value: Value = serde_json::from_str(&line).expect("one JSON object per line");
        lines.push(value);
        if stop(&lines) {
            break;
        }
    }
    drop(stays.stdin.take());
    let _ = stays.wait();
    let _ = reader.join();
    assert!(
        stop(&lines),
        "{name}: expected lines did not arrive: {lines:?}"
    );
    lines
}

#[test]
fn an_unmet_need_is_said_after_ready_and_the_host_serves_anyway() {
    let lines = lines_until(
        "unmet",
        &format!(
            "[ext.proxy]\nenabled = true\nupstream = \"corp.example:8080\"\nupstream_user = \"svc\"\nupstream_password_secret = \"{MISSING}\"\n"
        ),
        |lines| {
            lines.iter().any(|line| line["ready"] == true)
                && lines.iter().any(|line| line.get("setup").is_some())
        },
    );
    let ready = lines
        .iter()
        .position(|line| line["ready"] == true)
        .expect("a ready line");
    let setup = lines
        .iter()
        .position(|line| line.get("setup").is_some())
        .expect("a setup line");
    assert!(ready < setup, "{lines:?}");
    assert_eq!(
        lines[setup],
        json!({"setup": {"phase": "needed", "unmet": ["proxy.upstream_password"]}})
    );
}

#[test]
fn a_host_with_nothing_to_set_up_prints_no_setup_line() {
    let lines = lines_until("none", "", |lines| {
        lines.iter().any(|line| line["ready"] == true)
    });
    assert!(
        lines.iter().all(|line| line.get("setup").is_none()),
        "{lines:?}"
    );
    assert_eq!(lines.last().expect("ready")["ready"], true);
}

#[test]
fn startup_does_not_wait_for_the_default_route_or_a_secret_store() {
    let file = example("startup_standin", true);
    let digest = data_encoding::HEXLOWER.encode(&sha2::Sha256::digest(
        std::fs::read(&file).expect("the fixture library"),
    ));
    let library = quoted(&file.display().to_string());
    let measuring = std::env::var_os("CANOA_MEASURE_STARTUP").is_some();
    let cutoff = if measuring {
        Duration::from_secs(5)
    } else {
        WAIT
    };
    let mut failures = Vec::new();
    for (scenario, route_hangs, secret_hangs) in [
        ("all answer", false, false),
        ("route never opens", true, false),
        ("secret store never answers", false, true),
    ] {
        let scratch = Scratch::new();
        let config = scratch.0.join("canoa.cfg");
        let home = scratch.0.join("home");
        let route_called = scratch.0.join("route-called");
        let vault_called = scratch.0.join("vault-called");
        std::fs::write(
            &config,
            format!(
                r#"
[host.control]
listen = "127.0.0.1:0"

[host.extensions.startup]
library = {library}
provider = "startup_fixture"
sha256 = "{digest}"

[network]
route = "startup"
open_seconds = 2

[network.routes.startup]
provider = "startup_route"
settings = {{ hang = {route_hangs}, started = {} }}

[secrets.providers.startup]
provider = "startup_vault"
hang = {secret_hangs}
started = {}
"#,
                quoted(&route_called.display().to_string()),
                quoted(&vault_called.display().to_string()),
            ),
        )
        .expect("a config");
        let diagnostics = scratch.0.join("startup.log");
        let err = std::fs::File::create(&diagnostics).expect("a log");
        let started = Instant::now();
        let mut host = startup_host()
            .args(["serve", "--allow-empty", "--until-stdin-closes"])
            .env("CANOA_CONFIG", &config)
            .env("AGENTIC_PEER_HOME", &home)
            .env(canoa::brand::LOG, "canoa_host=debug")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::from(err))
            .spawn()
            .expect("the host starts");
        let output = host.stdout.take().expect("its output");
        let (send, receive) = mpsc::channel();
        let reader = std::thread::spawn(move || {
            for line in BufReader::new(output).lines().map_while(Result::ok) {
                if send.send((started.elapsed(), line)).is_err() {
                    break;
                }
            }
        });
        let mut ready = None;
        while let Some(left) = cutoff.checked_sub(started.elapsed()) {
            let Ok((elapsed, line)) = receive.recv_timeout(left) else {
                break;
            };
            if serde_json::from_str::<Value>(&line).is_ok_and(|line| line["ready"] == true) {
                ready = Some(elapsed);
                break;
            }
        }
        if ready.is_some() {
            while started.elapsed() < cutoff && !(route_called.exists() && vault_called.exists()) {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        let observed = started.elapsed();
        if ready.is_none() && host.try_wait().expect("host status").is_none() {
            host.kill().expect("stop the timed-out host");
        }
        drop(host.stdin.take());
        let status = host.wait().expect("the host exits");
        reader.join().expect("the output is drained");
        let diagnostics = std::fs::read_to_string(diagnostics).expect("the log");
        eprintln!("{scenario}: ready {ready:?}, observed {observed:?}, exit {status}");
        for line in diagnostics
            .lines()
            .filter(|line| line.contains("startup") || line.contains("did not open"))
        {
            eprintln!("{line}");
        }
        assert!(
            route_called.exists(),
            "{scenario}: the route was never called"
        );
        if !route_hangs || ready.is_some() {
            assert!(
                vault_called.exists(),
                "{scenario}: the vault was never called"
            );
        }
        assert!(
            diagnostics.contains("startup configuration read")
                && diagnostics.contains("startup host bound")
                && diagnostics.contains("startup ready printed"),
            "{scenario}: missing startup step times in debug log:\n{diagnostics}"
        );
        if ready.is_none() {
            failures.push(scenario);
        }
    }
    assert!(
        failures.is_empty(),
        "startup did not reach ready and both stand-ins: {failures:?}"
    );
}

/// The route is opened on a thread of its own, which must find the host's secret store already named.
#[test]
fn a_default_route_opens_with_a_password_the_hosts_store_holds() {
    use std::io::Write as _;

    let scratch = Scratch::new();
    let config = scratch.0.join("canoa.cfg");
    let home = scratch.0.join("home");
    std::fs::write(
        &config,
        "[secrets]\naccounts = \"file\"\n\n\
         [ext.proxy]\nenabled = true\nupstream = \"corp.example:8080\"\nupstream_user = \"svc\"\n\
         upstream_password_secret = \"corp_pw\"\n\n\
         [network]\nroute = \"corp\"\n\n\
         [network.routes.corp]\nprovider = \"manual\"\n\
         settings = { https_proxy = \"127.0.0.1:9\", user = \"svc\", password_secret = \"corp_pw\" }\n",
    )
    .expect("a config");

    let mut keeps = startup_host()
        .args(["setup", "proxy.upstream_password", "--config"])
        .arg(&config)
        .env("AGENTIC_PEER_HOME", &home)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("it starts");
    keeps
        .stdin
        .take()
        .expect("its input")
        .write_all(b"a test password\n")
        .expect("written");
    let kept = keeps.wait_with_output().expect("it ends");
    assert!(
        kept.status.success(),
        "{}",
        String::from_utf8_lossy(&kept.stderr)
    );

    let said = until_the_default_route_ends(&config, &home);
    assert!(
        said.last()
            .is_some_and(|line| line.contains("startup default route open ")),
        "{said:#?}"
    );
}

/// What `serve` logs up to the line that says how opening the default route ended.
fn until_the_default_route_ends(config: &std::path::Path, home: &std::path::Path) -> Vec<String> {
    let mut host = startup_host()
        .args(["serve", "--allow-empty", "--until-stdin-closes", "--config"])
        .arg(config)
        .env("AGENTIC_PEER_HOME", home)
        .env(canoa::brand::LOG, "canoa_host=debug")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the host starts");
    let log = host.stderr.take().expect("its log");
    let (send, receive) = mpsc::channel();
    let reader = std::thread::spawn(move || {
        for line in BufReader::new(log).lines().map_while(Result::ok) {
            let _ = send.send(line);
        }
    });
    let until = Instant::now() + WAIT;
    let mut said = Vec::new();
    while let Some(left) = until.checked_duration_since(Instant::now()) {
        let Ok(line) = receive.recv_timeout(left) else {
            break;
        };
        let ended = line.contains("startup default route open ") || line.contains("did not open");
        said.push(line);
        if ended {
            break;
        }
    }
    drop(host.stdin.take());
    let _ = host.wait();
    let _ = reader.join();
    said
}

/// A store has no bound on how long it takes to answer, so the opening of a route that names a secret of it has one.
#[test]
fn a_default_route_whose_secret_store_never_answers_is_refused() {
    let file = example("startup_standin", true);
    let digest = data_encoding::HEXLOWER.encode(&sha2::Sha256::digest(
        std::fs::read(&file).expect("the fixture library"),
    ));
    let library = quoted(&file.display().to_string());
    let scratch = Scratch::new();
    let config = scratch.0.join("canoa.cfg");
    std::fs::write(
        &config,
        format!(
            r#"
[host.extensions.startup]
library = {library}
provider = "startup_fixture"
sha256 = "{digest}"

[secrets]
accounts = "startup"

[secrets.providers.startup]
provider = "startup_vault"
hang = true

[network]
route = "corp"
open_seconds = 1

[network.routes.corp]
provider = "manual"
settings = {{ https_proxy = "127.0.0.1:9", user = "svc", password_secret = "corp_pw" }}
"#
        ),
    )
    .expect("a config");
    let said = until_the_default_route_ends(&config, &scratch.0.join("home"));
    assert!(
        said.last().is_some_and(|line| line.contains("did not open")
            && line.contains("it did not open within 1 seconds")),
        "{said:#?}"
    );
}

#[test]
fn a_default_route_nothing_defines_stops_the_start() {
    let scratch = Scratch::new();
    let config = scratch.0.join("canoa.cfg");
    std::fs::write(&config, "[network]\nroute = \"no-such-route\"\n").expect("a config");
    let ended = startup_host()
        .args(["serve", "--allow-empty", "--until-stdin-closes", "--config"])
        .arg(&config)
        .env("AGENTIC_PEER_HOME", scratch.0.join("home"))
        .stdin(Stdio::null())
        .output()
        .expect("it runs");
    assert!(!ended.status.success(), "{ended:?}");
    let why = String::from_utf8_lossy(&ended.stderr);
    assert!(why.contains("no-such-route"), "{why}");
}

/// Two hosts in one process, the second's default route still opening: stopping the first gives up nothing of the second's.
#[test]
fn stopping_one_host_leaves_the_route_another_is_opening() {
    let _serial = ROUTE_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    let (library, digest) = startup_fixture();
    let first = Scratch::new();
    let older = bind_with_file(&first, "[host.control]\nlisten = \"127.0.0.1:0\"\n");
    let second = Scratch::new();
    let release = second.0.join("release");
    let newer = bind_with_file(
        &second,
        &format!(
            r#"
[host.control]
listen = "127.0.0.1:0"

[host.extensions.startup]
library = {library}
provider = "startup_fixture"
sha256 = "{digest}"

[network]
route = "corp"
open_seconds = 300

[network.routes.corp]
provider = "startup_route"
settings = {{ release = {} }}
"#,
            quoted(&release.display().to_string()),
        ),
    );

    older.stopper().stop();
    std::fs::write(&release, b"open").expect("released");

    assert_eq!(canoa::network::Network::current().refusal(), None);
    newer.stopper().stop();
}

/// Two hosts of one process starting at once leave its network open: the first is held where it makes its route while the
/// second starts, and the process waits for whichever routes are installed last.
#[test]
fn two_hosts_starting_at_once_leave_the_network_open() {
    let _serial = ROUTE_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    let (library, digest) = startup_fixture();
    let first = Scratch::new();
    let (making, made) = (first.0.join("making"), first.0.join("made"));
    let config = format!(
        r#"
[host.control]
listen = "127.0.0.1:0"

[host.extensions.startup]
library = {library}
provider = "startup_fixture"
sha256 = "{digest}"

[network]
route = "corp"
open_seconds = 300

[network.routes.corp]
provider = "startup_route"
settings = {{ making = {}, made = {} }}
"#,
        quoted(&making.display().to_string()),
        quoted(&made.display().to_string()),
    );
    let second = Scratch::new();
    let (held, other) = std::thread::scope(|scope| {
        let starting = scope.spawn(|| bind_with_file(&first, &config));
        let until = Instant::now() + WAIT;
        while !making.exists() {
            assert!(Instant::now() < until, "the first host makes its route");
            std::thread::sleep(Duration::from_millis(10));
        }
        let other = bind_with_file(&second, "[host.control]\nlisten = \"127.0.0.1:0\"\n");
        std::fs::write(&made, b"made").expect("made");
        (starting.join().expect("bound"), other)
    });

    assert_eq!(canoa::network::Network::current().refusal(), None);
    held.stopper().stop();
    other.stopper().stop();
}

#[test]
fn a_request_before_the_default_route_opens_waits_or_is_refused() {
    let _serial = ROUTE_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    use std::io::Write as _;
    use std::net::TcpListener;

    let file = example("startup_standin", true);
    let digest = data_encoding::HEXLOWER.encode(&sha2::Sha256::digest(
        std::fs::read(&file).expect("the fixture library"),
    ));
    let library = quoted(&file.display().to_string());

    // 1. A route that opens only when the test releases it: Serving::bind returns while it is still shut, and a request
    //    made meanwhile waits for it and leaves through its proxy rather than falling back to the system's network.
    let listener = TcpListener::bind("127.0.0.1:0").expect("stand-in proxy listener");
    let proxy_addr = listener.local_addr().expect("proxy addr");
    let (hit_tx, hit_rx) = mpsc::channel();
    let proxy_thread = std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let _ = hit_tx.send(true);
            let _ = stream.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n");
        }
    });
    let delayed_scratch = Scratch::new();
    let release = delayed_scratch.0.join("release");
    let release_setting = quoted(&release.display().to_string());
    let delayed_config = canoa_host::Config::from_str_in(
        &format!(
            r#"
[host.control]
listen = "127.0.0.1:0"

[host.extensions.startup]
library = {library}
provider = "startup_fixture"
sha256 = "{digest}"

[network]
route = "startup"
open_seconds = 60

[network.routes.startup]
provider = "startup_route"
settings = {{ release = {release_setting}, proxy = "http://{proxy_addr}" }}
"#
        ),
        &delayed_scratch.0,
    )
    .expect("delayed config");
    let options = canoa_host::ServeOptions::new(support::host_binary())
        .with_nothing_to_serve(true)
        .with_state_dir(delayed_scratch.0.join("home"));
    let serving = canoa_host::Serving::bind(
        &delayed_config,
        identity(),
        trust(&delayed_scratch),
        &options,
    )
    .expect("delayed bind succeeds immediately");
    assert!(
        canoa::network::Network::try_current().is_none(),
        "bind returned with the route still shut"
    );
    let releasing = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        std::fs::write(release, b"open").expect("released");
    });
    let network = canoa::network::Network::current();
    releasing.join().expect("released");
    let vars = network
        .try_child_variables(&["https://delayed.example.test".to_owned()])
        .expect("opened route gives proxy variables");
    assert!(
        vars.iter()
            .any(|(_, value)| value.contains(&proxy_addr.to_string())),
        "expected delayed route proxy {proxy_addr}, got {vars:?}"
    );
    let _ = network.tunnel("https://delayed.example.test:443");
    assert_eq!(
        hit_rx.recv_timeout(Duration::from_secs(2)),
        Ok(true),
        "request must leave through the delayed route's proxy"
    );
    let _ = proxy_thread.join();
    serving.stopper().stop();

    // 2. A route that never opens: Serving::bind returns before open_seconds is up, and a request made
    //    meanwhile waits for it and is refused naming the route rather than falling back to system.
    let hang_scratch = Scratch::new();
    let hang_config = canoa_host::Config::from_str_in(
        &format!(
            r#"
[host.control]
listen = "127.0.0.1:0"

[host.extensions.startup]
library = {library}
provider = "startup_fixture"
sha256 = "{digest}"

[network]
route = "startup"
open_seconds = 15

[network.routes.startup]
provider = "startup_route"
settings = {{ hang = true }}
"#
        ),
        &hang_scratch.0,
    )
    .expect("hang config");
    let hang_options = canoa_host::ServeOptions::new(support::host_binary())
        .with_nothing_to_serve(true)
        .with_state_dir(hang_scratch.0.join("home"));
    let hang_serving = canoa_host::Serving::bind(
        &hang_config,
        identity(),
        trust(&hang_scratch),
        &hang_options,
    )
    .expect("hanging route bind succeeds immediately");
    assert!(
        canoa::network::Network::try_current().is_none(),
        "bind returned before the route was given up on"
    );
    let refused_network = canoa::network::Network::current();
    let why = refused_network
        .tunnel("https://blocked.example.test:443")
        .map(|_| ())
        .expect_err("hanging default route must refuse requests")
        .to_string();
    assert!(why.contains("route startup"), "{why}");
    assert!(
        refused_network
            .try_child_variables(&["https://blocked.example.test".to_owned()])
            .is_err()
    );
    hang_serving.stopper().stop();
}

fn startup_fixture() -> (String, String) {
    let file = example("startup_standin", true);
    let digest = data_encoding::HEXLOWER.encode(&sha2::Sha256::digest(
        std::fs::read(&file).expect("the fixture library"),
    ));
    let library = quoted(&file.display().to_string());
    (library, digest)
}

fn control_call(link: &canoa_host::Link, id: u64, method: &str, params: Value) -> Value {
    linked::send(
        link,
        &json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}),
    );
    loop {
        let message = linked::next(link).expect("an answer");
        if message.get("id").and_then(Value::as_u64) == Some(id) {
            return message;
        }
    }
}

fn bind_with_file(scratch: &Scratch, text: &str) -> canoa_host::Serving {
    let config_path = scratch.0.join("canoa.cfg");
    std::fs::write(&config_path, text).expect("config written");
    let layers = canoa_host::config::Layers::from_files(vec![config_path.clone()]);
    let config = canoa_host::Config::load_layers(&layers).expect("config parses");
    let options = canoa_host::ServeOptions::new(support::host_binary())
        .with_nothing_to_serve(true)
        .with_config_file(&config_path)
        .with_account_layers(layers)
        .with_state_dir(scratch.0.join("home"));
    canoa_host::Serving::bind(&config, identity(), trust(scratch), &options)
        .expect("bind succeeds without waiting for the default route")
}

/// What a host keeps a named secret as in a store: the password `pw`.
const STORED: &str =
    r#"{"revision":1,"expires_at":null,"needs_sign_in":false,"credentials":{"value":"pw"}}"#;

/// A store that asks the network while the route opens is answered by the system's: it does not wait for the very route
/// that waits for it.
#[test]
fn a_secret_store_that_needs_the_network_does_not_wait_for_the_route_it_is_opening() {
    let _guard = ROUTE_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    let (library, digest) = startup_fixture();
    let (address, asked) = proxy_listener();
    let scratch = Scratch::new();
    let secret = scratch.0.join("secret");
    std::fs::write(&secret, STORED).expect("the secret");
    let config = scratch.0.join("canoa.cfg");
    std::fs::write(
        &config,
        format!(
            r#"
[host.extensions.startup]
library = {library}
provider = "startup_fixture"
sha256 = "{digest}"

[secrets]
accounts = "startup"

[secrets.providers.startup]
provider = "startup_vault"
secret_file = {}
fetch = "http://{address}/"

[network]
route = "corp"
open_seconds = 30

[network.routes.corp]
provider = "manual"
settings = {{ https_proxy = "127.0.0.1:9", user = "svc", password_secret = "corp_pw" }}
"#,
            quoted(&secret.display().to_string()),
        ),
    )
    .expect("a config");
    let started = Instant::now();
    let said = until_the_default_route_ends(&config, &scratch.0.join("home"));
    assert!(
        said.last()
            .is_some_and(|line| line.contains("startup default route open ")),
        "{said:#?}"
    );
    assert!(asked.try_recv().is_ok(), "the store asked the network");
    assert!(
        started.elapsed() < Duration::from_secs(15),
        "{:?}",
        started.elapsed()
    );
}

fn proxy_listener() -> (std::net::SocketAddr, mpsc::Receiver<bool>) {
    use std::io::{BufRead as _, BufReader, Write as _};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("proxy listener");
    let addr = listener.local_addr().expect("proxy addr");
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let _ = tx.send(true);
            // The request is read whole first: closing on unread bytes resets the connection, and the answer is lost.
            let mut request = BufReader::new(stream);
            let mut line = String::new();
            while request.read_line(&mut line).is_ok_and(|read| read > 0) && line != "\r\n" {
                line.clear();
            }
            let _ = request
                .get_mut()
                .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n");
        }
    });
    (addr, rx)
}

fn route_row(listed: &Value, name: &str) -> Value {
    listed["result"]["routes"]
        .as_array()
        .expect("routes list")
        .iter()
        .find(|row| row["name"] == name)
        .cloned()
        .unwrap_or_else(|| panic!("no route {name} in {listed}"))
}

#[test]
fn a_default_route_that_fails_on_wake_retries_by_itself_and_recovers_without_restart() {
    let _serial = ROUTE_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    let (library, digest) = startup_fixture();
    let (proxy_addr, hit_rx) = proxy_listener();
    let scratch = Scratch::new();
    let vpn_up = scratch.0.join("vpn-up");
    let attempts = scratch.0.join("attempts.txt");
    let serving = bind_with_file(
        &scratch,
        &format!(
            r#"
[host.control]
listen = "127.0.0.1:0"

[host.extensions.startup]
library = {library}
provider = "startup_fixture"
sha256 = "{digest}"

[network]
route = "corp"
open_seconds = 5

[network.routes.corp]
provider = "startup_route"
settings = {{ fail_until = {}, attempts = {}, proxy = "http://{proxy_addr}" }}
"#,
            quoted(&vpn_up.display().to_string()),
            quoted(&attempts.display().to_string()),
        ),
    );

    // 1. Before the VPN is up, the default route fails and refuses in one plain sentence saying why and that Canoa keeps trying.
    let refused = canoa::network::Network::current();
    let why = refused
        .tunnel("https://wake.example.test:443")
        .map(|_| ())
        .expect_err("refused while VPN is down")
        .to_string();
    assert!(
        why.contains("route corp") && why.contains("vpn is not up") && why.contains("keeps trying"),
        "expected plain refusal saying why and that Canoa keeps trying, got: {why}"
    );

    let control = serving.local().open("@control").expect("control link");
    let listed = control_call(&control, 1, "routes/list", json!({}));
    let corp = route_row(&listed, "corp");
    assert_eq!(corp["leases"], 0, "{corp}");
    let state_text = corp["state"].as_str().unwrap_or_default();
    assert!(
        state_text.contains("vpn is not up") && state_text.contains("keeps trying"),
        "routes/list state should match host refusal: {corp}"
    );
    assert!(
        corp["problems"]
            .as_array()
            .is_some_and(|problems| problems.iter().any(|p| p
                .as_str()
                .is_some_and(|s| s.contains("vpn is not up") && s.contains("keeps trying")))),
        "routes/list problems should report host refusal: {corp}"
    );

    // 2. The VPN comes up while the host is paused between retries. While the host still refuses, routes/test must not claim it works.
    std::fs::write(&vpn_up, b"up").expect("vpn comes up");
    let refuses = || canoa::network::Network::current().refusal().is_some();
    if refuses() {
        let tried = control_call(
            &control,
            2,
            "routes/test",
            json!({"name": "corp", "url": "https://wake.example.test"}),
        );
        // The host's own retry may have opened the route meanwhile, and then it does work.
        if refuses() {
            assert_eq!(
                tried["result"]["ok"], false,
                "routes/test must not claim ok while the host refuses: {tried}"
            );
            assert!(
                tried["result"]["why"]
                    .as_str()
                    .is_some_and(|s| s.contains("keeps trying")),
                "{tried}"
            );
        }
    }

    // 3. Without any restart or manual action, the host's own retry opens the route and requests go through.
    let deadline = Instant::now() + Duration::from_secs(10);
    while canoa::network::Network::current().refusal().is_some() {
        assert!(
            Instant::now() < deadline,
            "the host never retried and opened the default route after VPN came up"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    let open = canoa::network::Network::current();
    let _ = open.tunnel("https://wake.example.test:443");
    assert_eq!(
        hit_rx.recv_timeout(Duration::from_secs(2)),
        Ok(true),
        "request must go through the recovered default route"
    );

    let listed_after = control_call(&control, 3, "routes/list", json!({}));
    let corp_after = route_row(&listed_after, "corp");
    assert!(
        corp_after["leases"].as_u64().unwrap_or(0) >= 1,
        "{corp_after}"
    );
    assert_eq!(corp_after["problems"], json!([]), "{corp_after}");
    let tried_after = control_call(
        &control,
        4,
        "routes/test",
        json!({"name": "corp", "url": "https://wake.example.test"}),
    );
    assert_eq!(tried_after["result"]["ok"], true, "{tried_after}");

    let count = std::fs::read_to_string(&attempts)
        .unwrap_or_default()
        .lines()
        .count();
    assert!(
        (2..=6).contains(&count),
        "expected a few bounded attempts (no busy loop), got {count}"
    );
    drop(control);
    serving.stopper().stop();
}

#[test]
fn a_default_route_retries_at_once_when_its_secret_store_is_unlocked() {
    let _serial = ROUTE_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    let (library, digest) = startup_fixture();
    let (proxy_addr, hit_rx) = proxy_listener();
    let scratch = Scratch::new();
    let secret_file = scratch.0.join("vault-unlocked");
    let serving = bind_with_file(
        &scratch,
        &format!(
            r#"
[host.control]
listen = "127.0.0.1:0"

[host.extensions.startup]
library = {library}
provider = "startup_fixture"
sha256 = "{digest}"

[secrets]
accounts = "startup"

[secrets.providers.startup]
provider = "startup_vault"
secret_file = {}

[network]
route = "corp"
open_seconds = 5

[network.routes.corp]
provider = "manual"
settings = {{ https_proxy = "http://{proxy_addr}", user = "svc", password_secret = "corp_pw" }}
"#,
            quoted(&secret_file.display().to_string()),
        ),
    );
    let refused = canoa::network::Network::current();
    assert!(
        refused
            .refusal()
            .is_some_and(|why| why.contains("corp_pw") && why.contains("keeps trying")),
        "expected refusal naming corp_pw while store is locked, got: {:?}",
        refused.refusal()
    );
    // Let the retry thread enter its backoff pause, then unlock the store via setup/submit.
    let control = serving.local().open("@control").expect("control link");
    let unlocked = control_call(
        &control,
        1,
        "setup/submit",
        // The stand-in's unlock writes what it is given, and its store answers with that.
        json!({"need": "canoa.unlock.startup", "values": {"value": STORED}}),
    );
    assert!(
        unlocked.get("error").is_none(),
        "setup/submit unlock failed: {unlocked}"
    );
    let started = Instant::now();
    while canoa::network::Network::current().refusal().is_some() {
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "unlocking the store did not retry the default route at once"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = canoa::network::Network::current().tunnel("https://unlocked.example.test:443");
    assert_eq!(hit_rx.recv_timeout(Duration::from_secs(2)), Ok(true));
    drop(control);
    serving.stopper().stop();
}

#[test]
fn a_default_route_retries_at_once_when_its_definition_is_saved() {
    let _serial = ROUTE_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    let (library, digest) = startup_fixture();
    let (proxy_addr, hit_rx) = proxy_listener();
    let scratch = Scratch::new();
    let never_up = scratch.0.join("never-up");
    let serving = bind_with_file(
        &scratch,
        &format!(
            r#"
[host.control]
listen = "127.0.0.1:0"

[host.extensions.startup]
library = {library}
provider = "startup_fixture"
sha256 = "{digest}"

[network]
route = "corp"
open_seconds = 5

[network.routes.corp]
provider = "startup_route"
settings = {{ fail_until = {} }}
"#,
            quoted(&never_up.display().to_string()),
        ),
    );
    let refused = canoa::network::Network::current();
    assert!(
        refused
            .refusal()
            .is_some_and(|why| why.contains("vpn is not up") && why.contains("keeps trying")),
        "{:?}",
        refused.refusal()
    );
    let control = serving.local().open("@control").expect("control link");
    let saved = control_call(
        &control,
        1,
        "routes/set",
        json!({
            "name": "corp",
            "provider": "startup_route",
            "settings": {"proxy": format!("http://{proxy_addr}")}
        }),
    );
    assert!(saved.get("error").is_none(), "routes/set failed: {saved}");
    assert_eq!(
        saved["result"]["restart"], false,
        "a host still trying its route needs no restart to take it: {saved}"
    );
    let started = Instant::now();
    while canoa::network::Network::current().refusal().is_some() {
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "saving the route definition did not retry the default route at once"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = canoa::network::Network::current().tunnel("https://saved.example.test:443");
    assert_eq!(hit_rx.recv_timeout(Duration::from_secs(2)), Ok(true));
    drop(control);
    serving.stopper().stop();
}

#[test]
fn a_default_route_that_opens_after_the_limit_is_taken_into_use() {
    let _serial = ROUTE_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    let (library, digest) = startup_fixture();
    let (proxy_addr, hit_rx) = proxy_listener();
    let scratch = Scratch::new();
    let release = scratch.0.join("release-late");
    let attempts = scratch.0.join("late-attempts.txt");
    let serving = bind_with_file(
        &scratch,
        &format!(
            r#"
[host.control]
listen = "127.0.0.1:0"

[host.extensions.startup]
library = {library}
provider = "startup_fixture"
sha256 = "{digest}"

[network]
route = "corp"
open_seconds = 1

[network.routes.corp]
provider = "startup_route"
settings = {{ release = {}, attempts = {}, proxy = "http://{proxy_addr}" }}
"#,
            quoted(&release.display().to_string()),
            quoted(&attempts.display().to_string()),
        ),
    );

    // Wait past open_seconds: the host refuses so callers are not held forever.
    let refused = canoa::network::Network::current();
    assert!(
        refused
            .refusal()
            .is_some_and(|why| why.contains("route corp")
                && why.contains("1 seconds")
                && why.contains("keeps trying")),
        "expected timeout refusal, got: {:?}",
        refused.refusal()
    );
    let control = serving.local().open("@control").expect("control link");
    let before = route_row(&control_call(&control, 1, "routes/list", json!({})), "corp");
    assert_eq!(before["leases"], 0, "{before}");

    // Release the already-running open() before the next retry pause expires: it must be taken into use at once.
    std::fs::write(&release, b"open").expect("released late");
    let started = Instant::now();
    while canoa::network::Network::current().refusal().is_some() {
        assert!(
            started.elapsed() < Duration::from_secs(1),
            "late-opening route was not taken into use immediately"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = canoa::network::Network::current().tunnel("https://late.example.test:443");
    assert_eq!(
        hit_rx.recv_timeout(Duration::from_secs(2)),
        Ok(true),
        "traffic must use the late-opening route"
    );
    let after = route_row(&control_call(&control, 2, "routes/list", json!({})), "corp");
    assert_eq!(
        after["leases"], 1,
        "never left unused or duplicated: {after}"
    );
    assert_eq!(after["problems"], json!([]), "{after}");
    let count = std::fs::read_to_string(&attempts)
        .unwrap_or_default()
        .lines()
        .count();
    assert_eq!(
        count, 1,
        "the first late open itself was adopted, not a second attempt"
    );
    drop(control);
    serving.stopper().stop();
}
