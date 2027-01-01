#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]
#![allow(
    deprecated,
    reason = "rustls deprecates the ring provider from 0.23.48; Canoa stays on it"
)]

use std::collections::BTreeMap;
use std::net::Shutdown;
use std::time::Duration;

use super::*;

const PEER: &str = "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

fn site() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("site")
}

fn owned(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|part| (*part).to_owned()).collect()
}

#[test]
fn a_plain_path_splits_into_its_segments() {
    assert_eq!(segments("/"), Some(Vec::new()));
    assert_eq!(
        segments("/assets/app.js"),
        Some(owned(&["assets", "app.js"]))
    );
    assert_eq!(segments("/a%20b/c.js?v=1#x"), Some(owned(&["a b", "c.js"])));
    assert_eq!(segments("/assets/"), Some(owned(&["assets"])));
    assert_eq!(segments("/caf%C3%A9.txt"), Some(owned(&["caf\u{e9}.txt"])));
}

#[test]
fn a_path_that_could_step_outside_the_site_is_refused() {
    for target in [
        "relative.js",
        "http://example.com/x",
        "/../x",
        "/a/../../x",
        "/./x",
        "/%2e%2e/x",
        "/a/%2E%2E/x",
        "/..%2fx",
        "/..%2Fx",
        "/..%5cx",
        "/a%5c..%5c..%5cx",
        "/a\\..\\x",
        "//x",
        "/a//b",
        "/C:/Windows/win.ini",
        "/c%3a/x",
        "/x.js:stream",
        "/.git/config",
        "/.well-known/x",
        "/x.",
        "/x%20",
        "/x%00.js",
        "/x%0a",
        "/%ff",
        "/a*b",
        "/CON",
        "/con.txt",
        "/nul",
        "/COM1.js",
        "/lpt9",
        "/aux.html",
        "/CONIN$",
        "/conout$.txt",
        "/CLOCK$",
        "/COM%C2%B9",
        "/lpt%C2%B2.js",
        "/com%C2%B3",
    ] {
        assert_eq!(segments(target), None, "{target}");
    }
}

#[test]
fn an_app_route_has_no_extension() {
    assert!(is_app_route(&[]));
    assert!(is_app_route(&owned(&["sessions", "abc"])));
    assert!(is_app_route(&owned(&["assets"])));
    assert!(!is_app_route(&owned(&["missing.js"])));
    assert!(!is_app_route(&owned(&["a", "favicon.ico"])));
}

#[test]
fn a_type_is_chosen_by_extension() {
    for (name, expected) in [
        ("index.html", "text/html; charset=utf-8"),
        ("main.dart.js", "text/javascript; charset=utf-8"),
        ("bridge.MJS", "text/javascript; charset=utf-8"),
        ("style.css", "text/css; charset=utf-8"),
        ("manifest.json", "application/json"),
        ("main.dart.js.map", "application/json"),
        ("site.webmanifest", "application/manifest+json"),
        ("canvaskit.wasm", "application/wasm"),
        ("icon.png", "image/png"),
        ("logo.svg", "image/svg+xml"),
        ("favicon.ico", "image/x-icon"),
        ("photo.jpg", "image/jpeg"),
        ("photo.jpeg", "image/jpeg"),
        ("pic.gif", "image/gif"),
        ("pic.webp", "image/webp"),
        ("Roboto.woff2", "font/woff2"),
        ("Roboto.woff", "font/woff"),
        ("MaterialIcons-Regular.otf", "font/otf"),
        ("Noto.ttf", "font/ttf"),
        ("LICENSE.txt", "text/plain; charset=utf-8"),
        ("NOTICES", "application/octet-stream"),
        ("AssetManifest.bin", "application/octet-stream"),
        ("ink_sparkle.frag", "application/octet-stream"),
    ] {
        assert_eq!(content_type(name), expected, "{name}");
    }
}

#[test]
fn a_hashed_name_is_one_with_a_hash_after_its_first_part() {
    for name in [
        "main.3f9a1b2c.js",
        "index-3f9a1b2c7d.css",
        "chunk_0123456789abcdef.js",
        "style.3f9a1b2c7d.css",
        "a.b.DEADBEEF.png",
    ] {
        assert!(is_hashed(name), "{name}");
    }
    for name in [
        "main.dart.js",
        "deadbeef.js",
        "app.js",
        "chunk.3f9a1b2.js",
        "index.html",
        "canvaskit.wasm",
        "flutter_bootstrap.js",
        "NOTICES",
        "3f9a1b2c",
        "main.3f9a1b2g.js",
    ] {
        assert!(!is_hashed(name), "{name}");
    }
}

#[test]
fn a_host_header_must_name_this_host() {
    let named = vec!["canoa.example".to_owned()];
    for host in [
        "127.0.0.1",
        "127.0.0.1:7800",
        "192.0.2.10:443",
        "localhost",
        "LocalHost:7800",
        "[::1]",
        "[::1]:7800",
        "[fe80::1]:80",
        "canoa.example",
        "Canoa.Example:443",
    ] {
        assert!(host_allowed(host, &named), "{host}");
    }
    for host in [
        "",
        "evil.example",
        "evil.example:7800",
        "127.0.0.1.evil.example",
        "localhost.evil.example",
        "canoa.example.evil",
        "127.1",
        "127.0.0.1:",
        "127.0.0.1:x",
        "127.0.0.1:123456",
        "[::1",
        "[::1]x",
        "[evil]:80",
        "::1",
        "canoa.example:80:80",
        "local host",
    ] {
        assert!(!host_allowed(host, &named), "{host}");
    }
    assert!(!host_allowed("canoa.example", &[]));
}

#[test]
fn a_date_is_written_as_http_writes_one() {
    let time = SystemTime::UNIX_EPOCH + Duration::from_secs(784_111_777);
    assert_eq!(http_date(time), "Sun, 06 Nov 1994 08:49:37 GMT");
    let leap = SystemTime::UNIX_EPOCH + Duration::from_secs(951_782_400);
    assert_eq!(http_date(leap), "Tue, 29 Feb 2000 00:00:00 GMT");
    assert_eq!(
        http_date(SystemTime::UNIX_EPOCH),
        "Thu, 01 Jan 1970 00:00:00 GMT"
    );
}

#[test]
fn the_policy_lets_the_page_connect_to_this_hosts_entries_alone() {
    let policy = policy(&["ws://127.0.0.1:7801", "ws://127.0.0.1:7802"]);
    let directives: BTreeMap<&str, &str> = policy
        .split(';')
        .filter_map(|directive| directive.trim().split_once(' '))
        .collect();
    assert_eq!(directives["default-src"], "'none'");
    assert_eq!(
        directives["connect-src"],
        "'self' ws://127.0.0.1:7801 ws://127.0.0.1:7802"
    );
    assert_eq!(directives["script-src"], "'self' 'wasm-unsafe-eval'");
    assert_eq!(directives["frame-ancestors"], "'none'");
    assert_eq!(directives["object-src"], "'none'");
    assert_eq!(directives["base-uri"], "'self'");
    assert_eq!(directives["form-action"], "'none'");
    assert!(!policy.contains('*'), "{policy}");
    assert!(!policy.contains("'unsafe-eval'"), "{policy}");
    assert!(!policy.contains("https:"), "{policy}");
}

#[test]
fn a_source_the_settings_add_is_allowed_besides_the_entries() {
    let entries = [Listening {
        name: "echo".to_owned(),
        kind: "agent",
        url: "ws://127.0.0.1:7801".to_owned(),
        harness: None,
        transport: None,
        title: None,
        local: false,
        missing: Vec::new(),
    }];
    let mut config = loopback(&site());
    config.connect = vec!["https://fonts.gstatic.com".to_owned()];
    let address = running(&config, &entries);
    let policy = get(address, "/").headers["content-security-policy"].clone();
    assert!(
        policy.contains("connect-src 'self' ws://127.0.0.1:7801 https://fonts.gstatic.com;"),
        "{policy}"
    );
}

#[test]
fn a_pipe_or_transport_entry_is_not_listed_and_a_dialable_transport_is_allowed() {
    let entry = |name: &str, url: &str| Listening {
        name: name.to_owned(),
        kind: "agent",
        url: url.to_owned(),
        harness: None,
        transport: None,
        title: None,
        local: false,
        missing: Vec::new(),
    };
    let entries = [
        entry("socket", "ws://127.0.0.1:7801"),
        entry("piped", "pipe:canoa-test"),
        entry("sock", "unix:/tmp/canoa-test.sock"),
        Listening {
            transport: Some("websocket".to_owned()),
            ..entry("carried", "ws://127.0.0.1:7802")
        },
        Listening {
            transport: Some("webtransport".to_owned()),
            ..entry("quic", "https://link.example:7803/session?token=1")
        },
        Listening {
            transport: Some("pipe".to_owned()),
            ..entry("framed", "pipe:canoa-framed")
        },
    ];
    let address = running(&loopback(&site()), &entries);
    let policy = get(address, "/").headers["content-security-policy"].clone();
    assert!(policy.contains("ws://127.0.0.1:7801"), "{policy}");
    assert!(
        !policy.contains("pipe:") && !policy.contains("unix:"),
        "{policy}"
    );
    // A transport's endpoint is allowed as its origin alone, and is still not listed.
    assert!(
        policy.contains(
            "connect-src 'self' ws://127.0.0.1:7801 ws://127.0.0.1:7802 https://link.example:7803;"
        ),
        "{policy}"
    );
    let index = get(address, crate::web::HOST_INDEX);
    let listed = listed(&index.body);
    let names: Vec<&str> = listed
        .entries
        .iter()
        .map(|entry| entry.name.as_str())
        .collect();
    assert_eq!(names, ["socket"], "{listed:?}");
}
/// A server on `config`'s site, on a loopback port of its own, taking connections on a thread.
fn running(config: &WebConfig, entries: &[Listening]) -> SocketAddr {
    let server = WebServer::bind_listing(config, PEER, "noise", entries).expect("it binds");
    let address = server.local_addr();
    std::thread::spawn(move || server.run());
    address
}

fn loopback(dir: &Path) -> WebConfig {
    let mut config = WebConfig::new();
    config.dir = Some(dir.to_owned());
    config.listen = "127.0.0.1:0".parse().expect("an address");
    config
}

/// An answer as read off the wire: its status, its headers by lower-case name, and its body.
#[derive(Debug)]
struct Reply {
    status: u16,
    headers: BTreeMap<String, String>,
    body: Vec<u8>,
}

/// One answer at the start of `bytes`, and where it ends; `bodiless` for the answer to a `HEAD`.
fn parse_reply(bytes: &[u8], bodiless: bool) -> Option<(Reply, usize)> {
    let end = bytes.windows(4).position(|window| window == b"\r\n\r\n")? + 4;
    let head = core::str::from_utf8(&bytes[..end]).expect("a head in ASCII");
    let mut lines = head.split("\r\n");
    let status = lines.next()?.split(' ').nth(1)?.parse().ok()?;
    let headers: BTreeMap<String, String> = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.to_ascii_lowercase(), value.trim().to_owned()))
        .collect();
    let length: usize = match headers.get("content-length") {
        _ if bodiless || status == 304 => 0,
        Some(length) => length.parse().ok()?,
        None => 0,
    };
    Some((
        Reply {
            status,
            headers,
            body: Vec::new(),
        },
        end + length,
    ))
}

/// Sends `request` as written and reads every byte until the server closes.
fn exchange_raw(address: SocketAddr, request: &[u8]) -> Vec<u8> {
    let mut tcp = TcpStream::connect(address).expect("it connects");
    tcp.set_read_timeout(Some(Duration::from_secs(20)))
        .expect("a timeout");
    tcp.write_all(request).expect("the request is sent");
    let mut received = Vec::new();
    let _ = tcp.read_to_end(&mut received);
    received
}

/// The replies to `request`, read until the server closes.
fn replies(address: SocketAddr, request: &[u8]) -> Vec<Reply> {
    let received = exchange_raw(address, request);
    // The requests here carry no body, so each one's method starts a line after an empty one.
    let heads: Vec<bool> = request
        .split(|byte| *byte == b'\n')
        .collect::<Vec<_>>()
        .windows(2)
        .filter(|pair| pair[0] == b"\r" || pair[0].is_empty())
        .map(|pair| pair[1].starts_with(b"HEAD "))
        .collect();
    let mut heads = core::iter::once(request.starts_with(b"HEAD ")).chain(heads);
    let mut at = 0;
    let mut replies = Vec::new();
    while let Some((mut reply, end)) = parse_reply(&received[at..], heads.next().unwrap_or(false)) {
        let head_end = received[at..]
            .windows(4)
            .position(|window| window == b"\r\n\r\n")
            .expect("a head")
            + 4;
        let end = end.min(received.len() - at);
        reply.body = received[at + head_end..at + end].to_vec();
        replies.push(reply);
        at += end;
    }
    replies
}

fn get(address: SocketAddr, path: &str) -> Reply {
    let request = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n");
    replies(address, request.as_bytes())
        .into_iter()
        .next()
        .expect("an answer")
}

#[test]
fn files_are_served_from_the_directory_with_their_types_and_headers() {
    let address = running(
        &loopback(&site()),
        &[Listening {
            name: "echo".to_owned(),
            kind: "agent",
            url: "ws://127.0.0.1:7801".to_owned(),
            harness: None,
            transport: None,
            title: None,
            local: false,
            missing: Vec::new(),
        }],
    );
    let index = get(address, "/");
    assert_eq!(index.status, 200);
    assert_eq!(
        index.body,
        std::fs::read(site().join("index.html")).expect("the fixture")
    );
    assert_eq!(index.headers["content-type"], "text/html; charset=utf-8");
    assert_eq!(index.headers["cache-control"], "no-cache");
    assert!(
        index.headers["content-security-policy"]
            .contains("connect-src 'self' ws://127.0.0.1:7801;"),
        "{:?}",
        index.headers
    );
    assert_eq!(index.headers["x-content-type-options"], "nosniff");
    assert_eq!(index.headers["referrer-policy"], "no-referrer");
    assert_eq!(index.headers["x-frame-options"], "DENY");
    assert_eq!(index.headers["cross-origin-opener-policy"], "same-origin");
    assert!(index.headers["date"].ends_with(" GMT"));

    let script = get(address, "/app.js");
    assert_eq!(script.status, 200);
    assert_eq!(
        script.headers["content-type"],
        "text/javascript; charset=utf-8"
    );
    assert_eq!(
        script.body,
        std::fs::read(site().join("app.js")).expect("the fixture")
    );

    let hashed = get(address, "/assets/style.3f9a1b2c7d.css");
    assert_eq!(hashed.status, 200);
    assert_eq!(hashed.headers["content-type"], "text/css; charset=utf-8");
    assert_eq!(
        hashed.headers["cache-control"],
        "public, max-age=31536000, immutable"
    );
}

#[test]
fn a_wasm_module_is_served_as_application_wasm() {
    let outside = Outside::new("wasm");
    // `\0asm` and version 1: an empty module, written here so the repository holds no binary.
    let module = [0, 97, 115, 109, 1, 0, 0, 0];
    std::fs::write(outside.site().join("module.wasm"), module).expect("a module");
    let address = running(&loopback(&outside.site()), &[]);
    let wasm = get(address, "/module.wasm");
    assert_eq!(wasm.status, 200);
    assert_eq!(wasm.headers["content-type"], "application/wasm");
    assert_eq!(wasm.body, module);
}

#[test]
fn head_answers_without_a_body_and_a_kept_connection_serves_several() {
    let address = running(&loopback(&site()), &[]);
    let replies = replies(
        address,
        b"HEAD /app.js HTTP/1.1\r\nHost: localhost\r\n\r\nGET /app.js HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    );
    assert_eq!(replies.len(), 2, "{replies:?}");
    let length = std::fs::read(site().join("app.js"))
        .expect("the fixture")
        .len();
    assert_eq!(replies[0].status, 200);
    assert_eq!(replies[0].headers["content-length"], length.to_string());
    assert!(replies[0].body.is_empty());
    assert_eq!(replies[1].body.len(), length);
}

#[test]
fn a_file_whose_tag_the_browser_holds_is_not_sent_again() {
    let address = running(&loopback(&site()), &[]);
    let first = get(address, "/app.js");
    let tag = &first.headers["etag"];
    let request = format!(
        "GET /app.js HTTP/1.1\r\nHost: 127.0.0.1\r\nIf-None-Match: \"other\", {tag}\r\nConnection: close\r\n\r\n"
    );
    let again = replies(address, request.as_bytes())
        .into_iter()
        .next()
        .expect("an answer");
    assert_eq!(again.status, 304);
    assert!(again.body.is_empty());
    assert_eq!(&again.headers["etag"], tag);
}

#[test]
fn an_app_route_falls_back_to_the_index_and_a_missing_file_does_not() {
    let address = running(&loopback(&site()), &[]);
    let index = std::fs::read(site().join("index.html")).expect("the fixture");
    for route in ["/sessions/abc", "/settings", "/assets/", "/data"] {
        let reply = get(address, route);
        assert_eq!(reply.status, 200, "{route}");
        assert_eq!(reply.body, index, "{route}: no listing, the app");
        assert_eq!(reply.headers["cache-control"], "no-cache", "{route}");
        assert_eq!(
            reply.headers["content-type"], "text/html; charset=utf-8",
            "{route}"
        );
    }
    for missing in ["/missing.js", "/assets/gone.css", "/data/info.json.bak"] {
        assert_eq!(get(address, missing).status, 404, "{missing}");
    }
}

#[test]
fn the_host_index_lists_the_entries_it_was_given() {
    let entries = [
        Listening {
            name: "echo".to_owned(),
            kind: "agent",
            url: "ws://127.0.0.1:7801".to_owned(),
            harness: Some("claude".to_owned()),
            transport: None,
            title: Some("Claude for review".to_owned()),
            local: false,
            missing: vec!["claude".to_owned()],
        },
        Listening {
            name: "py".to_owned(),
            kind: "provider",
            url: "ws://127.0.0.1:7802".to_owned(),
            harness: None,
            transport: None,
            title: None,
            local: false,
            missing: Vec::new(),
        },
    ];
    let address = running(&loopback(&site()), &entries);
    let reply = get(address, &format!("{HOST_INDEX}?x=1"));
    assert_eq!(reply.status, 200);
    assert_eq!(reply.headers["content-type"], "text/plain; charset=utf-8");
    assert_eq!(reply.headers["cache-control"], "no-store");
    let text = std::str::from_utf8(&reply.body).expect("UTF-8");
    // The values come before the tables, as a configuration file writes them.
    assert!(text.find("os = ").expect("os") < text.find("[[entries]]").expect("entries"));
    let listed: toml::Value = toml::from_str(text).expect("TOML");
    let expected: toml::Value = toml::from_str(&format!(
        r#"
peer = "{PEER}"
method = "noise"
os = "{os}"
web = "local"

[[entries]]
name = "echo"
kind = "agent"
url = "ws://127.0.0.1:7801"
harness = "claude"
title = "Claude for review"
missing = ["claude"]

[[entries]]
name = "py"
kind = "provider"
url = "ws://127.0.0.1:7802"
"#,
        os = std::env::consts::OS
    ))
    .expect("TOML");
    assert_eq!(listed, expected);
}

#[test]
fn the_host_index_is_named_for_the_brands_configuration_file_and_no_json_name_answers() {
    assert_eq!(HOST_INDEX, format!("/{}", canoa::brand::CONFIG_FILE));
    assert_eq!(
        office::APP_INDEX,
        format!("/office/app/{}", canoa::brand::CONFIG_FILE)
    );
    let address = running(&loopback(&site()), &[]);
    assert_eq!(get(address, HOST_INDEX).status, 200);
    let stem = canoa::brand::CONFIG_FILE
        .rsplit_once('.')
        .map_or(canoa::brand::CONFIG_FILE, |(stem, _)| stem);
    assert_eq!(get(address, &format!("/{stem}.json")).status, 404);
}

/// The list a host served, read as the configuration file it is.
fn listed(body: &[u8]) -> HostIndex {
    toml::from_str(std::str::from_utf8(body).expect("UTF-8")).expect("TOML")
}

fn web_of(address: SocketAddr, host: &str) -> String {
    let request = format!("GET {HOST_INDEX} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
    let reply = replies(address, request.as_bytes())
        .into_iter()
        .next()
        .expect("an answer");
    assert_eq!(reply.status, 200, "{host}");
    listed(&reply.body).web.expect("web")
}

#[test]
fn the_host_index_says_where_the_person_sits_by_how_the_page_was_reached_unless_the_setting_says() {
    let mut config = loopback(&site());
    config.hosts = vec!["box.example".to_owned()];
    let address = running(&config, &[]);
    assert_eq!(web_of(address, "127.0.0.1:7800"), "local");
    assert_eq!(web_of(address, "localhost"), "local");
    assert_eq!(web_of(address, "[::1]:7800"), "local");
    assert_eq!(web_of(address, "box.example"), "remote");
    assert_eq!(web_of(address, "192.0.2.17"), "remote");

    for (mode, said) in [(WebMode::Remote, "remote"), (WebMode::Local, "local")] {
        let mut config = loopback(&site());
        config.hosts = vec!["box.example".to_owned()];
        config.mode = Some(mode);
        let address = running(&config, &[]);
        assert_eq!(web_of(address, "127.0.0.1"), said);
        assert_eq!(web_of(address, "box.example"), said);
    }
}

/// A site in a directory of the test's own, beside a file and a directory outside it.
struct Outside {
    dir: PathBuf,
}

impl Outside {
    fn new(name: &str) -> Self {
        let dir = crate::test_isolation::temp_dir()
            .join(format!("canoa-web-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("site")).expect("a site");
        std::fs::create_dir_all(dir.join("outside")).expect("a directory outside it");
        std::fs::write(dir.join("site").join("index.html"), "INDEX").expect("an index");
        std::fs::write(dir.join("secret.txt"), "SECRET-OUTSIDE").expect("a file outside");
        std::fs::write(dir.join("outside").join("inner.txt"), "SECRET-INNER")
            .expect("a file in the directory outside");
        Self { dir }
    }

    fn site(&self) -> PathBuf {
        self.dir.join("site")
    }
}

impl Drop for Outside {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn an_escape_is_refused_however_it_is_spelled() {
    let outside = Outside::new("escape");
    let address = running(&loopback(&outside.site()), &[]);
    for target in [
        "/../secret.txt",
        "/%2e%2e/secret.txt",
        "/..%2fsecret.txt",
        "/..%5csecret.txt",
        "/x/..%5c..%5csecret.txt",
        "/../outside/inner.txt",
    ] {
        let reply = get(address, target);
        assert_eq!(reply.status, 404, "{target}");
        let body = String::from_utf8_lossy(&reply.body);
        assert!(!body.contains("SECRET"), "{target}: {body}");
    }
}

/// Makes `link` lead to the directory `target`: a symbolic link, or on Windows a junction, which needs no privilege.
fn link_dir(target: &Path, link: &Path) -> bool {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link).is_ok()
    }
    #[cfg(windows)]
    {
        std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .output()
            .is_ok_and(|done| done.status.success())
    }
}

/// Makes `link` lead to the file `target`: Windows asks for Developer Mode or an administrator.
fn link_file(target: &Path, link: &Path) -> bool {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link).is_ok()
    }
    #[cfg(windows)]
    {
        std::os::windows::fs::symlink_file(target, link).is_ok()
    }
}

#[test]
fn a_link_out_of_the_site_is_refused_and_one_inside_is_followed() {
    let outside = Outside::new("links");
    let site = outside.site();
    std::fs::create_dir_all(site.join("inside")).expect("a directory inside");
    std::fs::write(site.join("inside").join("ok.txt"), "INSIDE").expect("a file inside");
    assert!(
        link_dir(&outside.dir.join("outside"), &site.join("out")),
        "a directory link can be made"
    );
    assert!(
        link_dir(&site.join("inside"), &site.join("in")),
        "a directory link can be made"
    );
    let address = running(&loopback(&site), &[]);

    let refused = get(address, "/out/inner.txt");
    assert_eq!(refused.status, 404);
    assert!(!String::from_utf8_lossy(&refused.body).contains("SECRET"));
    let route = get(address, "/out");
    assert_ne!(
        String::from_utf8_lossy(&route.body),
        "SECRET-INNER",
        "a link out answers nothing of what it leads to"
    );
    let followed = get(address, "/in/ok.txt");
    assert_eq!(followed.status, 200);
    assert_eq!(followed.body, b"INSIDE");
}

#[test]
#[cfg_attr(
    windows,
    ignore = "needs permission to make a symbolic link to a file: Developer Mode or an administrator"
)]
fn a_link_to_a_file_outside_the_site_is_refused() {
    let outside = Outside::new("file-link");
    let site = outside.site();
    assert!(
        link_file(&outside.dir.join("secret.txt"), &site.join("secret.txt")),
        "a link to a file can be made"
    );
    let address = running(&loopback(&site), &[]);
    let refused = get(address, "/secret.txt");
    assert_eq!(refused.status, 404);
    assert!(!String::from_utf8_lossy(&refused.body).contains("SECRET"));
}

#[test]
fn a_request_for_another_host_is_refused() {
    let address = running(&loopback(&site()), &[]);
    let reply = replies(
        address,
        b"GET / HTTP/1.1\r\nHost: evil.example\r\nConnection: close\r\n\r\n",
    );
    assert_eq!(reply[0].status, 421);
    let mut named = loopback(&site());
    named.hosts = vec!["canoa.example".to_owned()];
    let address = running(&named, &[]);
    let reply = replies(
        address,
        b"GET / HTTP/1.1\r\nHost: canoa.example:7800\r\nConnection: close\r\n\r\n",
    );
    assert_eq!(reply[0].status, 200);
    let missing = replies(address, b"GET / HTTP/1.1\r\nConnection: close\r\n\r\n");
    assert_eq!(missing[0].status, 400, "HTTP/1.1 needs a Host");
    let old = replies(address, b"GET / HTTP/1.0\r\n\r\n");
    assert_eq!(
        old[0].status, 400,
        "so does HTTP/1.0, or the check is skipped"
    );
    let old = replies(address, b"GET / HTTP/1.0\r\nHost: localhost\r\n\r\n");
    assert_eq!(old[0].status, 200);
    let twice = replies(
        address,
        b"GET / HTTP/1.1\r\nHost: localhost\r\nHost: evil.example\r\n\r\n",
    );
    assert_eq!(twice[0].status, 400);
}

#[test]
fn only_get_and_head_without_a_body_are_answered() {
    let address = running(&loopback(&site()), &[]);
    for method in ["POST", "PUT", "DELETE", "OPTIONS", "PATCH", "TRACE"] {
        let request =
            format!("{method} / HTTP/1.1\r\nHost: localhost\r\nContent-Length: 0\r\n\r\n");
        let reply = replies(address, request.as_bytes());
        assert_eq!(reply[0].status, 405, "{method}");
        assert_eq!(reply[0].headers["allow"], "GET, HEAD", "{method}");
    }
    let bodied = replies(
        address,
        b"GET / HTTP/1.1\r\nHost: localhost\r\nContent-Length: 5\r\n\r\nhello",
    );
    assert_eq!(bodied[0].status, 400);
    let chunked = replies(
        address,
        b"GET / HTTP/1.1\r\nHost: localhost\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n",
    );
    assert_eq!(chunked[0].status, 400);
    let twice = replies(
        address,
        b"GET / HTTP/1.1\r\nHost: localhost\r\nContent-Length: 0\r\nContent-Length: 0\r\n\r\n",
    );
    assert_eq!(twice[0].status, 400, "two lengths are one too many");
    let absolute = replies(
        address,
        b"GET http://localhost/ HTTP/1.1\r\nHost: localhost\r\n\r\n",
    );
    assert_eq!(absolute[0].status, 400);
    let garbage = replies(
        address,
        b"\x16\x03\x01\x02\x00\x01\x00\x01\xfc\x03\x03\r\n\r\n",
    );
    assert_eq!(garbage[0].status, 400);
}

#[test]
fn a_request_past_the_limits_is_refused() {
    let mut config = loopback(&site());
    config.limits = Limits::default().with_max_request_bytes(1024);
    let address = running(&config, &[]);
    let long = format!(
        "GET / HTTP/1.1\r\nHost: localhost\r\nX-Long: {}\r\n\r\n",
        "a".repeat(2000)
    );
    assert_eq!(replies(address, long.as_bytes())[0].status, 431);
    let many: String = (0..MAX_HEADERS + 1)
        .map(|index| format!("X-{index}: 1\r\n"))
        .collect();
    let many = format!("GET / HTTP/1.1\r\nHost: localhost\r\n{many}\r\n");
    let mut config = loopback(&site());
    config.limits = Limits::default();
    let address = running(&config, &[]);
    assert_eq!(replies(address, many.as_bytes())[0].status, 431);
}

#[test]
fn a_connection_ends_after_its_last_request() {
    let mut config = loopback(&site());
    config.limits = Limits::default().with_max_requests(2);
    let address = running(&config, &[]);
    let three = b"GET /app.js HTTP/1.1\r\nHost: localhost\r\n\r\n".repeat(3);
    let replies = replies(address, &three);
    assert_eq!(replies.len(), 2, "{replies:?}");
    assert_eq!(replies[1].headers["connection"], "close");
}

#[test]
fn a_slow_or_idle_peer_is_dropped_at_its_limit() {
    let mut config = loopback(&site());
    config.limits = Limits::default()
        .with_request_time(Duration::from_millis(500))
        .with_idle_time(Duration::from_millis(500));
    let address = running(&config, &[]);

    let mut slow = TcpStream::connect(address).expect("it connects");
    slow.set_read_timeout(Some(Duration::from_secs(10)))
        .expect("a timeout");
    slow.write_all(b"GET / HTTP/1.1\r\nHost: local")
        .expect("part of a request");
    let started = Instant::now();
    let mut received = Vec::new();
    let _ = slow.read_to_end(&mut received);
    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(
        String::from_utf8_lossy(&received).starts_with("HTTP/1.1 408 "),
        "{}",
        String::from_utf8_lossy(&received)
    );

    let mut dripping = TcpStream::connect(address).expect("it connects");
    dripping
        .set_read_timeout(Some(Duration::from_secs(10)))
        .expect("a timeout");
    let started = Instant::now();
    for byte in b"GET / HTTP/1.1\r\nHost: localhost\r\n" {
        if dripping.write_all(&[*byte]).is_err() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
        if started.elapsed() > Duration::from_secs(3) {
            break;
        }
    }
    let mut received = Vec::new();
    let _ = dripping.read_to_end(&mut received);
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "a request dripped a byte at a time ends at request_time"
    );

    let mut idle = TcpStream::connect(address).expect("it connects");
    idle.set_read_timeout(Some(Duration::from_secs(10)))
        .expect("a timeout");
    idle.write_all(b"GET /app.js HTTP/1.1\r\nHost: localhost\r\n\r\n")
        .expect("a request");
    let started = Instant::now();
    let mut received = Vec::new();
    let _ = idle.read_to_end(&mut received);
    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(String::from_utf8_lossy(&received).starts_with("HTTP/1.1 200 "));
}

#[test]
fn connections_past_the_limit_are_closed_unanswered() {
    let mut config = loopback(&site());
    config.limits = Limits::default().with_max_connections(1);
    let address = running(&config, &[]);
    let held = TcpStream::connect(address).expect("it connects");
    std::thread::sleep(Duration::from_millis(200));
    let mut turned = TcpStream::connect(address).expect("it connects");
    turned
        .set_read_timeout(Some(Duration::from_secs(10)))
        .expect("a timeout");
    let _ = turned.write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n");
    let mut received = Vec::new();
    let _ = turned.read_to_end(&mut received);
    assert!(
        received.is_empty(),
        "{}",
        String::from_utf8_lossy(&received)
    );
    let _ = held.shutdown(Shutdown::Both);
    drop(held);
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(get(address, "/").status, 200);
}

#[test]
fn plain_http_beyond_loopback_is_refused() {
    let mut config = loopback(&site());
    config.listen = "0.0.0.0:0".parse().expect("an address");
    let refused = WebServer::bind_listing(&config, PEER, "noise", &[]).expect_err("refused");
    assert!(
        matches!(refused, WebError::PlainBeyondLoopback(_)),
        "{refused}"
    );
}

#[test]
fn a_site_without_an_index_or_a_limit_of_zero_is_refused() {
    let empty =
        crate::test_isolation::temp_dir().join(format!("canoa-web-empty-{}", std::process::id()));
    std::fs::create_dir_all(&empty).expect("a directory");
    let refused =
        WebServer::bind_listing(&loopback(&empty), PEER, "noise", &[]).expect_err("refused");
    assert!(matches!(refused, WebError::Site { .. }), "{refused}");
    let _ = std::fs::remove_dir_all(&empty);
    let refused =
        WebServer::bind_listing(&loopback(&empty), PEER, "noise", &[]).expect_err("refused");
    assert!(matches!(refused, WebError::Site { .. }), "{refused}");
    let mut config = loopback(&site());
    config.limits = Limits::default().with_send_time(Duration::ZERO);
    let refused = WebServer::bind_listing(&config, PEER, "noise", &[]).expect_err("refused");
    assert!(
        matches!(refused, WebError::Limit("send_seconds")),
        "{refused}"
    );
}

#[test]
fn a_dot_name_is_refused_however_it_is_reached() {
    let outside = Outside::new("dots");
    let site = outside.site();
    std::fs::create_dir_all(site.join(".git")).expect("a dot directory");
    std::fs::write(site.join(".git").join("config"), "SECRET-GIT").expect("a file in it");
    std::fs::write(site.join(".env.local"), "SECRET-ENV").expect("a dot file");
    assert!(
        link_dir(&site.join(".git"), &site.join("visible")),
        "a directory link can be made"
    );
    let address = running(&loopback(&site), &[]);
    let reply = get(address, "/visible/config");
    assert_eq!(reply.status, 404);
    assert!(!String::from_utf8_lossy(&reply.body).contains("SECRET"));
}

/// NTFS gives a dot-name a short name such as GIT~1, which resolves to the dot-name itself.
#[cfg(windows)]
#[test]
#[ignore = "needs 8.3 short names on the volume of the temporary folder (fsutil 8dot3name query)"]
fn a_dot_name_is_refused_by_its_short_name() {
    let outside = Outside::new("short-names");
    let site = outside.site();
    std::fs::create_dir_all(site.join(".git")).expect("a dot directory");
    std::fs::write(site.join(".git").join("config"), "SECRET-GIT").expect("a file in it");
    std::fs::write(site.join(".env.local"), "SECRET-ENV").expect("a dot file");
    let address = running(&loopback(&site), &[]);
    for (short_name, target) in [("GIT~1", "/GIT~1/config"), ("ENV~1.LOC", "/ENV~1.LOC")] {
        assert!(
            std::fs::metadata(site.join(short_name)).is_ok(),
            "{short_name} is a short name here"
        );
        let reply = get(address, target);
        assert_eq!(reply.status, 404, "{target}");
        assert!(
            !String::from_utf8_lossy(&reply.body).contains("SECRET"),
            "{target}"
        );
    }
}

#[test]
fn a_site_holding_a_directory_the_host_keeps_private_is_refused() {
    let outside = Outside::new("private");
    let site = outside.site();
    let config_dir = site.join("conf");
    std::fs::create_dir_all(&config_dir).expect("a directory inside");
    for private in [config_dir.clone(), site.clone()] {
        let mut config = loopback(&site);
        config.keep_out = vec![private.clone()];
        let refused = WebServer::bind_listing(&config, PEER, "noise", &[]).expect_err("refused");
        assert!(
            matches!(refused, WebError::Site { .. }),
            "{}: {refused}",
            private.display()
        );
    }
    let mut config = loopback(&site);
    config.keep_out = vec![outside.dir.clone(), outside.dir.join("missing")];
    assert!(
        WebServer::bind_listing(&config, PEER, "noise", &[]).is_ok(),
        "a site inside one, or beside one, holds none"
    );
}

#[test]
fn a_time_limit_too_long_to_add_is_no_limit_rather_than_a_crash() {
    let mut config = loopback(&site());
    config.limits = Limits::default()
        .with_request_time(Duration::MAX)
        .with_idle_time(Duration::MAX)
        .with_send_time(Duration::MAX)
        .with_connection_time(Duration::MAX);
    let address = running(&config, &[]);
    assert_eq!(get(address, "/").status, 200);
    assert_eq!(get(address, "/app.js").status, 200);
}

#[test]
fn a_connection_ends_at_its_lifetime_however_busy() {
    let mut config = loopback(&site());
    config.limits = Limits::default().with_connection_time(Duration::from_millis(800));
    let address = running(&config, &[]);
    let mut busy = TcpStream::connect(address).expect("it connects");
    busy.set_read_timeout(Some(Duration::from_secs(10)))
        .expect("a timeout");
    let started = Instant::now();
    let mut answered = 0;
    while started.elapsed() < Duration::from_secs(5) {
        if busy
            .write_all(b"GET /app.js HTTP/1.1\r\nHost: localhost\r\n\r\n")
            .is_err()
        {
            break;
        }
        let mut chunk = [0_u8; 4096];
        match busy.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(_) => answered += 1,
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    assert!(answered >= 1, "it answered before its lifetime ended");
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "kept busy, it still ended at its lifetime"
    );
}

#[test]
fn one_address_cannot_hold_every_connection() {
    let mut config = loopback(&site());
    config.limits = Limits::default().with_max_connections_per_address(1);
    let address = running(&config, &[]);
    let held = TcpStream::connect(address).expect("it connects");
    std::thread::sleep(Duration::from_millis(200));
    let mut turned = TcpStream::connect(address).expect("it connects");
    turned
        .set_read_timeout(Some(Duration::from_secs(10)))
        .expect("a timeout");
    let _ = turned.write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n");
    let mut received = Vec::new();
    let _ = turned.read_to_end(&mut received);
    assert!(
        received.is_empty(),
        "{}",
        String::from_utf8_lossy(&received)
    );
    drop(held);
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(get(address, "/").status, 200);
}

#[cfg(unix)]
#[test]
fn a_key_others_may_read_is_one_to_warn_of() {
    use std::os::unix::fs::PermissionsExt as _;
    let outside = Outside::new("key");
    let key = outside.dir.join("web.key");
    std::fs::write(&key, "KEY").expect("a key file");
    std::fs::set_permissions(&key, std::fs::Permissions::from_mode(0o644)).expect("its mode");
    assert!(readable_by_others(&key));
    std::fs::set_permissions(&key, std::fs::Permissions::from_mode(0o600)).expect("its mode");
    assert!(!readable_by_others(&key));
}

#[cfg(not(feature = "web"))]
#[test]
fn without_the_feature_no_directory_is_no_site() {
    const { assert!(!BUILT_IN) };
    let mut config = loopback(&site());
    config.dir = None;
    let refused = WebServer::bind_listing(&config, PEER, "noise", &[]).expect_err("refused");
    assert!(matches!(refused, WebError::NoSite), "{refused}");
}

#[cfg(feature = "web")]
#[test]
fn the_built_in_site_is_every_file_of_the_directory_it_was_built_from() {
    const { assert!(BUILT_IN) };
    let dist = PathBuf::from(env!("CANOA_WEB_DIST_BUILT"));
    let mut config = loopback(&site());
    config.dir = None;
    let address = running(&config, &[]);
    assert!(!BUILT.is_empty());
    assert!(
        BUILT.windows(2).all(|pair| pair[0].0 < pair[1].0),
        "in order"
    );
    for (path, bytes, _, _) in BUILT {
        let on_disk = std::fs::read(dist.join(path)).expect("each file is in the directory");
        assert_eq!(*bytes, on_disk.as_slice(), "{path}");
        let reply = get(address, &format!("/{path}"));
        assert_eq!(reply.status, 200, "{path}");
        assert_eq!(reply.body, on_disk, "{path}");
    }
    assert_eq!(
        get(address, "/").body,
        std::fs::read(dist.join("index.html")).expect("an index")
    );
}

fn conditional(address: SocketAddr, path: &str, header: &str, value: &str) -> Reply {
    let request = format!(
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\n{header}: {value}\r\nConnection: close\r\n\r\n"
    );
    replies(address, request.as_bytes())
        .into_iter()
        .next()
        .expect("an answer")
}

#[test]
fn a_dates_text_reads_back_to_the_second_it_was_written_from() {
    for seconds in [0, 784_111_777, 951_782_400, 1_700_000_000, 4_102_444_799] {
        let time = SystemTime::UNIX_EPOCH + Duration::from_secs(seconds);
        assert_eq!(parse_http_date(&http_date(time)), Some(seconds));
    }
    assert_eq!(
        parse_http_date("Sunday, 06-Nov-94 08:49:37 GMT"),
        None,
        "an old form is not understood"
    );
    assert_eq!(parse_http_date("soon"), None);
}

#[test]
fn a_file_carries_a_tag_of_its_contents_and_when_it_changed() {
    let outside = Outside::new("validators");
    std::fs::write(outside.site().join("main.dart.js"), "one").expect("a script");
    let address = running(&loopback(&outside.site()), &[]);
    let first = get(address, "/main.dart.js");
    assert_eq!(first.status, 200);
    let tag = first.headers["etag"].clone();
    assert!(
        tag.starts_with('"') && tag.ends_with('"') && tag.len() == 34,
        "a strong tag, not W/: {tag}"
    );
    assert!(first.headers["last-modified"].ends_with(" GMT"));
    assert_eq!(first.headers["cache-control"], "no-cache");
    // The same contents give the same tag.
    assert_eq!(get(address, "/main.dart.js").headers["etag"], tag);
}

#[test]
fn a_matching_tag_is_answered_304_and_a_changed_file_is_sent_again() {
    let outside = Outside::new("revalidate");
    let file = outside.site().join("main.dart.js");
    std::fs::write(&file, "one").expect("a script");
    let address = running(&loopback(&outside.site()), &[]);
    let first = get(address, "/main.dart.js");
    let tag = first.headers["etag"].clone();
    let again = conditional(address, "/main.dart.js", "If-None-Match", &tag);
    assert_eq!(again.status, 304);
    assert!(again.body.is_empty());
    assert_eq!(again.headers["etag"], tag);
    assert_eq!(again.headers["cache-control"], "no-cache");
    assert!(!again.headers.contains_key("content-length"));

    std::fs::write(&file, "two, longer").expect("a changed script");
    let changed = conditional(address, "/main.dart.js", "If-None-Match", &tag);
    assert_eq!(changed.status, 200);
    assert_eq!(changed.body, b"two, longer");
    assert_ne!(changed.headers["etag"], tag);
}

#[test]
fn a_date_the_file_has_not_passed_is_answered_304_when_no_tag_is_asked() {
    let outside = Outside::new("since");
    let file = outside.site().join("main.dart.js");
    std::fs::write(&file, "one").expect("a script");
    let address = running(&loopback(&outside.site()), &[]);
    let date = get(address, "/main.dart.js").headers["last-modified"].clone();
    assert_eq!(
        conditional(address, "/main.dart.js", "If-Modified-Since", &date).status,
        304
    );
    assert_eq!(
        conditional(
            address,
            "/main.dart.js",
            "If-Modified-Since",
            "Thu, 01 Jan 1970 00:00:00 GMT"
        )
        .status,
        200,
        "a copy older than the file is replaced"
    );
    // A tag that does not match wins over a date that would.
    let request = format!(
        "GET /main.dart.js HTTP/1.1\r\nHost: 127.0.0.1\r\nIf-None-Match: \"other\"\r\nIf-Modified-Since: {date}\r\nConnection: close\r\n\r\n"
    );
    assert_eq!(
        replies(address, request.as_bytes())
            .into_iter()
            .next()
            .expect("an answer")
            .status,
        200
    );
}

#[test]
fn caching_follows_whether_the_path_carries_a_version() {
    let outside = Outside::new("caching");
    let site = outside.site();
    std::fs::create_dir_all(site.join("canvaskit")).expect("a folder");
    std::fs::create_dir_all(site.join("0cd610717bde95fd")).expect("a revision folder");
    std::fs::write(site.join("canvaskit").join("canvaskit.wasm"), "wasm").expect("a file");
    std::fs::write(site.join("0cd610717bde95fd").join("engine.wasm"), "wasm").expect("a file");
    std::fs::write(site.join("main.3f9a1b2c.js"), "js").expect("a file");
    std::fs::write(site.join("main.dart.js"), "js").expect("a file");
    let address = running(&loopback(&site), &[]);
    for (path, cache) in [
        ("/", "no-cache"),
        ("/main.dart.js", "no-cache"),
        ("/canvaskit/canvaskit.wasm", "no-cache"),
        ("/main.3f9a1b2c.js", "public, max-age=31536000, immutable"),
        (
            "/0cd610717bde95fd/engine.wasm",
            "public, max-age=31536000, immutable",
        ),
    ] {
        let reply = get(address, path);
        assert_eq!(reply.status, 200, "{path}");
        assert_eq!(reply.headers["cache-control"], cache, "{path}");
        assert!(reply.headers.contains_key("etag"), "{path}");
    }
}

/// The directives of a policy, by name.
fn directives(policy: &str) -> BTreeMap<&str, &str> {
    policy
        .split(';')
        .filter_map(|directive| directive.trim().split_once(' '))
        .collect()
}

/// What a page's `script-src` and `connect-src` hold: this origin, and Microsoft's CDN only in a build that names it.
fn office_js_sources() -> &'static str {
    if cfg!(office_js_cdn) {
        "'self' https://officeapis.public.onecdn.static.microsoft"
    } else {
        "'self'"
    }
}

/// Where a page of HTML in that build names Office.js.
fn office_js_address() -> &'static str {
    if cfg!(office_js_cdn) {
        "https://officeapis.public.onecdn.static.microsoft/1/office.js"
    } else {
        "js/office.js"
    }
}

/// The add-in's own file `name`, with build-time branding and the HTML script address filled in where needed.
fn taskpane_file(name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("clients")
        .join("office")
        .join("taskpane")
        .join(name);
    let path = match name {
        "taskpane.html" | "taskpane.js" | "dialog.html" | "launch.html" | "launch.js"
        | "launch-page.js" | "tools.js" => Path::new(env!("OUT_DIR")).join(name),
        _ => path,
    };
    let bytes = std::fs::read(path).expect("a file of the add-in");
    if name.ends_with(".html") {
        return String::from_utf8(bytes)
            .expect("UTF-8")
            .replace("@OFFICE_JS@", office_js_address())
            .into_bytes();
    }
    bytes
}

/// A site with an index and the icon the add-in's icons are, and a server on it with the add-in's routes `on`.
fn office_site(name: &str, on: bool, frames: &[&str]) -> (Outside, SocketAddr) {
    let outside = Outside::new(name);
    std::fs::create_dir_all(outside.site().join("icons")).expect("a folder of icons");
    std::fs::write(outside.site().join("icons").join("Icon-192.png"), "PNG").expect("an icon");
    std::fs::write(outside.site().join("app.js"), "APP").expect("a script");
    let mut config = loopback(&outside.site());
    config.office = on;
    config.office_frames = frames.iter().map(|source| (*source).to_owned()).collect();
    let address = running(&config, &[]);
    (outside, address)
}

#[test]
fn the_office_probe_names_the_list_this_host_serves() {
    let (_site, address) = office_site("office-brand", true, &[]);
    let script = get(address, "/office/launch.js");
    assert_eq!(script.status, 200);
    let script = String::from_utf8(script.body).expect("a script");
    let path = script
        .lines()
        .find_map(|line| line.strip_prefix("export const HOST_INDEX = '/"))
        .and_then(|line| line.strip_suffix("';"))
        .expect("the script names the index")
        .replace("\\u0027", "'");
    assert_eq!(path, canoa::brand::CONFIG_FILE);
    let url =
        percent_encoding::utf8_percent_encode(path.as_str(), percent_encoding::NON_ALPHANUMERIC);
    let response = get(address, &format!("/{url}"));
    assert_eq!(response.status, 200);
    assert_eq!(
        response.headers["content-type"],
        "text/plain; charset=utf-8"
    );
    assert_eq!(listed(&response.body).peer, PEER);
    let pane = String::from_utf8(get(address, "/office/taskpane.html").body).expect("HTML");
    assert!(pane.contains(&format!("<title>{}</title>", canoa::brand::NAME)));
}

#[test]
fn the_add_ins_pages_refuse_a_site_built_for_another_path() {
    let bind = |name: &str, index: &str, office: bool| {
        let outside = Outside::new(name);
        std::fs::write(outside.site().join("index.html"), index).expect("an index");
        std::fs::create_dir_all(outside.site().join("icons")).expect("icons");
        let mut config = loopback(&outside.site());
        config.office = office;
        let bound = WebServer::bind_listing(&config, PEER, "noise", &[]);
        (outside, bound)
    };
    let page = |base: &str| format!("<!doctype html><head><BASE href=\"{base}\"></head>app");
    // The extension's build, asked for at /office/app/, would load nothing: the host says so instead of serving a blank pane.
    let (_site, bound) = bind("office-base-ui", &page("/ui/"), true);
    match bound {
        Err(WebError::OfficeBase(base)) => assert_eq!(base, "/ui/"),
        other => panic!("a site built for /ui/ was served: {:?}", other.err()),
    }
    let (_site, bound) = bind("office-base-ui-off", &page("/ui/"), false);
    assert!(
        bound.is_ok(),
        "with the add-in off any site is the site's own"
    );
    for base in ["/office/app/", "/"] {
        let (_site, bound) = bind("office-base-ok", &page(base), true);
        assert!(bound.is_ok(), "a site built for {base} is served");
    }
    let (_site, bound) = bind("office-base-none", "INDEX", true);
    assert!(bound.is_ok(), "a page with no base tag is served");
    let message = WebError::OfficeBase("/ui/".to_owned()).to_string();
    assert!(
        message.contains("/ui/") && message.contains("app/tool/build.py office"),
        "{message}"
    );
}

#[test]
fn the_add_ins_routes_are_the_sites_own_unless_the_setting_asks_for_them() {
    let (_site, address) = office_site("office-off", false, &[]);
    for path in [
        "/office/taskpane.html",
        "/office/dialog.js",
        "/office/icon-32.png",
    ] {
        assert_eq!(get(address, path).status, 404, "{path}");
    }
    let app = get(address, "/office/app/?mode=chat");
    assert_eq!(app.status, 200, "an app route, as any");
    assert_eq!(app.body, b"INDEX");
    let policy = &app.headers["content-security-policy"];
    assert_eq!(directives(policy)["frame-ancestors"], "'none'");
    assert_eq!(app.headers["x-frame-options"], "DENY");
    assert!(!policy.contains("static.microsoft"), "{policy}");
}

#[test]
fn the_task_pane_may_load_office_js_and_be_framed_by_office_and_nothing_else_may() {
    let (_site, address) = office_site("office-pane", true, &["https://*.officeapps.live.com"]);
    let pane = get(address, "/office/taskpane.html");
    assert_eq!(pane.status, 200);
    assert_eq!(pane.body, taskpane_file("taskpane.html"));
    assert_eq!(pane.headers["content-type"], "text/html; charset=utf-8");
    let policy = directives(&pane.headers["content-security-policy"]);
    assert_eq!(policy["script-src"], office_js_sources());
    assert_eq!(policy["connect-src"], office_js_sources());
    assert_eq!(policy["default-src"], "'none'");
    assert_eq!(policy["frame-src"], "'self'");
    assert_eq!(policy["object-src"], "'none'");
    let ancestors: Vec<&str> = policy["frame-ancestors"].split(' ').collect();
    for framer in [
        "https://outlook.office.com",
        "https://outlook.office365.com",
        "https://outlook.live.com",
        "https://*.office.com",
        "https://*.cloud.microsoft",
        "https://*.officeapps.live.com",
    ] {
        assert!(ancestors.contains(&framer), "{framer} in {ancestors:?}");
    }
    assert!(!ancestors.contains(&"'self'"), "{ancestors:?}");
    assert!(
        !pane.headers.contains_key("x-frame-options"),
        "{:?}",
        pane.headers
    );
    assert_eq!(pane.headers["x-content-type-options"], "nosniff");
    assert_eq!(pane.headers["cross-origin-opener-policy"], "same-origin");
    // The page names Office.js at the address the policy allows, and no other address: this host's own copy unless the build names
    // Microsoft's.
    let html = String::from_utf8(pane.body).expect("UTF-8");
    assert!(html.contains(&format!("src=\"{}\"", office_js_address())));
    assert_eq!(
        html.matches("https://").count(),
        usize::from(cfg!(office_js_cdn)),
        "{html}"
    );
}

#[test]
fn the_dialog_loads_office_js_and_keeps_its_link_to_its_opener_but_is_never_framed() {
    let (_site, address) = office_site("office-dialog", true, &[]);
    let dialog = get(address, "/office/dialog.html");
    assert_eq!(dialog.status, 200);
    assert_eq!(dialog.body, taskpane_file("dialog.html"));
    let policy = directives(&dialog.headers["content-security-policy"]);
    assert_eq!(policy["script-src"], office_js_sources());
    assert_eq!(policy["connect-src"], office_js_sources());
    assert_eq!(policy["frame-ancestors"], "'none'");
    assert!(!policy.contains_key("frame-src"));
    assert_eq!(dialog.headers["x-frame-options"], "DENY");
    assert!(
        !dialog.headers.contains_key("cross-origin-opener-policy"),
        "{:?}",
        dialog.headers
    );
}

#[test]
fn the_add_ins_scripts_are_this_origins_and_carry_the_usual_headers() {
    let (_site, address) = office_site("office-scripts", true, &[]);
    for name in ["taskpane.js", "relation.js", "dialog.js"] {
        let script = get(address, &format!("/office/{name}"));
        assert_eq!(script.status, 200, "{name}");
        assert_eq!(script.body, taskpane_file(name), "{name}");
        assert_eq!(
            script.headers["content-type"], "text/javascript; charset=utf-8",
            "{name}"
        );
        let policy = directives(&script.headers["content-security-policy"]);
        assert_eq!(policy["script-src"], "'self' 'wasm-unsafe-eval'", "{name}");
        assert_eq!(policy["frame-ancestors"], "'none'", "{name}");
        assert_eq!(script.headers["x-frame-options"], "DENY", "{name}");
    }
}

#[cfg(not(office_js_cdn))]
#[test]
fn office_js_and_the_files_it_loads_are_this_hosts_own_copy_of_the_pinned_files() {
    let (_site, address) = office_site("office-library", true, &[]);
    let folder = Path::new(env!("CANOA_OFFICE_JS_BUILT"));
    for name in [
        "office.js",
        "o15apptofilemappingtable.js",
        "outlook-web-16.01.js",
        "word-win32-16.01.js",
        "excel-mac-16.00.js",
        "powerpoint-web-16.00.js",
        "en-us/office_strings.js",
        "ja-jp/outlook_strings.js",
        "LICENSE.md",
    ] {
        let served = get(address, &format!("/office/js/{name}"));
        assert_eq!(served.status, 200, "{name}");
        // The mirror's layout: the library's files are under dist/, its license beside it.
        let source = if name == "LICENSE.md" {
            folder.join(name)
        } else {
            folder.join("dist").join(name)
        };
        assert_eq!(
            served.body,
            std::fs::read(source).expect("a mirrored file"),
            "{name}"
        );
        let kind = if name == "LICENSE.md" {
            "text/markdown; charset=utf-8"
        } else {
            "text/javascript; charset=utf-8"
        };
        assert_eq!(served.headers["content-type"], kind, "{name}");
        assert_eq!(served.headers["cache-control"], "max-age=3600", "{name}");
        // The usual policy, which names no origin but this one.
        let policy = &served.headers["content-security-policy"];
        assert!(!policy.contains("static.microsoft"), "{name}: {policy}");
    }
    // What the build does not carry (Microsoft's telemetry, sign-in calls) and what is not a file are not there.
    for path in [
        "/office/js/telemetry/oteljs_agave.js",
        "/office/js/ariatelemetry/aria-web-telemetry.js",
        "/office/js/webauth/webauth.browserauth.js",
        "/office/js/nothing.js",
        "/office/js/../taskpane.js",
    ] {
        assert_eq!(get(address, path).status, 404, "{path}");
    }
}

#[cfg(not(office_js_cdn))]
#[test]
fn the_files_the_list_says_the_pane_loads_are_carried_and_nothing_else() {
    let list: serde_json::Value = serde_json::from_slice(
        &std::fs::read(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("..")
                .join("..")
                .join("tools")
                .join("office_js.json"),
        )
        .expect("the list"),
    )
    .expect("JSON");
    let mut named: Vec<String> = list["carried"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|path| {
            let path = path.as_str().expect("a path");
            format!("js/{}", path.strip_prefix("dist/").unwrap_or(path))
        })
        .collect();
    let mut carried: Vec<String> = office::LIBRARY
        .iter()
        .map(|page| page.name().to_owned())
        .collect();
    named.sort();
    carried.sort();
    assert!(named.len() > 100, "{}", named.len());
    assert!(carried.contains(&"js/LICENSE.md".to_owned()));
    assert_eq!(carried, named);
}

#[cfg(office_js_cdn)]
#[test]
fn a_build_that_names_the_cdn_carries_no_office_js() {
    let (_site, address) = office_site("office-no-library", true, &[]);
    assert!(office::LIBRARY.is_empty());
    assert_eq!(get(address, "/office/js/office.js").status, 404);
}

#[test]
fn the_chat_only_app_may_be_framed_by_the_pane_and_office_but_runs_no_more_than_the_site_does() {
    let (_site, address) = office_site("office-app", true, &[]);
    let usual = get(address, "/");
    let normal = directives(&usual.headers["content-security-policy"]);
    for path in [
        "/office/app/",
        "/office/app",
        "/office/app/?mode=chat&relation=conversation:ab&label=Plan",
    ] {
        let app = get(address, path);
        assert_eq!(app.status, 200, "{path}");
        assert_eq!(app.body, b"INDEX", "{path}");
        let policy = directives(&app.headers["content-security-policy"]);
        for (name, value) in &normal {
            if *name != "frame-ancestors" {
                assert_eq!(policy[name], *value, "{path}: {name} is the site's own");
            }
        }
        assert!(
            policy["frame-ancestors"].starts_with("'self' https://outlook.office.com "),
            "{path}: {policy:?}"
        );
        assert!(!policy["script-src"].contains("microsoft"), "{path}");
        assert!(!app.headers.contains_key("x-frame-options"), "{path}");
        assert_eq!(app.headers["cache-control"], "no-cache", "{path}");
    }
}

#[test]
fn the_icons_may_be_drawn_by_office_from_its_own_origin() {
    let (_site, address) = office_site("office-icon", true, &[]);
    for size in ["16", "32", "64", "80"] {
        let icon = get(address, &format!("/office/icon-{size}.png"));
        assert_eq!(icon.status, 200, "{size}");
        assert_eq!(icon.body, b"PNG", "{size}");
        assert_eq!(icon.headers["content-type"], "image/png", "{size}");
        assert_eq!(
            icon.headers["cross-origin-resource-policy"], "cross-origin",
            "{size}"
        );
        assert!(
            !icon.headers["cache-control"].contains("no-store"),
            "{size}"
        );
    }
    // Another size is no icon of the add-in's, and the site's own icon keeps its headers.
    assert_eq!(get(address, "/office/icon-48.png").status, 404);
    let own = get(address, "/icons/Icon-192.png");
    assert_eq!(own.headers["cross-origin-resource-policy"], "same-origin");
}

#[test]
fn every_other_route_keeps_todays_headers_with_the_add_in_on() {
    let (_site, address) = office_site("office-others", true, &[]);
    let baseline = {
        let (_off, address) = office_site("office-baseline", false, &[]);
        get(address, "/").headers["content-security-policy"].clone()
    };
    for path in [
        "/",
        "/app.js",
        HOST_INDEX,
        "/sessions/abc",
        "/office",
        "/office/",
        "/office/app/deeper",
        "/office/other",
        "/office/taskpane.html/x",
        "/icons/Icon-192.png",
    ] {
        let reply = get(address, path);
        let policy = &reply.headers["content-security-policy"];
        assert_eq!(policy, &baseline, "{path}");
        assert_eq!(reply.headers["x-frame-options"], "DENY", "{path}");
        assert_eq!(
            reply.headers["cross-origin-opener-policy"], "same-origin",
            "{path}"
        );
        assert_eq!(
            reply.headers["cross-origin-resource-policy"], "same-origin",
            "{path}"
        );
    }
    assert_eq!(directives(&baseline)["frame-ancestors"], "'none'");
    assert_eq!(get(address, "/office/other.js").status, 404);
}

#[test]
fn an_origin_that_may_frame_the_add_in_is_one_origin_and_nothing_that_could_widen_it() {
    for good in [
        "https://a.example",
        "https://a.example:8443",
        "https://*.office.com",
        "https://*.officeapps.live.com:443",
        "https://box-1.example",
    ] {
        assert!(frame_source(good), "{good}");
    }
    for bad in [
        "http://a.example",
        "https://*.com",
        "https://*",
        "https://*.",
        "https://a.example/path",
        "https://a.example; script-src *",
        "https://a.example b.example",
        "https://a..example",
        "https://.a.example",
        "https://a.example:",
        "https://a.example:99999",
        "https://a*.example",
        "https://",
        "*.office.com",
        "'self'",
    ] {
        assert!(!frame_source(bad), "{bad}");
    }
    let mut config = loopback(&site());
    config.office = true;
    config.office_frames = vec!["https://*.com".to_owned()];
    assert!(matches!(
        WebServer::bind_listing(&config, PEER, "noise", &[]),
        Err(WebError::OfficeFrame)
    ));
}

// The add-in on the person's own computer: the page this server serves asks, from its own origin, for its key to be accepted.

use coqui_peer::storage::Folder;
use coqui_peer_webcrypto::{KeyMaterial, PeerId, TrustStore};
use std::collections::BTreeSet;

/// A server with the add-in on and an admission over a trust store of its own, which the test holds too.
struct Admitting {
    _outside: Outside,
    address: SocketAddr,
    store: Arc<TrustStore>,
    admitted: Arc<Mutex<BTreeSet<PeerId>>>,
}

fn admitting(name: &str, local: bool, hosts: &[&str]) -> Admitting {
    let outside = Outside::new(name);
    std::fs::create_dir_all(outside.dir.join("trust")).expect("a folder for the store");
    let store = Arc::new(TrustStore::open(Folder::at(outside.dir.join("trust"))));
    let admitted = Arc::new(Mutex::new(BTreeSet::new()));
    let mut config = loopback(&outside.site());
    config.office = true;
    config.office_local = local;
    config.hosts = hosts.iter().map(|host| (*host).to_owned()).collect();
    let admission = local.then(|| Admission::new(Arc::clone(&store), Arc::clone(&admitted)));
    let server =
        WebServer::bind_admitting(&config, PEER, "noise", &[], admission).expect("it binds");
    let address = server.local_addr();
    std::thread::spawn(move || server.run());
    Admitting {
        _outside: outside,
        address,
        store,
        admitted,
    }
}

/// A key that connected from `source` and was turned away.
fn waiting(store: &TrustStore, tag: u8, source: &str) -> PeerId {
    let key = KeyMaterial::new("noise", "PUBLIC KEY", vec![tag; 32]).expect("a key");
    store.record_waiting(&key, Some(source.parse().expect("an address")));
    key.id()
}

fn post(address: SocketAddr, path: &str, headers: &[(&str, &str)]) -> Reply {
    let mut request = format!("POST {path} HTTP/1.1\r\nConnection: close\r\nContent-Length: 0\r\n");
    for (name, value) in headers {
        request.push_str(&format!("{name}: {value}\r\n"));
    }
    request.push_str("\r\n");
    replies(address, request.as_bytes())
        .into_iter()
        .next()
        .expect("an answer")
}

/// What the page's own `fetch` sends.
const OWN: &[(&str, &str)] = &[
    ("Host", "127.0.0.1"),
    ("Origin", "http://127.0.0.1"),
    ("Sec-Fetch-Site", "same-origin"),
];

#[test]
fn a_key_that_connected_from_this_computer_is_accepted_when_its_own_page_asks() {
    let host = admitting("admit-ok", true, &[]);
    let id = waiting(&host.store, 1, "127.0.0.1:50001");
    assert!(!host.store.is_accepted(&id));
    let said = post(host.address, &format!("/office/admit?peer={id}"), OWN);
    assert_eq!(said.status, 200, "{}", String::from_utf8_lossy(&said.body));
    assert_eq!(said.headers["cache-control"], "no-store");
    assert!(host.store.is_accepted(&id));
    assert!(host.admitted.lock().unwrap().contains(&id));
    // Asked again, as after a restart that kept the store, it is the same answer.
    assert_eq!(
        post(host.address, &format!("/office/admit?peer={id}"), OWN).status,
        200
    );
}

#[test]
fn nothing_but_the_pages_own_request_for_a_key_that_connected_here_is_accepted() {
    let host = admitting("admit-refused", true, &["canoa.example"]);
    let near = waiting(&host.store, 2, "127.0.0.1:50002");
    let far = waiting(&host.store, 3, "203.0.113.9:50003");
    let unseen = KeyMaterial::new("noise", "PUBLIC KEY", vec![9; 32])
        .expect("a key")
        .id();
    let ask = format!("/office/admit?peer={near}");
    type Case<'a> = (&'a str, String, Vec<(&'a str, &'a str)>, u16);
    let cases: Vec<Case<'_>> = vec![
        // Another page, or none: the browser sends the page's own origin, and a page cannot send another's.
        ("no origin", ask.clone(), vec![("Host", "127.0.0.1")], 403),
        (
            "another origin",
            ask.clone(),
            vec![("Host", "127.0.0.1"), ("Origin", "https://evil.example")],
            403,
        ),
        (
            "the browser says cross-site",
            ask.clone(),
            vec![
                ("Host", "127.0.0.1"),
                ("Origin", "http://127.0.0.1"),
                ("Sec-Fetch-Site", "cross-site"),
            ],
            403,
        ),
        // A name that is not this computer's: a proxy, or a page whose name was pointed here.
        (
            "a name that is not loopback",
            ask.clone(),
            vec![
                ("Host", "canoa.example"),
                ("Origin", "http://canoa.example"),
            ],
            403,
        ),
        // A key that connected from elsewhere, one never seen, and what is no key.
        (
            "a key from another computer",
            format!("/office/admit?peer={far}"),
            OWN.to_vec(),
            403,
        ),
        (
            "a key never seen",
            format!("/office/admit?peer={unseen}"),
            OWN.to_vec(),
            404,
        ),
        ("no key", "/office/admit".to_owned(), OWN.to_vec(), 400),
        (
            "not a key",
            "/office/admit?peer=nope".to_owned(),
            OWN.to_vec(),
            400,
        ),
    ];
    for (what, path, headers, status) in cases {
        let said = post(host.address, &path, &headers);
        assert_eq!(said.status, status, "{what}");
    }
    assert!(!host.store.is_accepted(&near), "nothing above accepted it");
    assert!(!host.store.is_accepted(&far));
    assert!(host.admitted.lock().unwrap().is_empty());
}

#[test]
fn a_host_not_run_for_its_own_computer_has_no_such_route() {
    let host = admitting("admit-off", false, &[]);
    assert_eq!(post(host.address, "/office/admit?peer=x", OWN).status, 405);
    let index = get(host.address, HOST_INDEX);
    assert!(!String::from_utf8_lossy(&index.body).contains("admit"));
}

#[test]
fn only_a_page_reached_at_a_loopback_name_is_told_it_may_ask() {
    let host = admitting("admit-index", true, &["canoa.example"]);
    let asked = |name: &str| {
        let request =
            format!("GET {HOST_INDEX} HTTP/1.1\r\nHost: {name}\r\nConnection: close\r\n\r\n");
        let reply = replies(host.address, request.as_bytes())
            .into_iter()
            .next()
            .expect("an answer");
        listed(&reply.body)
    };
    assert_eq!(asked("127.0.0.1").admit.as_deref(), Some("/office/admit"));
    assert!(asked("canoa.example").admit.is_none());
}

#[test]
fn the_task_pane_is_served_over_tls_with_the_certificate_the_person_names() {
    let outside = Outside::new("office-tls");
    std::fs::create_dir_all(outside.site().join("icons")).expect("icons");
    let made =
        rcgen::generate_simple_self_signed(vec!["localhost".to_owned()]).expect("a certificate");
    let (cert, key) = (outside.dir.join("web.crt"), outside.dir.join("web.key"));
    std::fs::write(&cert, made.cert.pem()).expect("a certificate file");
    std::fs::write(&key, made.signing_key.serialize_pem()).expect("a key file");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&key, std::fs::Permissions::from_mode(0o600)).expect("private");
    }
    let mut config = loopback(&outside.site());
    config.office = true;
    config.tls = Some(WebTls::new(&cert, &key));
    let address = running(&config, &[]);

    let mut roots = rustls::RootCertStore::empty();
    roots.add(made.cert.der().clone()).expect("a root");
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let client = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .expect("versions")
        .with_root_certificates(roots)
        .with_no_client_auth();
    let name = rustls::pki_types::ServerName::try_from("localhost").expect("a name");
    let session = rustls::ClientConnection::new(Arc::new(client), name).expect("a session");
    let tcp = TcpStream::connect(address).expect("it connects");
    tcp.set_read_timeout(Some(Duration::from_secs(20)))
        .expect("a timeout");
    let mut tls = rustls::StreamOwned::new(session, tcp);
    tls.write_all(
        format!(
            "GET /office/taskpane.html HTTP/1.1\r\nHost: localhost:{}\r\nConnection: close\r\n\r\n",
            address.port()
        )
        .as_bytes(),
    )
    .expect("a request over TLS");
    let mut received = Vec::new();
    let _ = tls.read_to_end(&mut received);
    let (reply, end) = parse_reply(&received, false).expect("an answer over TLS");
    assert_eq!(reply.status, 200);
    let head_end = received
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .expect("a head")
        + 4;
    let body = &received[head_end..end.min(received.len())];
    assert!(
        String::from_utf8_lossy(body).contains("office.js"),
        "the task pane's page"
    );
    assert_eq!(
        reply.headers["content-security-policy"].contains("static.microsoft"),
        cfg!(office_js_cdn)
    );
}

#[test]
fn the_app_page_the_task_pane_frames_finds_the_hosts_list_beside_itself() {
    let host = admitting("admit-beside", true, &[]);
    let beside = get(host.address, office::APP_INDEX);
    assert_eq!(beside.status, 200);
    assert_eq!(beside.body, get(host.address, HOST_INDEX).body);
    assert_eq!(beside.headers["cache-control"], "no-store");
    // Only with the add-in on: otherwise that path is no more than the site's, which has no such file.
    let (_site, off) = office_site("beside-off", false, &[]);
    assert_eq!(get(off, office::APP_INDEX).status, 404);
}

/// `GET path` with the extra headers, `Connection: close`.
fn get_with(address: SocketAddr, path: &str, extra: &[(&str, &str)]) -> Reply {
    let mut request = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n");
    for (name, value) in extra {
        request.push_str(&format!("{name}: {value}\r\n"));
    }
    request.push_str("\r\n");
    replies(address, request.as_bytes())
        .into_iter()
        .next()
        .expect("an answer")
}

fn gzipped(bytes: &[u8]) -> Vec<u8> {
    use std::io::Write as _;
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
    encoder.write_all(bytes).expect("it compresses");
    encoder.finish().expect("it finishes")
}

#[test]
fn accept_encoding_takes_a_coding_only_when_it_names_it_or_a_wildcard_with_a_quality() {
    use super::assets::accepts_for_test as accepts;
    assert!(accepts("gzip", "gzip"));
    assert!(accepts("deflate, gzip;q=0.5, br", "gzip"));
    assert!(accepts("GZIP", "gzip"));
    assert!(accepts("*", "br"));
    assert!(accepts("gzip;q=0, *", "br"));
    assert!(!accepts("gzip;q=0", "gzip"));
    assert!(!accepts("gzip;q=0, *", "gzip"));
    assert!(!accepts("identity", "gzip"));
    assert!(!accepts("", "gzip"));
}

#[test]
fn a_file_the_build_coded_is_sent_in_the_coding_the_browser_takes_and_never_otherwise() {
    let outside = Outside::new("coding");
    let site = outside.site();
    let code = "function start() { return 'a script that compresses well'; }\n".repeat(200);
    std::fs::write(site.join("main.dart.js"), &code).expect("a script");
    std::fs::write(site.join("main.dart.js.gz"), gzipped(code.as_bytes())).expect("its gzip");
    std::fs::write(site.join("plain.js"), &code).expect("a script with no other form");
    let address = running(&loopback(&site), &[]);

    let raw = get(address, "/main.dart.js");
    assert_eq!(raw.status, 200);
    assert_eq!(raw.body, code.as_bytes());
    assert!(!raw.headers.contains_key("content-encoding"));
    assert_eq!(raw.headers["vary"], "Accept-Encoding");

    let coded = get_with(
        address,
        "/main.dart.js",
        &[("Accept-Encoding", "gzip, deflate")],
    );
    assert_eq!(coded.status, 200);
    assert_eq!(coded.headers["content-encoding"], "gzip");
    assert_eq!(coded.headers["vary"], "Accept-Encoding");
    assert_eq!(
        coded.headers["content-type"],
        "text/javascript; charset=utf-8"
    );
    assert_eq!(
        coded.headers["content-length"],
        coded.body.len().to_string()
    );
    assert!(coded.body.len() < code.len() / 4, "{}", coded.body.len());
    let mut plain = String::new();
    std::io::Read::read_to_string(
        &mut flate2::read::GzDecoder::new(coded.body.as_slice()),
        &mut plain,
    )
    .expect("a gzip of the script");
    assert_eq!(plain, code);
    // Each form has its own tag, so one never answers for the other.
    assert_ne!(coded.headers["etag"], raw.headers["etag"]);

    for refused in ["gzip;q=0", "identity", "br"] {
        let again = get_with(address, "/main.dart.js", &[("Accept-Encoding", refused)]);
        assert_eq!(again.body, code.as_bytes(), "{refused}");
        assert!(!again.headers.contains_key("content-encoding"), "{refused}");
    }

    // A file with no coded form is not marked as one that varies.
    let alone = get_with(address, "/plain.js", &[("Accept-Encoding", "gzip")]);
    assert_eq!(alone.body, code.as_bytes());
    assert!(!alone.headers.contains_key("content-encoding"));
    assert!(!alone.headers.contains_key("vary"));

    // The tag of the coded form is the one a browser holding it asks about.
    let tag = coded.headers["etag"].clone();
    let unchanged = get_with(
        address,
        "/main.dart.js",
        &[("Accept-Encoding", "gzip"), ("If-None-Match", &tag)],
    );
    assert_eq!(unchanged.status, 304);
    assert_eq!(unchanged.headers["etag"], tag);
    // The raw form's tag does not answer for the coded one.
    let other = get_with(
        address,
        "/main.dart.js",
        &[
            ("Accept-Encoding", "gzip"),
            ("If-None-Match", &raw.headers["etag"]),
        ],
    );
    assert_eq!(other.status, 200);
}

#[test]
fn brotli_is_chosen_over_gzip_when_both_are_taken_and_written() {
    let outside = Outside::new("brotli");
    let site = outside.site();
    let code = "0123456789abcdef".repeat(400);
    std::fs::write(site.join("a.wasm"), &code).expect("a module");
    std::fs::write(site.join("a.wasm.gz"), gzipped(code.as_bytes())).expect("its gzip");
    std::fs::write(site.join("a.wasm.br"), b"stand-in for brotli bytes").expect("its brotli");
    let address = running(&loopback(&site), &[]);
    let both = get_with(address, "/a.wasm", &[("Accept-Encoding", "gzip, br")]);
    assert_eq!(both.headers["content-encoding"], "br");
    assert_eq!(both.body, b"stand-in for brotli bytes");
    let only = get_with(address, "/a.wasm", &[("Accept-Encoding", "gzip")]);
    assert_eq!(only.headers["content-encoding"], "gzip");
    let wild = get_with(address, "/a.wasm", &[("Accept-Encoding", "*")]);
    assert_eq!(wild.headers["content-encoding"], "br");
}

#[test]
fn a_coded_file_older_than_its_original_or_no_smaller_is_never_sent() {
    let outside = Outside::new("stale-coding");
    let site = outside.site();
    let code = "x".repeat(4000);
    std::fs::write(site.join("old.js.gz"), gzipped(code.as_bytes())).expect("a gzip");
    // The original is written after its gzip, as when the script was rebuilt and the gzip left behind.
    std::thread::sleep(Duration::from_millis(50));
    std::fs::write(site.join("old.js"), &code).expect("a script");
    std::fs::write(site.join("big.js"), "tiny").expect("a script");
    std::fs::write(site.join("big.js.gz"), gzipped(&[b'y'; 4000])).expect("a larger gzip");
    let address = running(&loopback(&site), &[]);
    for path in ["/old.js", "/big.js"] {
        let answered = get_with(address, path, &[("Accept-Encoding", "gzip")]);
        assert_eq!(answered.status, 200, "{path}");
        assert!(!answered.headers.contains_key("content-encoding"), "{path}");
        assert!(!answered.headers.contains_key("vary"), "{path}");
    }
}

#[test]
fn a_coded_form_keeps_the_caching_of_its_file() {
    let outside = Outside::new("coded-caching");
    let site = outside.site();
    let code = "z".repeat(4000);
    for name in ["main.dart.3f9a1b2c.js", "flutter_bootstrap.js"] {
        std::fs::write(site.join(name), &code).expect("a script");
        std::fs::write(site.join(format!("{name}.gz")), gzipped(code.as_bytes())).expect("a gzip");
    }
    let address = running(&loopback(&site), &[]);
    for (path, cache) in [
        (
            "/main.dart.3f9a1b2c.js",
            "public, max-age=31536000, immutable",
        ),
        ("/flutter_bootstrap.js", "no-cache"),
    ] {
        let answered = get_with(address, path, &[("Accept-Encoding", "gzip")]);
        assert_eq!(answered.headers["content-encoding"], "gzip", "{path}");
        assert_eq!(answered.headers["cache-control"], cache, "{path}");
    }
}
