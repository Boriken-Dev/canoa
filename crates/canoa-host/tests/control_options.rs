//! `options/choices` on the control channel: what an entry lists before a session starts, for a client with no host of its own
//! to run `canoa options` on, asked as an account when one is named.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

mod linked;
mod sealed;
mod support;

use canoa_host::Link;
use linked::{Hosted, next, send};
use sealed::{App, Typed};
use serde_json::{Value, json};
use support::{example, quoted};

fn host() -> Hosted {
    let claude = example("harness_standin", false);
    let agent = example("stdio_agent", false);
    Hosted::start_with_setup(
        |dir| {
            let program = dir.join(format!("claude{}", std::env::consts::EXE_SUFFIX));
            std::fs::copy(&claude, &program).expect("the stand-in is copied");
            format!(
                "[secrets]\naccounts = \"file\"\n\n[host.agents.Claude]\nharness = \"claude\"\nexecutable = {}\n\n[host.agents.Probe]\nprogram = {}\nargs = [\"--scripted\"]\n{}",
                quoted(&program.to_string_lossy()),
                quoted(&agent.to_string_lossy()),
                support::antigravity_entry(dir, &program),
            )
        },
        &[],
    )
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

/// A loopback address that answers every request with `body`, which an account's `base_url` names so no test asks Anthropic.
fn answering(body: &'static str) -> std::net::SocketAddr {
    let provider = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
    let address = provider.local_addr().expect("its address");
    std::thread::spawn(move || {
        for stream in provider.incoming() {
            let Ok(mut stream) = stream else { return };
            let mut head = [0_u8; 2048];
            let _ = std::io::Read::read(&mut stream, &mut head);
            let _ = std::io::Write::write_all(
                &mut stream,
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            );
        }
    });
    address
}

/// Held for a whole test: a host that writes its settings has every host of the process read the listings again, which would show
/// in the requests another test counts.
fn turn() -> std::sync::MutexGuard<'static, ()> {
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
    TURN.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Gives the account `work` of the host's canoa.cfg the address `address` as its `base_url`.
fn point_work_at(host: &Hosted, address: std::net::SocketAddr) {
    let file = host.scratch.0.join("canoa.cfg");
    let mut text = std::fs::read_to_string(&file).expect("canoa.cfg");
    let at = text.find("[host.accounts.work]").expect("the account");
    let end = at + text[at..].find('\n').expect("a line") + 1;
    text.insert_str(
        end,
        &format!("settings = {{ base_url = \"http://{address}\" }}\n"),
    );
    std::fs::write(&file, text).expect("written");
}

fn model_ids(answer: &Value) -> Vec<&str> {
    answer["models"]
        .as_array()
        .expect("models")
        .iter()
        .filter_map(|model| model["id"].as_str())
        .collect()
}

#[test]
fn a_harness_entry_and_a_probed_program_list_their_models_over_the_link() {
    let _turn = turn();
    let host = host();
    let link = host.local.open("@control").expect("a link");
    let claude = call(&link, 1, "options/choices", &json!({"entry": "Claude"})).expect("asked");
    assert_eq!(claude["known"], true, "{claude}");
    assert_eq!(claude["models"][0]["id"], "standin-small", "{claude}");
    let probe = call(&link, 2, "options/choices", &json!({"entry": "Probe"})).expect("asked");
    assert_eq!(probe["known"], true, "{probe}");
    assert_eq!(
        model_ids(&probe),
        ["default", "fast", "refuse-me"],
        "{probe}"
    );
    let missing = call(&link, 3, "options/choices", &json!({"entry": "Nobody"})).expect_err("none");
    assert_eq!(missing["code"], -32003, "{missing}");
    let bare = call(&link, 4, "options/choices", &json!({})).expect_err("no entry");
    assert_eq!(bare["code"], -32602, "{bare}");
    host.stop();
}

#[test]
fn an_entry_is_asked_as_an_account_it_offers_and_not_as_one_it_does_not_have() {
    let _turn = turn();
    let host = host();
    let link = host.local.open("@control").expect("a link");
    let secret = host.local.link_secret().expect("the host minted a secret");
    let app = App::new(&secret[..]);
    let params = json!({"name": "work", "provider": "anthropic_accounts", "method": "api-key"});
    let line = json!({"jsonrpc": "2.0", "id": 1, "method": "accounts/add", "params": params});
    send(&link, &line);
    let typed = Typed::Fills(&[("api_key", "sk-ant-test-0123456789")]);
    loop {
        let message = next(&link).expect("progress");
        if message["method"] == "_coqui_acp/secret_request" {
            let result = app.answer(&message["params"], &typed).expect("typed");
            send(
                &link,
                &json!({"jsonrpc": "2.0", "id": message["id"], "result": result}),
            );
        } else if message["id"] == 1 && message.get("method").is_none() {
            assert!(message.get("error").is_none(), "{message}");
            break;
        }
    }
    point_work_at(
        &host,
        answering(r#"{"data":[{"id":"standin-small","display_name":"Small"}]}"#),
    );
    call(
        &link,
        2,
        "accounts/offer",
        &json!({"entry": "Claude", "accounts": ["work"]}),
    )
    .expect("offered");
    let as_work = call(
        &link,
        3,
        "options/choices",
        &json!({"entry": "Claude", "account": "work"}),
    )
    .expect("asked as work");
    assert_eq!(as_work["known"], true, "{as_work}");
    assert!(as_work.get("signed_out").is_none(), "{as_work}");
    let other = call(
        &link,
        4,
        "options/choices",
        &json!({"entry": "Claude", "account": "nobody"}),
    )
    .expect("answered");
    assert_eq!(other["known"], false, "{other}");
    assert_eq!(other["unknown_kind"], "failed", "{other}");
    host.stop();
}

#[test]
fn an_account_with_no_session_is_read_on_demand_and_a_name_the_host_lacks_is_refused() {
    let _turn = turn();
    let host = host();
    let link = host.local.open("@control").expect("a link");
    let secret = host.local.link_secret().expect("the host minted a secret");
    let app = App::new(&secret[..]);
    send(
        &link,
        &json!({"jsonrpc": "2.0", "id": 1, "method": "accounts/add",
            "params": {"name": "work", "provider": "anthropic_accounts", "method": "api-key"}}),
    );
    let typed = Typed::Fills(&[("api_key", "sk-ant-test-0123456789")]);
    loop {
        let message = next(&link).expect("progress");
        if message["method"] == "_coqui_acp/secret_request" {
            let result = app.answer(&message["params"], &typed).expect("typed");
            send(
                &link,
                &json!({"jsonrpc": "2.0", "id": message["id"], "result": result}),
            );
        } else if message["id"] == 1 && message.get("method").is_none() {
            break;
        }
    }
    let listed = call(&link, 2, "accounts/list", &json!({})).expect("listed");
    let id = listed["accounts"][0]["id"].clone();
    // The key is read from the address its account names, so a loopback stand-in answers in place of the provider.
    point_work_at(&host, answering("{}"));
    let read = call(&link, 3, "usage/read", &json!({"account": "work"})).expect("read");
    assert_eq!(read["account"]["account"], id, "{read}");
    assert!(read["account"]["supported"].is_boolean(), "{read}");
    let missing = call(&link, 4, "usage/read", &json!({"account": "nobody"})).expect_err("none");
    assert_eq!(missing["code"], -32003, "{missing}");
    host.stop();
}

/// As [`answering`], and how many requests it has been asked.
fn counting(
    body: &'static str,
) -> (
    std::net::SocketAddr,
    std::sync::Arc<std::sync::atomic::AtomicUsize>,
) {
    let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let provider = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
    let address = provider.local_addr().expect("its address");
    let counted = std::sync::Arc::clone(&asked);
    std::thread::spawn(move || {
        for stream in provider.incoming() {
            let Ok(mut stream) = stream else { return };
            let mut head = [0_u8; 2048];
            let _ = std::io::Read::read(&mut stream, &mut head);
            counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let _ = std::io::Write::write_all(
                &mut stream,
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            );
        }
    });
    (address, asked)
}

#[test]
fn what_the_apps_own_listing_of_an_account_read_is_kept_for_the_session_that_follows() {
    let _turn = turn();
    let host = host();
    let link = host.local.open("@control").expect("a link");
    let secret = host.local.link_secret().expect("the host minted a secret");
    let app = App::new(&secret[..]);
    send(
        &link,
        &json!({"jsonrpc": "2.0", "id": 1, "method": "accounts/add",
            "params": {"name": "work", "provider": "anthropic_accounts", "method": "api-key"}}),
    );
    let typed = Typed::Fills(&[("api_key", "sk-ant-test-0123456789")]);
    loop {
        let message = next(&link).expect("progress");
        if message["method"] == "_coqui_acp/secret_request" {
            let result = app.answer(&message["params"], &typed).expect("typed");
            send(
                &link,
                &json!({"jsonrpc": "2.0", "id": message["id"], "result": result}),
            );
        } else if message["id"] == 1 && message.get("method").is_none() {
            break;
        }
    }
    let (address, asked) = counting(r#"{"data":[{"id":"standin-small","display_name":"Small"}]}"#);
    point_work_at(&host, address);
    call(
        &link,
        2,
        "accounts/offer",
        &json!({"entry": "Claude", "accounts": ["work"]}),
    )
    .expect("offered");
    let as_work = call(
        &link,
        3,
        "options/choices",
        &json!({"entry": "Claude", "account": "work"}),
    )
    .expect("asked as work");
    assert_eq!(as_work["known"], true, "{as_work}");
    let after_the_listing = asked.load(std::sync::atomic::Ordering::SeqCst);
    assert!(
        after_the_listing >= 1,
        "the app's listing asked the service"
    );
    // A session on the account that follows is scoped by what was read, and asks the service nothing.
    let session = host.local.open("Claude").expect("a link to the entry");
    send(
        &session,
        &json!({"jsonrpc": "2.0", "id": 10, "method": "initialize",
            "params": {"protocolVersion": 1, "clientCapabilities": {},
                "_meta": {canoa_host::ACCOUNT_META: "work"}}}),
    );
    let started = loop {
        let message = next(&session).expect("an answer");
        if message["id"] == 10 && message.get("method").is_none() {
            break message;
        }
    };
    assert!(started.get("error").is_none(), "{started}");
    let cwd = host.scratch.0.to_string_lossy().into_owned();
    send(
        &session,
        &json!({"jsonrpc": "2.0", "id": 11, "method": "session/new",
            "params": {"cwd": cwd, "mcpServers": []}}),
    );
    let opened = loop {
        let message = next(&session).expect("an answer");
        if message["id"] == 11 && message.get("method").is_none() {
            break message;
        }
    };
    assert!(opened.get("error").is_none(), "{opened}");
    assert_eq!(
        asked.load(std::sync::atomic::Ordering::SeqCst),
        after_the_listing,
        "the session asked nothing the app's listing had not"
    );
    host.stop();
}
