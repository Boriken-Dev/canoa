//! The add-in on the person's own computer, through a real host: the home's secret is asked for when the configuration says so, and
//! a page's key stays admitted across a restart, with its grants. No Office client runs; the requests are the page's own.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

mod linked;
mod support;

use std::io::{Read as _, Write as _};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use linked::{Hosted, entry};
use serde_json::{Value, json};

fn site() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("site")
}

fn config(secret: bool) -> impl FnOnce(&Path) -> String {
    move |_| {
        let mut text = entry("agent", "");
        text.push_str("[host.control]\nlisten = \"127.0.0.1:0\"\n");
        text.push_str("[host.web]\nlisten = \"127.0.0.1:0\"\noffice = true\noffice_local = true\n");
        if secret {
            text.push_str("office_secret = true\n");
        }
        text
    }
}

/// The ids of the page keys the home's state database holds as admitted, read as another program would read the file.
fn admitted_keys(home: &Path) -> Vec<String> {
    let file = home.join("state.sqlite3");
    let database = coqui_db::Database::builder(coqui_db::Location::file(&file))
        .read_only(true)
        .open()
        .expect("the state database opens");
    database
        .read_statement("SELECT peer FROM admitted_pages", &[])
        .expect("the table is read")
        .rows
        .iter()
        .map(|row| row.text(0).expect("a key"))
        .collect()
}

/// The address of the web server, once `serve` has printed it.
fn authority(host: &Hosted) -> String {
    let until = Instant::now() + Duration::from_secs(20);
    loop {
        let found = host
            .printed
            .lock()
            .expect("not poisoned")
            .iter()
            .find_map(|line| line["web"].as_str().map(str::to_owned));
        if let Some(url) = found {
            return url
                .strip_prefix("http://")
                .expect("an http address")
                .to_owned();
        }
        assert!(Instant::now() < until, "the web address is printed");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The status and JSON of `POST path`, as the page's own `fetch` sends it, with `extra` headers.
fn post(authority: &str, path: &str, extra: &[(&str, &str)]) -> (u16, Value) {
    let mut tcp = TcpStream::connect(authority).expect("it connects");
    tcp.set_read_timeout(Some(Duration::from_secs(20)))
        .expect("a timeout");
    let mut request = format!(
        "POST {path} HTTP/1.1\r\nHost: {authority}\r\nOrigin: http://{authority}\r\nSec-Fetch-Site: same-origin\r\nContent-Length: 0\r\nConnection: close\r\n"
    );
    for (name, value) in extra {
        request.push_str(&format!("{name}: {value}\r\n"));
    }
    request.push_str("\r\n");
    tcp.write_all(request.as_bytes()).expect("sent");
    let mut received = Vec::new();
    let _ = tcp.read_to_end(&mut received);
    let text = String::from_utf8_lossy(&received).into_owned();
    let status = text
        .split(' ')
        .nth(1)
        .and_then(|status| status.parse().ok())
        .expect("a status");
    let body = text.split_once("\r\n\r\n").map_or("", |(_, body)| body);
    (status, serde_json::from_str(body).unwrap_or(Value::Null))
}

#[test]
fn with_the_secret_on_the_page_is_refused_without_it_and_asked_about_its_key_with_it() {
    let host = Hosted::start_with_setup(config(true), &["--web", &site().to_string_lossy()]);
    let authority = authority(&host);
    let secret = std::fs::read_to_string(host.scratch.0.join("home").join("office").join("secret"))
        .expect("the host made the secret in its home");
    let secret = secret.trim();
    assert_eq!(secret.len(), 64);
    let unknown = format!("sha256:{}", "ab".repeat(32));
    let admit = format!("/office/admit?peer={unknown}");

    let (status, said) = post(&authority, &admit, &[]);
    assert_eq!(status, 403, "no secret");
    assert!(
        said["said"].as_str().unwrap_or_default().contains("secret"),
        "{said}"
    );
    assert_eq!(
        post(
            &authority,
            &admit,
            &[("X-Canoa-Office-Key", &"0".repeat(64))]
        )
        .0,
        403,
        "another secret"
    );
    assert_eq!(
        post(&authority, &admit, &[("X-Canoa-Office-Key", secret)]).0,
        404,
        "with the secret the request is looked at: this key never connected"
    );
    host.stop();
}

#[test]
fn a_pages_key_stays_admitted_across_a_restart_with_its_grants() {
    let (guest, stranger) = (support::key(), support::key());
    let first = Hosted::start_with_setup(config(false), &["--web", &site().to_string_lossy()]);
    let line = first
        .line_of("@control")
        .expect("the control channel is served");
    let peer = line["peer"]
        .as_str()
        .expect("the host's id")
        .parse()
        .expect("an id");
    let url_of = |host: &Hosted| {
        host.line_of("@control").expect("a control line")["url"]
            .as_str()
            .expect("an address")
            .to_owned()
    };
    let ledger = |host: &Hosted, who: &_| {
        support::with_link(&url_of(host), who, peer, |rpc| {
            rpc.request("ledger/list", json!({"limit": 1}))
        })
    };
    let works = |answer: Result<Result<Value, Value>, String>| matches!(answer, Ok(Ok(_)));

    // The page's key connects once and is turned away, asks to be admitted, and then has the control channel.
    assert!(!works(ledger(&first, &guest)));
    let (status, _) = post(
        &authority(&first),
        &format!("/office/admit?peer={}", guest.peer_id()),
        &[],
    );
    assert_eq!(status, 200);
    assert!(works(ledger(&first, &guest)));
    let kept = admitted_keys(&first.scratch.0.join("home"));
    assert!(
        kept.contains(&guest.peer_id().to_string()),
        "the admitted keys are kept in the home's state database: {kept:?}"
    );
    first.stop();
    first
        .ended
        .join()
        .expect("the host ended")
        .expect("it ended well");

    // The host starts again on the same home: the key is held as the page's at once, with no request.
    let second = Hosted::start_in_setup(
        first.scratch,
        config(false),
        &["--web", &site().to_string_lossy()],
    );
    assert!(
        works(ledger(&second, &guest)),
        "a restart needs no new admission"
    );
    // A key that never asked is not held, whatever the file says of others.
    assert!(!works(ledger(&second, &stranger)));
    second.stop();
}

/// What the native door's `@hello` answers, as a program on this computer asks it.
fn door_hello(home: &Path) -> Value {
    use coqui_transport::Channel as _;
    let name = canoa_host::native::door_name(home).expect("a door name");
    let channel =
        canoa_host::pipe::PipeChannel::connect(&name, 64 * 1024).expect("the door answers");
    channel
        .send(br#"{"canoa_native":1,"open":"@hello","origin":""}"#)
        .expect("sent");
    let reply = channel
        .receive(Some(Duration::from_secs(10)))
        .expect("an answer")
        .expect("a message");
    serde_json::from_slice(&reply).expect("JSON")
}

#[test]
fn the_native_door_says_where_the_web_app_is_so_the_add_in_needs_no_address() {
    let host = Hosted::start_with_setup(config(false), &["--web", &site().to_string_lossy()]);
    let authority = authority(&host);
    let port = authority.rsplit(':').next().expect("a port");
    let hello = door_hello(&host.scratch.0.join("home"));
    assert_eq!(
        hello["web_app"],
        json!({ "url": format!("http://localhost:{port}"), "office": true, "office_local": true }),
        "{hello}"
    );
}

#[test]
fn a_door_with_no_web_app_says_none() {
    let host = Hosted::start_with_setup(|_| entry("agent", ""), &[]);
    let hello = door_hello(&host.scratch.0.join("home"));
    assert!(hello.get("web_app").is_none(), "{hello}");
}

/// What `command` ends with, run by the agent of `rpc`'s session as its own tool would run it.
fn run_by_the_agent<C: coqui_transport::Channel>(
    rpc: &support::Rpc<'_, C>,
    session: &str,
    command: &[&str],
) -> String {
    rpc.prompt(session, &format!("Run {}", json!(command)))
        .expect("the agent ran it")
}

/// The request is judged by where it comes from and its headers, which any program of the person's account can send, one that an
/// agent started included: `docs/host.md` says so. `canoa accept`, from the same agent, does as much for a key.
#[test]
fn the_request_for_a_key_is_taken_from_any_program_of_the_persons_account() {
    let config = format!(
        "[host.agents.agent]\nprogram = {}\nargs = [\"--scripted\"]\n[host.control]\nlisten = \"127.0.0.1:0\"\n[host.web]\nlisten = \"127.0.0.1:0\"\noffice = true\noffice_local = true\n",
        support::quoted(&support::example("stdio_agent", false).to_string_lossy())
    );
    let host = support::Host::start_with(&config, 2, &["--web", &site().to_string_lossy()], &[]);
    let line: Value = serde_json::from_str(&host.next_line()).expect("JSON");
    let authority = line["web"]
        .as_str()
        .and_then(|url| url.strip_prefix("http://"))
        .expect("the web address");
    let person = support::key();
    host.pair(&person);
    let (program, peer) = (support::host_binary(), host.peer.to_string());
    let method = support::method().name();
    let dir = support::cwd(&host.scratch);

    support::with_link(host.url("agent"), &person, host.peer, |rpc| {
        rpc.initialize().expect("the agent answers");
        let opened = rpc
            .request("session/new", json!({"cwd": dir, "mcpServers": []}))
            .expect("a session");
        let session = opened["sessionId"].as_str().expect("a session id");
        let peers = || String::from_utf8_lossy(&host.command(&["peers"]).stdout).into_owned();
        // A key the agent makes, which connects, is turned away and waits. The host records one new waiting key a second from
        // one address, so a key that comes right after another connects again until it is listed.
        let connected = |file: &str| {
            let file = host.scratch.0.join(file).to_string_lossy().into_owned();
            let id = run_by_the_agent(
                rpc,
                session,
                &[program, "id", "--method", method, "--identity", &file],
            );
            let id = id.strip_prefix("exit 0: ").expect("an id").to_owned();
            let until = Instant::now() + support::WAIT;
            loop {
                run_by_the_agent(
                    rpc,
                    session,
                    &[
                        program,
                        "dial",
                        host.url("@control"),
                        "--identity",
                        &file,
                        "--peer",
                        &peer,
                        "--",
                        program,
                        "--version",
                    ],
                );
                let listed = peers();
                if listed.contains(&id) {
                    break id;
                }
                assert!(Instant::now() < until, "{id} never waits: {listed}");
            }
        };
        let state = |id: &str| {
            let listed = peers();
            listed
                .lines()
                .find(|line| line.contains(id))
                .unwrap_or_else(|| panic!("{id} is known: {listed}"))
                .to_owned()
        };

        let asked = connected("asked.key");
        assert!(state(&asked).contains("waiting"), "{}", state(&asked));
        let said = run_by_the_agent(
            rpc,
            session,
            &[
                "curl",
                "-s",
                "-X",
                "POST",
                "-H",
                &format!("Origin: http://{authority}"),
                &format!("http://{authority}/office/admit?peer={asked}"),
            ],
        );
        assert!(said.contains("\"admitted\":true"), "{said}");
        assert!(state(&asked).contains("accepted"), "{}", state(&asked));
        assert_eq!(
            admitted_keys(&host.home()),
            [asked],
            "held with the page's grants"
        );

        let named = connected("named.key");
        assert!(state(&named).contains("waiting"), "{}", state(&named));
        let listed = run_by_the_agent(rpc, session, &[program, "peers"]);
        assert!(listed.contains(&named), "the agent's home is the test's");
        let said = run_by_the_agent(rpc, session, &[program, "accept", &named, "--own"]);
        assert!(said.contains("one of your own devices"), "{said}");
    })
    .expect("a link");
}
