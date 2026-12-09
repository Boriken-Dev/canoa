//! The tools of an Office application, offered by its add-in through the native door's `@office-tools`, through the real host: the
//! add-in registers with no key and no proof, a session of the app is given `canoa-<application>` and reaches it, only the four
//! Office applications' names are taken, the door answers nothing while `office_local` is off, and a session that asks after the add-in
//! left is told so. The add-in is a stand-in that speaks the door's wire.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

mod linked;
mod support;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use canoa_host::pipe::PipeChannel;
use coqui_transport::Channel as _;
use linked::{Hosted, ask, entry, said};
use serde_json::{Value, json};

const MAX: usize = 4 * 1024 * 1024;

fn site() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("site")
}

fn config(office_local: bool) -> impl FnOnce(&Path) -> String {
    move |_| {
        let mut text = entry("agent", "args = [\"--scripted\", \"--mcp-http\"]");
        text.push_str("[host.web]\nlisten = \"127.0.0.1:0\"\noffice = true\n");
        if office_local {
            text.push_str("office_local = true\n");
        }
        text
    }
}

fn start(office_local: bool) -> Hosted {
    Hosted::start_with_setup(config(office_local), &["--web", &site().to_string_lossy()])
}

fn receive(channel: &PipeChannel) -> Value {
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        match channel.receive(Some(Duration::from_millis(200))) {
            Ok(Some(bytes)) => return serde_json::from_slice(&bytes).expect("JSON"),
            Err(coqui_transport::Failure::Timeout) if Instant::now() < until => {}
            other => panic!("no message: {other:?}"),
        }
    }
}

/// The door's answer to a request to open `entry`.
fn knock(host: &Hosted, entry: &str) -> (Arc<PipeChannel>, Value) {
    let name = canoa_host::native::door_name(&host.scratch.0.join("home")).expect("a door name");
    let channel = Arc::new(PipeChannel::connect(&name, MAX).expect("the door answers"));
    channel
        .send(
            json!({"canoa_native": 1, "open": entry, "origin": ""})
                .to_string()
                .as_bytes(),
        )
        .expect("sent");
    let answer = receive(&channel);
    (channel, answer)
}

/// What the add-in does: opens the entry, registers `provider`, and answers each stream's MCP messages as Outlook's tools would.
fn add_in(host: &Hosted, provider: &str) -> Arc<PipeChannel> {
    let (channel, opened) = knock(host, "@office-tools");
    assert_eq!(opened, json!({"opened": true}));
    channel
        .send(
            json!({"type": "register", "provider": provider})
                .to_string()
                .as_bytes(),
        )
        .expect("sent");
    let answer = receive(&channel);
    assert_eq!(answer["type"], "registered", "{answer}");
    let running = Arc::clone(&channel);
    std::thread::spawn(move || {
        loop {
            match running.receive(Some(Duration::from_millis(100))) {
                Ok(Some(bytes)) => {
                    let message: Value = serde_json::from_slice(&bytes).expect("JSON");
                    if message["type"] != "mcp" {
                        continue;
                    }
                    let (id, request) = (&message["message"]["id"], &message["message"]);
                    let result = match request["method"].as_str() {
                        Some("tools/list") => json!({"tools": [
                            {"name": "outlook_open_item", "inputSchema": {"type": "object"}},
                            {"name": "outlook_send_draft", "inputSchema": {"type": "object"}},
                        ]}),
                        Some("tools/call") => {
                            json!({"isError": false, "content": [{"type": "text", "text": "{\"open\":false}"}]})
                        }
                        _ => continue,
                    };
                    let _ = running.send(
                        json!({"type": "mcp", "stream": message["stream"],
                            "message": {"jsonrpc": "2.0", "id": id, "result": result}})
                        .to_string()
                        .as_bytes(),
                    );
                }
                Err(coqui_transport::Failure::Timeout) => {}
                _ => return,
            }
        }
    });
    channel
}

fn session(link: &canoa_host::Link, work: &Path) -> String {
    ask(
        link,
        1,
        "initialize",
        json!({"protocolVersion": 1, "clientCapabilities": {}}),
    )
    .expect("initialize");
    let (opened, _) = ask(
        link,
        2,
        "session/new",
        json!({"cwd": work.to_string_lossy(), "mcpServers": []}),
    )
    .expect("a session");
    opened["sessionId"].as_str().expect("an id").to_owned()
}

fn prompt(link: &canoa_host::Link, id: u64, session: &str, text: &str) -> String {
    let (_, updates) = ask(
        link,
        id,
        "session/prompt",
        json!({"sessionId": session, "prompt": [{"type": "text", "text": text}]}),
    )
    .expect("the turn is answered");
    said(&updates)
}

fn work(host: &Hosted) -> PathBuf {
    let work = host.scratch.0.join("work");
    std::fs::create_dir_all(&work).expect("a folder");
    work
}

#[test]
fn an_add_in_offers_its_applications_tools_with_no_proof_and_a_session_reaches_them() {
    let host = start(true);
    let work = work(&host);
    let add_in = add_in(&host, "outlook");
    let link = host.local.open("agent").expect("a link");
    let s = session(&link, &work);
    assert_eq!(
        prompt(&link, 3, &s, "ListOn canoa-outlook"),
        "outlook_open_item,outlook_send_draft"
    );
    assert_eq!(
        prompt(&link, 4, &s, "CallOn canoa-outlook outlook_open_item {}"),
        "{\"open\":false}"
    );
    // Outlook closes: the connection ends, and the session is told the provider is not there.
    add_in.close();
    let until = Instant::now() + Duration::from_secs(10);
    let mut id = 5;
    loop {
        id += 1;
        let said = prompt(&link, id, &s, "CallOn canoa-outlook outlook_open_item {}");
        if said.contains("not connected") {
            break;
        }
        assert!(
            Instant::now() < until,
            "the host notices Outlook left: {said}"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(prompt(&link, id + 1, &s, "ListOn canoa-outlook"), "");
    drop(link);
    host.stop();
}

#[test]
fn only_the_office_applications_are_taken_there() {
    let host = start(true);
    for provider in ["browser", "Outlook", "mail"] {
        let (channel, opened) = knock(&host, "@office-tools");
        assert_eq!(opened, json!({"opened": true}));
        channel
            .send(
                json!({"type": "register", "provider": provider})
                    .to_string()
                    .as_bytes(),
            )
            .expect("sent");
        let answer = receive(&channel);
        assert_eq!(answer["type"], "refused", "{provider}: {answer}");
    }
    for provider in ["word", "excel", "powerpoint"] {
        let (channel, _) = knock(&host, "@office-tools");
        channel
            .send(
                json!({"type": "register", "provider": provider})
                    .to_string()
                    .as_bytes(),
            )
            .expect("sent");
        assert_eq!(receive(&channel)["type"], "registered", "{provider}");
        channel.close();
    }
    host.stop();
}

#[test]
fn a_restarted_add_in_replaces_its_own_earlier_connection() {
    let host = start(true);
    let _first = add_in(&host, "excel");
    let (second, _) = knock(&host, "@office-tools");
    // The same key replaces its own earlier connection: the newest copy of the add-in wins, as a restarted Office would.
    second
        .send(
            json!({"type": "register", "provider": "excel"})
                .to_string()
                .as_bytes(),
        )
        .expect("sent");
    assert_eq!(receive(&second)["type"], "registered");
    host.stop();
}

#[test]
fn the_door_takes_no_tools_while_office_local_is_off() {
    let host = start(false);
    let (_, answer) = knock(&host, "@office-tools");
    let why = answer["error"].as_str().unwrap_or_default();
    assert!(why.contains("office_local"), "{answer}");
    host.stop();
}
