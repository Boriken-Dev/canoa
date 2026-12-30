//! An account given a route while the host runs: its usage and model reads follow canoa.cfg as it is now, through a stand-in
//! proxy on loopback, and a route that cannot be resolved sends them nowhere else. One host, since the routes are the process's.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

mod linked;
mod sealed;
mod support;

use std::io::{Read as _, Write as _};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

use canoa_host::Link;
use linked::{Hosted, next, send};
use sealed::{App, Typed};
use serde_json::{Value, json};
use support::{example, quoted};

/// The request lines a stand-in was asked, a `CONNECT` and what came through it each once.
type Asked = Arc<Mutex<Vec<String>>>;

/// The head of the next request on `stream`, as far as it came.
fn head(stream: &mut TcpStream) -> String {
    let mut bytes = Vec::new();
    let mut chunk = [0_u8; 1024];
    while !bytes.windows(4).any(|window| window == b"\r\n\r\n") {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => bytes.extend_from_slice(&chunk[..n]),
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// A loopback address that answers every request with one model. It is the origin an account's `base_url` names and, when it is
/// asked to tunnel or given a whole address, the proxy: it then answers for the origin itself.
fn standin() -> (SocketAddr, Asked) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let address = listener.local_addr().expect("its address");
    let asked = Asked::default();
    let kept = Arc::clone(&asked);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let kept = Arc::clone(&kept);
            std::thread::spawn(move || {
                let mut request = head(&mut stream);
                let note = |request: &str| {
                    let line = request.lines().next().unwrap_or_default().to_owned();
                    kept.lock().expect("not poisoned").push(line);
                };
                note(&request);
                if request.starts_with("CONNECT ") {
                    let _ = stream.write_all(b"HTTP/1.1 200 Connection established\r\n\r\n");
                    request = head(&mut stream);
                    note(&request);
                }
                let body =
                    r#"{"data":[{"id":"standin-small","display_name":"Small"}],"has_more":false}"#;
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            });
        }
    });
    (address, asked)
}

fn count(asked: &Asked) -> usize {
    asked.lock().expect("not poisoned").len()
}

fn call(link: &Link, id: u64, method: &str, params: &Value) -> Result<Value, Value> {
    send(
        link,
        &json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}),
    );
    loop {
        let message = next(link).expect("an answer");
        if message["id"] == id && message.get("method").is_none() {
            return match message.get("error") {
                Some(error) => Err(error.clone()),
                None => Ok(message["result"].clone()),
            };
        }
    }
}

/// `text` with `lines` as the first lines of the account `work`.
fn under_work(text: &str, lines: &str) -> String {
    let at = text.find("[host.accounts.work]").expect("the account");
    let end = at + text[at..].find('\n').expect("a line") + 1;
    let mut text = text.to_owned();
    text.insert_str(end, lines);
    text
}

/// Makes the account `work` from a key typed sealed, read from `origin`, and offers it to the entry `Claude`.
fn add_work(host: &Hosted, link: &Link, origin: SocketAddr) {
    let secret = host.local.link_secret().expect("the host minted a secret");
    let app = App::new(&secret[..]);
    send(
        link,
        &json!({"jsonrpc": "2.0", "id": 1, "method": "accounts/add",
            "params": {"name": "work", "provider": "anthropic_accounts", "method": "api-key"}}),
    );
    let typed = Typed::Fills(&[("api_key", "sk-ant-test-0123456789")]);
    loop {
        let message = next(link).expect("progress");
        if message["method"] == "_coqui_acp/secret_request" {
            let result = app.answer(&message["params"], &typed).expect("typed");
            send(
                link,
                &json!({"jsonrpc": "2.0", "id": message["id"], "result": result}),
            );
        } else if message["id"] == 1 && message.get("method").is_none() {
            assert!(message.get("error").is_none(), "{message}");
            break;
        }
    }
    // Named before anything reads the account, so no test asks the vendor.
    let file = host.scratch.0.join("canoa.cfg");
    let text = std::fs::read_to_string(&file).expect("canoa.cfg");
    let at_origin = format!("settings = {{ base_url = \"http://{origin}\" }}\n");
    std::fs::write(&file, under_work(&text, &at_origin)).expect("written");
    call(
        link,
        2,
        "accounts/offer",
        &json!({"entry": "Claude", "accounts": ["work"]}),
    )
    .expect("offered");
}

/// `before` with the account `work` given the route `route`, and the route `corp` defined as a proxy at `proxy` that loopback
/// goes through too.
fn given(before: &str, route: &str, proxy: SocketAddr) -> String {
    let text = under_work(before, &format!("route = \"{route}\"\n"));
    format!(
        "{text}\n[network.routes.corp]\nprovider = \"manual\"\nsettings = {{ all_proxy = \"http://{proxy}\", no_proxy = [\"<-loopback>\"] }}\n"
    )
}

#[test]
fn an_account_given_a_route_in_the_running_hosts_canoa_cfg_is_read_by_it() {
    let claude = example("harness_standin", false);
    let host = Hosted::start_with_setup(
        |dir| {
            let program = dir.join(format!("claude{}", std::env::consts::EXE_SUFFIX));
            std::fs::copy(&claude, &program).expect("the stand-in is copied");
            format!(
                "[secrets]\naccounts = \"file\"\n\n[host.agents.Claude]\nharness = \"claude\"\nexecutable = {}\n{}",
                quoted(&program.to_string_lossy()),
                support::antigravity_entry(dir, &program),
            )
        },
        &[],
    );
    let link = host.local.open("@control").expect("a link");
    let (origin, direct) = standin();
    let (proxy, proxied) = standin();
    add_work(&host, &link, origin);
    let file = host.scratch.0.join("canoa.cfg");
    let before = std::fs::read_to_string(&file).expect("canoa.cfg");
    let directly = count(&direct);

    // The person's own edit, with the host running: the account has a route now.
    std::fs::write(&file, given(&before, "corp", proxy)).expect("written");
    let read = call(&link, 3, "usage/read", &json!({"account": "work"})).expect("read");
    let after_usage = count(&proxied);
    assert!(
        after_usage >= 1,
        "the usage was not read through the account's route: {read}, direct {:?}",
        direct.lock().expect("not poisoned")
    );
    let listed = call(
        &link,
        4,
        "options/choices",
        &json!({"entry": "Claude", "account": "work"}),
    )
    .expect("asked as work");
    assert_eq!(listed["known"], true, "{listed}");
    // The usage page reads the list beside the figures, so the entry's own question may be answered from what it kept.
    let asked = proxied.lock().expect("not poisoned").clone();
    assert!(
        asked.iter().any(|line| line.contains("/v1/models")),
        "the models were not read through the account's route: {listed}, {asked:?}"
    );
    assert_eq!(
        count(&direct),
        directly,
        "{:?}",
        direct.lock().expect("not poisoned")
    );

    // A route the file does not define: nothing is sent by any other.
    let through_proxy = count(&proxied);
    std::fs::write(&file, given(&before, "nowhere", proxy)).expect("written");
    let read = call(&link, 5, "usage/read", &json!({"account": "work"}));
    let listed = call(
        &link,
        6,
        "options/choices",
        &json!({"entry": "Claude", "account": "work"}),
    );
    assert_eq!(
        (count(&direct), count(&proxied)),
        (directly, through_proxy),
        "a route that is not known sent a request: {read:?} {listed:?}"
    );
    let said = format!("{read:?}");
    assert!(said.contains("nowhere"), "{said}");
    // The models listed by the route before are no answer now.
    let models = listed.unwrap_or_else(|error| error);
    assert_ne!(models["known"], true, "{models}");
    assert!(models.to_string().contains("nowhere"), "{models}");
    host.stop();
}
