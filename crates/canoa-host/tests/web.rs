//! `canoa serve` serving the web app beside its entries: from a directory or the site built in, over HTTP on loopback
//! or HTTPS, with the list at `/` and the brand's configuration file's name naming the entries it serves.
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

use std::io::{Read as _, Write as _};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::Value;
use support::{Host, Scratch, example, host_command, line_saying, log_holding, method, quoted};

fn site() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("site")
}

/// The list a host serves, a document in the configuration file's format, as a value to look into.
fn index_of(body: &[u8]) -> Value {
    let text = std::str::from_utf8(body).expect("UTF-8");
    serde_json::to_value(toml::from_str::<toml::Value>(text).expect("TOML")).expect("a value")
}

fn agents(count: usize) -> String {
    let program = quoted(&example("stdio_agent", false).to_string_lossy());
    (0..count)
        .map(|index| format!("[host.agents.echo{index}]\nprogram = {program}\n"))
        .collect()
}

/// The status and body of `GET path` over `stream`, a connection to `authority`.
/// The status, the head in lower case and the body of `GET path` over `stream`, naming `host`.
fn get_over(
    stream: &mut (impl std::io::Read + std::io::Write),
    host: &str,
    path: &str,
) -> (u16, String, Vec<u8>) {
    let request = format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
    stream
        .write_all(request.as_bytes())
        .expect("the request is sent");
    let mut received = Vec::new();
    let _ = stream.read_to_end(&mut received);
    let end = received
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .expect("an answer")
        + 4;
    let status = String::from_utf8_lossy(&received[..end])
        .split(' ')
        .nth(1)
        .and_then(|status| status.parse().ok())
        .expect("a status");
    (
        status,
        String::from_utf8_lossy(&received[..end]).to_ascii_lowercase(),
        received[end..].to_vec(),
    )
}

fn get(url: &str, path: &str) -> (u16, Vec<u8>) {
    let authority = url.strip_prefix("http://").expect("an http URL");
    let mut tcp = TcpStream::connect(authority).expect("it connects");
    tcp.set_read_timeout(Some(support::WAIT))
        .expect("a timeout");
    let (status, _, body) = get_over(&mut tcp, authority, path);
    (status, body)
}

/// The web app's URL, from the line `serve` prints after its entries.
fn web_url(host: &Host) -> String {
    let line: Value = serde_json::from_str(&host.next_line()).expect("JSON");
    line["web"]
        .as_str()
        .expect("the web app's address")
        .to_owned()
}

#[test]
fn serve_web_serves_a_directory_and_lists_its_entries() {
    let site = site();
    let host = Host::start_with(
        &agents(2),
        3,
        &[
            "--web",
            &site.to_string_lossy(),
            "--web-listen",
            "127.0.0.1:0",
        ],
        &[],
    );
    let url = web_url(&host);
    let (status, index) = get(&url, "/");
    assert_eq!(status, 200);
    assert_eq!(
        index,
        std::fs::read(site.join("index.html")).expect("the fixture")
    );
    let (status, script) = get(&url, "/app.js");
    assert_eq!(status, 200);
    assert_eq!(
        script,
        std::fs::read(site.join("app.js")).expect("the fixture")
    );
    assert_eq!(get(&url, "/sessions/1").1, index, "an app route is the app");
    assert_eq!(get(&url, "/../canoa.cfg").0, 404);

    let (status, listed) = get(&url, canoa::brand::INDEX_PATH);
    assert_eq!(status, 200);
    let listed = index_of(&listed);
    assert_eq!(listed["peer"], host.peer.to_string());
    assert_eq!(listed["method"], method().name());
    let entries: Vec<(String, String, String)> = listed["entries"]
        .as_array()
        .expect("entries")
        .iter()
        .map(|entry| {
            (
                entry["name"].as_str().expect("a name").to_owned(),
                entry["kind"].as_str().expect("a kind").to_owned(),
                entry["url"].as_str().expect("a url").to_owned(),
            )
        })
        .collect();
    assert_eq!(
        entries,
        [
            (
                "echo0".to_owned(),
                "agent".to_owned(),
                host.url("echo0").to_owned()
            ),
            (
                "echo1".to_owned(),
                "agent".to_owned(),
                host.url("echo1").to_owned()
            ),
            (
                "@control".to_owned(),
                "control".to_owned(),
                host.url("@control").to_owned()
            ),
        ]
    );
}

#[test]
fn the_web_table_serves_a_directory_named_from_canoa_cfg() {
    let scratch = Scratch::new();
    let copy = scratch.0.join("site");
    std::fs::create_dir_all(&copy).expect("a site");
    std::fs::copy(site().join("index.html"), copy.join("index.html")).expect("an index");
    let config = format!(
        "{}[host.web]\ndir = \"site\"\nlisten = \"127.0.0.1:0\"\n",
        agents(1)
    );
    let host = Host::start_in(scratch, &config, 2, &[]);
    let url = web_url(&host);
    assert!(url.starts_with("http://127.0.0.1:"), "{url}");
    assert_eq!(
        get(&url, "/").1,
        std::fs::read(site().join("index.html")).expect("the fixture")
    );
}

/// `canoa serve` on `config` with `args`, which is expected to end at once.
fn serve_refused(config: &str, args: &[&str]) -> (Option<i32>, String) {
    let scratch = Scratch::new();
    let path = scratch.0.join("canoa.cfg");
    std::fs::write(&path, config).expect("canoa.cfg is written");
    let output = host_command()
        .arg("serve")
        .arg("--config")
        .arg(&path)
        .args(args)
        .args(["--method", method().name()])
        .env("AGENTIC_PEER_HOME", scratch.0.join("home"))
        .output()
        .expect("the host runs");
    (
        output.status.code(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

#[test]
fn plain_http_beyond_loopback_is_refused_without_a_certificate() {
    let site = site().to_string_lossy().into_owned();
    let (status, said) = serve_refused(
        &format!("{}[host.web]\nlisten = \"0.0.0.0:0\"\n", agents(1)),
        &[],
    );
    assert_eq!(status, Some(2), "{said}");
    assert!(said.contains("cert and key"), "{said}");
    let (status, said) = serve_refused(&agents(1), &["--web", &site, "--web-listen", "0.0.0.0:0"]);
    assert_eq!(status, Some(2), "{said}");
    assert!(said.contains("beyond loopback"), "{said}");
    let (status, said) = serve_refused(&agents(1), &["--web-listen", "127.0.0.1:0"]);
    assert_eq!(status, Some(2), "{said}");
}

#[test]
fn a_site_that_is_not_one_is_refused() {
    let scratch = Scratch::new();
    let (status, said) = serve_refused(
        &agents(1),
        &[
            "--web",
            &scratch.0.to_string_lossy(),
            "--web-listen",
            "127.0.0.1:0",
        ],
    );
    assert_eq!(status, Some(2), "{said}");
    assert!(said.contains("index.html"), "{said}");
}

#[test]
fn a_site_holding_canoa_cfg_is_refused() {
    let scratch = Scratch::new();
    std::fs::copy(site().join("index.html"), scratch.0.join("index.html")).expect("an index");
    let path = scratch.0.join("canoa.cfg");
    std::fs::write(&path, agents(1)).expect("canoa.cfg is written");
    let output = host_command()
        .arg("serve")
        .arg("--config")
        .arg(&path)
        .args([
            "--web",
            &scratch.0.to_string_lossy(),
            "--web-listen",
            "127.0.0.1:0",
        ])
        .args(["--method", method().name()])
        .env("AGENTIC_PEER_HOME", scratch.0.join("home"))
        .output()
        .expect("the host runs");
    let said = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(2), "{said}");
    assert!(said.contains("keeps private"), "{said}");
}

#[cfg(not(feature = "web"))]
#[test]
fn without_the_feature_there_is_no_site_built_in() {
    let (status, said) = serve_refused(&agents(1), &["--web", "--web-listen", "127.0.0.1:0"]);
    assert_eq!(status, Some(2), "{said}");
    assert!(said.contains("web feature"), "{said}");
}

#[cfg(feature = "web")]
#[test]
fn with_the_feature_the_site_built_in_is_served() {
    let host = Host::start_with(
        &agents(1),
        2,
        &["--web", "--web-listen", "127.0.0.1:0"],
        &[],
    );
    let url = web_url(&host);
    let dist = PathBuf::from(env!("CANOA_WEB_DIST_BUILT"));
    let (status, index) = get(&url, "/");
    assert_eq!(status, 200);
    assert_eq!(
        index,
        std::fs::read(dist.join("index.html")).expect("an index")
    );
}

#[test]
fn https_serves_the_site_with_the_certificate_given() {
    let scratch = Scratch::new();
    let made =
        rcgen::generate_simple_self_signed(vec!["localhost".to_owned()]).expect("a certificate");
    std::fs::write(scratch.0.join("web.crt"), made.cert.pem()).expect("the certificate");
    std::fs::write(scratch.0.join("web.key"), made.signing_key.serialize_pem()).expect("the key");
    let config = format!(
        "{}[host.web]\ndir = {}\nlisten = \"127.0.0.1:0\"\ncert = \"web.crt\"\nkey = \"web.key\"\nhosts = [\"canoa.example\"]\n",
        agents(1),
        quoted(&site().to_string_lossy())
    );
    let host = Host::start_in(scratch, &config, 2, &[]);
    let url = web_url(&host);
    let authority = url
        .strip_prefix("https://")
        .expect("an https URL")
        .to_owned();

    let mut roots = rustls::RootCertStore::empty();
    roots.add(made.cert.der().clone()).expect("a root");
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let client = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .expect("versions")
        .with_root_certificates(roots)
        .with_no_client_auth();
    let name = rustls::pki_types::ServerName::try_from("localhost").expect("a name");
    let client = Arc::new(client);
    let over_tls = |host: &str| {
        let session =
            rustls::ClientConnection::new(Arc::clone(&client), name.clone()).expect("a session");
        let tcp = TcpStream::connect(&authority).expect("it connects");
        tcp.set_read_timeout(Some(support::WAIT))
            .expect("a timeout");
        get_over(&mut rustls::StreamOwned::new(session, tcp), host, "/")
    };
    let (status, head, index) = over_tls("localhost");
    assert_eq!(status, 200);
    assert_eq!(
        index,
        std::fs::read(site().join("index.html")).expect("the fixture")
    );
    assert!(
        !head.contains("strict-transport-security"),
        "a browser keeps no HTTPS rule for localhost: {head}"
    );
    let (status, head, _) = over_tls("canoa.example");
    assert_eq!(status, 200);
    assert!(
        head.contains("strict-transport-security: max-age=31536000\r\n"),
        "a name the host serves stays on HTTPS: {head}"
    );

    let mut plain = TcpStream::connect(&authority).expect("it connects");
    plain
        .set_read_timeout(Some(support::WAIT))
        .expect("a timeout");
    plain
        .write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n")
        .expect("a plain request");
    let mut received = Vec::new();
    let _ = plain.read_to_end(&mut received);
    assert!(
        !received.starts_with(b"HTTP/1.1 200"),
        "no plain HTTP on an HTTPS listener"
    );
}

#[test]
fn a_limit_above_its_default_and_a_connect_source_are_logged_as_configuration() {
    let config = format!(
        "{}[host.web]\ndir = {}\nlisten = \"127.0.0.1:0\"\nmax_requests = 5000\nconnect = [\"https://fonts.gstatic.com\"]\n",
        agents(1),
        quoted(&site().to_string_lossy())
    );
    let (_host, log) = Host::start_logged(Scratch::new(), &config, 1, &[]);
    let written = log_holding(&log, &["host.web.max_requests", "host.web.connect"]);
    for setting in ["host.web.max_requests is 5000", "host.web.connect lets"] {
        let line = line_saying(&written, setting);
        assert!(line.contains("INFO"), "the file asked for it: {line}");
        assert!(line.contains("non-default"), "{line}");
    }
    assert!(!written.contains("host.web.max_connections "), "{written}");
}

#[cfg(unix)]
#[test]
fn a_key_file_other_users_can_read_is_a_warning_and_one_they_cannot_is_not() {
    use std::os::unix::fs::PermissionsExt as _;
    let made =
        rcgen::generate_simple_self_signed(vec!["localhost".to_owned()]).expect("a certificate");
    let serve = |mode: u32| {
        let scratch = Scratch::new();
        std::fs::write(scratch.0.join("web.crt"), made.cert.pem()).expect("the certificate");
        let key = scratch.0.join("web.key");
        std::fs::write(&key, made.signing_key.serialize_pem()).expect("the key");
        std::fs::set_permissions(&key, std::fs::Permissions::from_mode(mode)).expect("a mode");
        let config = format!(
            "{}[host.web]\ndir = {}\nlisten = \"127.0.0.1:0\"\ncert = \"web.crt\"\nkey = \"web.key\"\n",
            agents(1),
            quoted(&site().to_string_lossy())
        );
        let (host, log) = Host::start_logged(scratch, &config, 2, &[]);
        let _ = web_url(&host);
        log_holding(&log, &[])
    };
    let open = serve(0o644);
    let line = line_saying(&open, "may be read by other users");
    assert!(line.contains("WARN"), "nobody asked for it: {line}");
    assert!(!serve(0o600).contains("may be read by other users"));
}

#[test]
fn the_control_channel_is_listed_for_the_page_only_when_it_listens() {
    let site = site();
    let key = support::key();
    let config = format!(
        "{}[host.control]\nlisten = \"127.0.0.1:0\"\ngrants = {{ \"{}\" = [\"ledger.read\"] }}\n",
        agents(1),
        key.peer_id()
    );
    let host = Host::start_with(
        &config,
        2,
        &[
            "--web",
            &site.to_string_lossy(),
            "--web-listen",
            "127.0.0.1:0",
        ],
        &[],
    );
    let url = web_url(&host);
    let listed = index_of(&get(&url, canoa::brand::INDEX_PATH).1);
    let control = listed["entries"]
        .as_array()
        .expect("entries")
        .iter()
        .find(|entry| entry["kind"] == "control")
        .expect("the control channel is listed");
    assert_eq!(control["name"], "@control");
    assert_eq!(control["url"], host.url("@control"));

    // With no control address the host gives one on loopback: only a key the person marked as their own reaches it.
    let bare = Host::start_with(
        &agents(1),
        2,
        &[
            "--web",
            &site.to_string_lossy(),
            "--web-listen",
            "127.0.0.1:0",
        ],
        &[],
    );
    let url = web_url(&bare);
    let listed = index_of(&get(&url, canoa::brand::INDEX_PATH).1);
    let control = listed["entries"]
        .as_array()
        .expect("entries")
        .iter()
        .find(|entry| entry["kind"] == "control")
        .expect("the control channel is listed for the page with no setting");
    assert_eq!(control["url"], bare.url("@control"));
    assert!(
        control["url"]
            .as_str()
            .expect("a url")
            .starts_with("ws://127.0.0.1:"),
        "{control}"
    );
}

#[test]
fn a_page_of_a_key_marked_as_own_reaches_the_control_channel_the_web_app_brings_and_another_key_does_not()
 {
    let site = site();
    let (mine, other) = (support::key(), support::key());
    let host = Host::start_with(
        &agents(1),
        2,
        &[
            "--web",
            &site.to_string_lossy(),
            "--web-listen",
            "127.0.0.1:0",
        ],
        &[],
    );
    host.pair(&mine);
    host.pair(&other);
    let ask = |who: &cabuya::auth::Identity| {
        support::with_link(host.url("@control"), who, host.peer, |rpc| {
            rpc.request("history/stores", serde_json::json!({}))
                .map(|_| ())
                .map_err(|error| format!("{error:?}"))
        })
    };
    // Paired and not marked: no grant is written anywhere, so the channel turns the key away.
    assert!(!matches!(ask(&mine), Ok(Ok(()))), "not yet own");
    let marked = host.command(&["own", &mine.peer_id().to_string()]);
    assert!(marked.status.success(), "{marked:?}");
    let served = ask(&mine);
    assert!(matches!(served, Ok(Ok(()))), "{served:?}");
    assert!(
        !matches!(ask(&other), Ok(Ok(()))),
        "a paired key that is not own is turned away"
    );
}

/// The status of `POST path` to `authority`, as the page's own `fetch` sends it.
fn post_own(authority: &str, path: &str) -> u16 {
    let mut tcp = TcpStream::connect(authority).expect("it connects");
    tcp.set_read_timeout(Some(support::WAIT))
        .expect("a timeout");
    let request = format!(
        "POST {path} HTTP/1.1\r\nHost: {authority}\r\nOrigin: http://{authority}\r\nSec-Fetch-Site: same-origin\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    );
    tcp.write_all(request.as_bytes())
        .expect("the request is sent");
    let mut received = Vec::new();
    let _ = tcp.read_to_end(&mut received);
    String::from_utf8_lossy(&received)
        .split(' ')
        .nth(1)
        .and_then(|status| status.parse().ok())
        .expect("a status")
}

#[test]
fn the_add_ins_page_is_admitted_by_asking_and_nothing_else_the_host_holds_is_opened_to_it() {
    let (guest, other) = (support::key(), support::key());
    let config = format!(
        "{}[host.control]\nlisten = \"127.0.0.1:0\"\n[host.web]\nlisten = \"127.0.0.1:0\"\noffice = true\noffice_local = true\n",
        agents(1)
    );
    let host = Host::start_with(&config, 2, &["--web", &site().to_string_lossy()], &[]);
    host.pair(&other);
    let url = web_url(&host);
    let authority = url.strip_prefix("http://").expect("an http URL");

    // The page is told it may ask; a page of any other kind of host is not.
    let listed = index_of(&get(&url, canoa::brand::INDEX_PATH).1);
    assert_eq!(listed["admit"], "/office/admit");

    let ledger = |who: &_| {
        support::with_link(host.url("@control"), who, host.peer, |rpc| {
            rpc.request("ledger/list", serde_json::json!({"limit": 1}))
        })
    };
    let refused = |answer: Result<Result<Value, Value>, String>| !matches!(answer, Ok(Ok(_)));
    // It connects once and is turned away: that is what waits in the trust store.
    assert!(refused(ledger(&guest)), "a key not accepted has no ledger");
    // Asking before it has connected, or for a key that never did, accepts nothing.
    let unknown = format!("sha256:{}", "ab".repeat(32));
    assert_eq!(
        post_own(authority, &format!("/office/admit?peer={unknown}")),
        404
    );
    assert_eq!(
        post_own(
            authority,
            &format!("/office/admit?peer={}", guest.peer_id())
        ),
        200
    );
    let answer = ledger(&guest);
    assert!(
        matches!(answer, Ok(Ok(_))),
        "the admitted page has its ledger: {answer:?}"
    );
    // A key paired by hand is not the page's: the control channel still turns it away, as it did.
    assert!(
        refused(ledger(&other)),
        "a key listed in no grant has no control channel"
    );
}

#[test]
fn the_host_index_names_the_programs_an_agent_entry_lacks() {
    let site = site();
    let present = quoted(&example("stdio_agent", false).to_string_lossy());
    let config = format!(
        "[host.agents.here]\nprogram = {present}\n[host.agents.gone]\nprogram = \"canoa-test-no-such-program\"\n"
    );
    let host = Host::start_with(
        &config,
        3,
        &[
            "--web",
            &site.to_string_lossy(),
            "--web-listen",
            "127.0.0.1:0",
        ],
        &[],
    );
    let url = web_url(&host);
    let listed = index_of(&get(&url, canoa::brand::INDEX_PATH).1);
    let entry = |name: &str| {
        listed["entries"]
            .as_array()
            .expect("entries")
            .iter()
            .find(|entry| entry["name"] == name)
            .unwrap_or_else(|| panic!("{name} is listed"))
            .clone()
    };
    assert_eq!(
        entry("gone")["missing"],
        serde_json::json!(["canoa-test-no-such-program"])
    );
    assert!(entry("here").get("missing").is_none());
}
