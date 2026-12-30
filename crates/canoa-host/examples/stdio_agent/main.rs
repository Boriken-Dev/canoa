//! A small ACP agent on its standard streams, the stdio entry the host's tests serve. It echoes prompts; a prompt starting
//! `ask` first asks the client's permission, for the file a word `@path` names when it has one, and answers with the option chosen. It answers `session/new` with the
//! parameters it received, and `_fixture/received` with every method it has seen, so a test can tell what reached it.
//! `_fixture/pid` answers its process id, and `_fixture/child` starts a process of its own that stays a minute and answers that one's. `--linger [PIDFILE [LISTEN]]` only stays a minute: it writes its process id to PIDFILE, then listens on LISTEN when given one, closing each connection, as a `command` route's program does. With `--reopens` it also answers `session/load` and `session/resume` of any session, the load first replaying one line of history, as an agent that keeps its sessions does. With `--agy FIXTURE` it plays Antigravity's usage surface (agy.rs). With `--scripted` it is the app's scripted coding agent instead (scripted.rs). With `CANOA_TEST_AGENT_STAYS` set it stays a minute after its input closes, as an
//! agent that ignores its input would, so a test sees whether something else ends it.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "an example names what it uses from std"
)]

mod agy;
mod scripted;

use std::collections::BTreeMap;
use std::io::{BufRead as _, Write as _};

use serde_json::{Value, json};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args == ["--version"] {
        println!("stdio_agent 1.0");
        return;
    }
    if args.first().is_some_and(|arg| arg == "--linger") {
        linger(&args[1..]);
        return;
    }
    if args.iter().any(|arg| arg == "--agy") {
        agy::run(&args);
        return;
    }
    if args.iter().any(|arg| arg == "--scripted") {
        scripted::run(&args);
        return;
    }
    let reopens = args.iter().any(|arg| arg == "--reopens");
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout().lock();
    let mut send = |message: Value| {
        let _ = writeln!(stdout, "{message}");
        let _ = stdout.flush();
    };
    let mut seen: Vec<String> = Vec::new();
    // A permission asked, by its request id: the prompt's id and session waiting for the answer.
    let mut asking: BTreeMap<u64, (Value, Value)> = BTreeMap::new();
    let mut next_request = 1000_u64;
    for line in stdin.lock().lines() {
        let Ok(line) = line else { return };
        let Ok(message) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let chunk = |session: &Value, text: String| {
            json!({"jsonrpc": "2.0", "method": "session/update", "params": {
                "sessionId": session,
                "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}},
            }})
        };
        let Some(method) = message.get("method").and_then(Value::as_str) else {
            let answered = message.get("id").and_then(Value::as_u64);
            if let Some((prompt, session)) = answered.and_then(|id| asking.remove(&id)) {
                let chose = &message["result"]["outcome"];
                let said = chose["optionId"]
                    .as_str()
                    .or(chose["outcome"].as_str())
                    .unwrap_or("nothing");
                send(chunk(&session, format!("the person chose {said}")));
                send(json!({"jsonrpc": "2.0", "id": prompt, "result": {"stopReason": "end_turn"}}));
            }
            continue;
        };
        seen.push(method.to_owned());
        let Some(id) = message.get("id").cloned() else {
            continue;
        };
        let params = message.get("params").cloned().unwrap_or(Value::Null);
        let result = match method {
            "initialize" => {
                json!({"protocolVersion": 1, "agentCapabilities": if reopens { json!({"loadSession": true}) } else { json!({}) }})
            }
            "session/new" => json!({"sessionId": "fixture-session", "received": params}),
            "session/prompt" => {
                let text = params["prompt"]
                    .as_array()
                    .and_then(|blocks| blocks.iter().find_map(|block| block["text"].as_str()))
                    .unwrap_or("")
                    .to_owned();
                let session = params["sessionId"].clone();
                if text.starts_with("ask") {
                    next_request += 1;
                    asking.insert(next_request, (id, session.clone()));
                    let mut call =
                        json!({"toolCallId": "t1", "title": "Write a file", "kind": "edit"});
                    if let Some(path) = text
                        .split_whitespace()
                        .find_map(|word| word.strip_prefix('@'))
                    {
                        call["rawInput"] = json!({"file_path": path});
                    }
                    send(
                        json!({"jsonrpc": "2.0", "id": next_request, "method": "session/request_permission", "params": {
                            "sessionId": session,
                            "toolCall": call,
                            "options": [
                                {"optionId": "allow", "name": "Allow", "kind": "allow_once"},
                                {"optionId": "reject", "name": "Reject", "kind": "reject_once"},
                            ],
                        }}),
                    );
                    continue;
                }
                send(chunk(&session, format!("echo: {text}")));
                json!({"stopReason": "end_turn"})
            }
            "session/load" | "session/resume" if reopens => {
                if method == "session/load" {
                    send(chunk(
                        &params["sessionId"],
                        "history: the agent's own".to_owned(),
                    ));
                }
                json!({})
            }
            "_fixture/received" => json!({"methods": seen}),
            "_fixture/pid" => json!({"pid": std::process::id()}),
            "_fixture/child" => {
                let child = std::env::current_exe().and_then(|own| {
                    std::process::Command::new(own)
                        .arg("--linger")
                        .stdin(std::process::Stdio::null())
                        .stdout(std::process::Stdio::null())
                        .stderr(std::process::Stdio::null())
                        .spawn()
                });
                json!({"pid": child.ok().map(|child| child.id())})
            }
            "_fixture/env" => {
                json!({"value": params["name"].as_str().and_then(|name| std::env::var(name).ok())})
            }
            _ => {
                send(
                    json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "method not found"}}),
                );
                continue;
            }
        };
        send(json!({"jsonrpc": "2.0", "id": id, "result": result}));
    }
    if std::env::var_os("CANOA_TEST_AGENT_STAYS").is_some() {
        std::thread::sleep(std::time::Duration::from_secs(60));
    }
}

fn linger(args: &[String]) {
    // Written before it listens, so whoever saw it listen can read it.
    if let Some(file) = args.first() {
        let _ = std::fs::write(file, std::process::id().to_string());
    }
    // Each connection is closed at once, so a request sent through it fails instead of waiting.
    if let Some(Ok(listener)) = args.get(1).map(std::net::TcpListener::bind) {
        std::thread::spawn(move || listener.incoming().for_each(drop));
    }
    std::thread::sleep(std::time::Duration::from_secs(60));
}
