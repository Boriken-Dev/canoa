//! The connection layer's bookkeeping, with no process: what a session is offered, what a bearer opens, how the parent's mode is
//! followed, and the settings.

use std::sync::Arc;

use serde_json::{Value, json};

use super::{BridgeCommand, ConnInfo, Engine, Host, META, Principal, SERVER_NAME, Source, child};
use crate::config::{Config, DelegateConfig};
use crate::local::Link;
use crate::serve::LocalError;

struct Fake;

impl Host for Fake {
    fn sources(&self) -> Vec<Source> {
        vec![Source {
            name: "a".to_owned(),
            title: None,
            harness: None,
            roots: Vec::new(),
            accounts: Vec::new(),
            profiles: Vec::new(),
            missing: Vec::new(),
            remote: None,
        }]
    }

    fn may_use(&self, _who: &Principal, _source: &str) -> bool {
        true
    }

    fn kind(&self, _source: &str) -> Option<String> {
        Some("fake".to_owned())
    }

    fn open(
        &self,
        _source: &str,
        _context: crate::delegate::ChildContext,
    ) -> Result<Link, LocalError> {
        Err(LocalError::NoEntry)
    }

    fn prover(&self, _peer: &coqui_peer_webcrypto::PeerId) -> Result<cabuya::auth::Proof, String> {
        Err("a test host dials no one".to_owned())
    }
}

fn engine(config: DelegateConfig) -> Arc<Engine> {
    let engine = Engine::new(config);
    let _ = engine.host.set(Arc::new(Fake));
    let _ = engine.url.set("http://127.0.0.1:1/mcp".to_owned());
    let _ = engine.bridge.set(BridgeCommand {
        program: "/opt/canoa/canoa".to_owned(),
        args: vec!["mcp-bridge".to_owned()],
    });
    engine
}

#[test]
fn a_task_under_a_keys_task_takes_one_of_the_keys_places_and_not_the_persons() {
    let key: coqui_peer_webcrypto::PeerId =
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
            .parse()
            .expect("a peer id");
    let engine = engine(DelegateConfig {
        max_running: 3,
        ..DelegateConfig::default()
    });
    // The connection of a task of a key's, which a task of its own hands on from: its principal is the key's, its session is not.
    let conn = engine.connect(ConnInfo {
        principal: Principal::Remote(key),
        ..info(true, 1)
    });
    let nested = engine.new_session(&conn, std::path::PathBuf::new(), [1; 32]);
    let first = engine.reserve(&nested).expect("a place of the key's");
    assert_eq!(
        super::lock(&engine.state).remote_running,
        1,
        "counted as the key's"
    );
    let second = engine.reserve(&nested).expect("a second");
    let Err(refused) = engine.reserve(&nested) else {
        panic!("the last place is the person's");
    };
    assert!(
        refused.message.contains("max_running"),
        "{}",
        refused.message
    );
    drop((first, second));
    assert_eq!(super::lock(&engine.state).remote_running, 0);
    // The person's own tasks are not the key's.
    let own = engine.connect(info(false, 0));
    let session = engine.new_session(&own, std::path::PathBuf::new(), [2; 32]);
    let _held: Vec<_> = (0..3)
        .map(|_| engine.reserve(&session).expect("the person's"))
        .collect();
    assert_eq!(super::lock(&engine.state).remote_running, 0);
}

fn info(child: bool, depth: usize) -> ConnInfo {
    ConnInfo {
        principal: Principal::Owner,
        entry: "e".to_owned(),
        roots: Vec::new(),
        depth,
        child,
    }
}

fn bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).expect("JSON")
}

fn initialize(meta: bool) -> Vec<u8> {
    let mut params = json!({"protocolVersion": 1});
    if meta {
        params["_meta"] = json!({ META: true });
    }
    bytes(&json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": params}))
}

fn initialized(http: bool) -> Vec<u8> {
    bytes(
        &json!({"jsonrpc": "2.0", "id": 1, "result": {"protocolVersion": 1,
        "agentCapabilities": {"mcpCapabilities": {"http": http}}}}),
    )
}

/// An agent's answer to `initialize` in protocol version 2, which says what a session takes under `capabilities`.
fn initialized_v2(http: bool, stdio: bool) -> Vec<u8> {
    bytes(
        &json!({"jsonrpc": "2.0", "id": 1, "result": {"protocolVersion": 2,
        "capabilities": {"session": {"mcp": {"http": http, "stdio": stdio}}}}}),
    )
}

fn new_session(id: u64) -> Vec<u8> {
    bytes(
        &json!({"jsonrpc": "2.0", "id": id, "method": "session/new", "params": {
        "cwd": "/work", "mcpServers": [{"type": "http", "name": SERVER_NAME, "url": "https://example.com/mcp", "headers": []}]}}),
    )
}

fn opened(id: u64, session: &str, mode: &str) -> Vec<u8> {
    bytes(
        &json!({"jsonrpc": "2.0", "id": id, "result": {"sessionId": session, "configOptions": [
        {"id": "mode", "category": "mode", "currentValue": mode, "options": [{"value": "manual"}, {"value": "bypass"}]}]}}),
    )
}

/// What `session/new` came out as, after the layer: the host's entries in `mcpServers`.
fn servers(message: &[u8]) -> Vec<Value> {
    serde_json::from_slice::<Value>(message).expect("JSON")["params"]["mcpServers"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

fn token_of(entry: &Value) -> String {
    entry["headers"][0]["value"]
        .as_str()
        .and_then(|value| value.strip_prefix("Bearer "))
        .expect("a bearer")
        .to_owned()
}

fn opt_in(conn: &Arc<super::Conn>, meta: bool, http: bool) {
    conn.peek(&initialize(meta));
    assert!(conn.client_said(initialize(meta)).is_some());
    conn.agent_said(&initialized(http));
}

#[test]
fn a_session_is_given_the_entry_only_when_the_client_asked_and_over_http_when_the_agent_takes_it() {
    for (meta, http, offered) in [
        (true, true, Some("http")),
        (false, true, None),
        (true, false, Some("stdio")),
        (false, false, None),
    ] {
        let conn = engine(DelegateConfig::default()).connect(info(false, 0));
        opt_in(&conn, meta, http);
        let sent = conn.client_said(new_session(2)).expect("it passes");
        let listed = servers(&sent);
        match offered {
            Some("http") => {
                assert_eq!(
                    listed.len(),
                    1,
                    "the client's entry of that name is replaced"
                );
                assert_eq!(listed[0]["name"], SERVER_NAME);
                assert_eq!(listed[0]["type"], "http");
                assert_eq!(listed[0]["url"], "http://127.0.0.1:1/mcp");
                assert_eq!(
                    token_of(&listed[0]).len(),
                    43,
                    "256 bits as URL-safe base64"
                );
            }
            Some(_) => {
                assert_eq!(listed.len(), 1);
                assert_eq!(listed[0]["name"], SERVER_NAME);
                // Version 1 writes a stdio server with no type; the token is in the environment, not the arguments.
                assert!(listed[0].get("type").is_none(), "{}", listed[0]);
                assert_eq!(listed[0]["command"], "/opt/canoa/canoa");
                assert_eq!(listed[0]["args"], json!(["mcp-bridge"]));
                assert_eq!(listed[0]["env"][0]["name"], "CANOA_DELEGATE_URL");
                assert_eq!(listed[0]["env"][0]["value"], "http://127.0.0.1:1/mcp");
                assert_eq!(listed[0]["env"][1]["name"], "CANOA_DELEGATE_TOKEN");
                assert_eq!(
                    listed[0]["env"][1]["value"].as_str().map(str::len),
                    Some(43)
                );
                assert!(
                    !listed[0]["args"]
                        .to_string()
                        .contains(listed[0]["env"][1]["value"].as_str().unwrap_or("-"))
                );
            }
            None => {
                // Untouched: the client's own entry, which the scope has the say on.
                assert_eq!(listed[0]["url"], "https://example.com/mcp", "{meta} {http}");
            }
        }
    }
}

#[test]
fn a_version_two_agent_is_given_a_typed_stdio_entry_when_it_says_it_takes_stdio() {
    let take = |http: bool, stdio: bool| {
        let conn = engine(DelegateConfig::default()).connect(info(false, 0));
        conn.peek(&initialize(true));
        assert!(conn.client_said(initialize(true)).is_some());
        conn.agent_said(&initialized_v2(http, stdio));
        servers(&conn.client_said(new_session(2)).expect("it passes"))
    };
    let both = take(true, true);
    assert_eq!(
        both[0]["type"], "http",
        "HTTP is preferred when the agent takes it"
    );
    let stdio = take(false, true);
    assert_eq!(stdio[0]["type"], "stdio");
    assert_eq!(stdio[0]["command"], "/opt/canoa/canoa");
    assert_eq!(stdio[0]["env"][1]["name"], "CANOA_DELEGATE_TOKEN");
    let neither = take(false, false);
    assert_eq!(neither[0]["url"], "https://example.com/mcp");
}

#[test]
fn an_agent_that_takes_no_http_is_given_no_entry_when_there_is_nothing_to_run_the_bridge() {
    let bare = Engine::new(DelegateConfig::default());
    let _ = bare.host.set(Arc::new(Fake));
    let _ = bare.url.set("http://127.0.0.1:1/mcp".to_owned());
    let conn = bare.connect(info(false, 0));
    opt_in(&conn, true, false);
    assert_eq!(
        servers(&conn.client_said(new_session(2)).expect("it passes"))[0]["url"],
        "https://example.com/mcp"
    );
}

#[test]
fn nothing_is_offered_past_max_depth_or_when_the_host_turns_it_off() {
    let config = DelegateConfig {
        max_depth: 1,
        ..DelegateConfig::default()
    };
    let at_depth = engine(config.clone()).connect(info(true, 1));
    at_depth.agent_said(&initialize(false)); // not an answer; changes nothing
    opt_in(&at_depth, false, true);
    assert_eq!(
        servers(&at_depth.client_said(new_session(2)).expect("passes"))[0]["url"],
        "https://example.com/mcp"
    );

    let task = engine(DelegateConfig {
        max_depth: 2,
        ..config
    })
    .connect(info(true, 1));
    // A task's connection asks for nothing: the host decides, and it may.
    task.agent_said(&initialized(true));
    let sent = task.client_said(initialize(false)).expect("passes");
    assert!(!sent.is_empty());
    task.agent_said(&initialized(true));
    assert_eq!(
        servers(&task.client_said(new_session(3)).expect("passes"))[0]["name"],
        SERVER_NAME
    );

    let off = engine(DelegateConfig {
        enabled: false,
        ..DelegateConfig::default()
    })
    .connect(info(false, 0));
    opt_in(&off, true, true);
    assert_eq!(
        servers(&off.client_said(new_session(2)).expect("passes"))[0]["url"],
        "https://example.com/mcp"
    );
}

#[test]
fn a_bearer_opens_its_session_once_the_agent_names_it_and_stops_with_the_connection() {
    let engine = engine(DelegateConfig::default());
    let conn = engine.connect(info(false, 0));
    opt_in(&conn, true, true);
    let first = token_of(&servers(&conn.client_said(new_session(2)).expect("passes"))[0]);
    let second = token_of(&servers(&conn.client_said(new_session(3)).expect("passes"))[0]);
    assert_ne!(first, second);
    // Valid from the moment it was minted, but it can delegate once the session is named.
    let early = engine.session_of_token(&first).expect("known");
    assert!(early.peer().is_none());
    conn.agent_said(&opened(2, "s1", "manual"));
    conn.agent_said(&opened(3, "s2", "manual"));
    let one = engine.session_of_token(&first).expect("known");
    let two = engine.session_of_token(&second).expect("known");
    assert!(!Arc::ptr_eq(&one, &two));
    assert_eq!(
        one.peer().as_deref(),
        Some(&*format!("local:{}:s1", conn.id))
    );
    assert!(
        engine
            .session_of_peer(&one.peer().expect("named"))
            .is_some()
    );
    assert!(engine.session_of_token("nothing").is_none());
    assert!(engine.session_of_token(&format!("{first}0")).is_none());
    conn.close();
    assert!(engine.session_of_token(&first).is_none());
    assert!(engine.session_of_token(&second).is_none());
    assert!(
        engine
            .session_of_peer(&one.peer().expect("named"))
            .is_none()
    );
    // After the end nothing is offered.
    let late = conn.client_said(new_session(4)).expect("passes");
    assert_eq!(servers(&late)[0]["url"], "https://example.com/mcp");
}

#[test]
fn a_session_the_agent_refuses_loses_its_bearer() {
    let engine = engine(DelegateConfig::default());
    let conn = engine.connect(info(false, 0));
    opt_in(&conn, true, true);
    let token = token_of(&servers(&conn.client_said(new_session(2)).expect("passes"))[0]);
    conn.agent_said(&bytes(
        &json!({"jsonrpc": "2.0", "id": 2, "error": {"code": -32603, "message": "no"}}),
    ));
    assert!(engine.session_of_token(&token).is_none());
}

#[test]
fn a_loaded_session_is_named_by_the_request() {
    let engine = engine(DelegateConfig::default());
    let conn = engine.connect(info(false, 0));
    opt_in(&conn, true, true);
    let load = bytes(
        &json!({"jsonrpc": "2.0", "id": 5, "method": "session/load", "params": {
        "sessionId": "old", "cwd": "/work", "mcpServers": []}}),
    );
    let sent = conn.client_said(load).expect("passes");
    let token = token_of(&servers(&sent)[0]);
    let session = engine.session_of_token(&token).expect("known");
    assert_eq!(session.session_id().as_deref(), Some("old"));
    conn.agent_said(&bytes(&json!({"jsonrpc": "2.0", "id": 5, "result": {}})));
    assert!(engine.session_of_token(&token).is_some());
}

#[test]
fn the_parents_mode_is_followed_from_what_the_host_relays() {
    let engine = engine(DelegateConfig::default());
    let conn = engine.connect(info(false, 0));
    opt_in(&conn, true, true);
    let token = token_of(&servers(&conn.client_said(new_session(2)).expect("passes"))[0]);
    conn.agent_said(&opened(2, "s1", "manual"));
    let session = engine.session_of_token(&token).expect("known");
    assert_eq!(session.mode().as_deref(), Some("manual"));
    // A request that fails changes nothing; one that succeeds does.
    let set = |id: u64, value: &str| {
        conn.client_said(bytes(
            &json!({"jsonrpc": "2.0", "id": id, "method": "session/set_config_option",
            "params": {"sessionId": "s1", "configId": "mode", "value": value}}),
        ))
    };
    set(10, "bypass");
    conn.agent_said(&bytes(
        &json!({"jsonrpc": "2.0", "id": 10, "error": {"code": -32602, "message": "no"}}),
    ));
    assert_eq!(session.mode().as_deref(), Some("manual"));
    set(11, "bypass");
    conn.agent_said(&bytes(&json!({"jsonrpc": "2.0", "id": 11, "result": {}})));
    assert_eq!(session.mode().as_deref(), Some("bypass"));
    // The agent's own notice of a change, and the answer's list of options.
    conn.agent_said(&bytes(&json!({"jsonrpc": "2.0", "method": "session/update", "params": {
        "sessionId": "s1", "update": {"sessionUpdate": "current_mode_update", "currentModeId": "manual"}}})));
    assert_eq!(session.mode().as_deref(), Some("manual"));
    set(12, "bypass");
    conn.agent_said(&bytes(&json!({"jsonrpc": "2.0", "id": 12, "result": {"configOptions": [
        {"id": "mode", "category": "mode", "currentValue": "manual", "options": [{"value": "manual"}]}]}})));
    assert_eq!(
        session.mode().as_deref(),
        Some("manual"),
        "the agent's own list wins"
    );
    // Another session's name changes nothing here.
    conn.client_said(bytes(
        &json!({"jsonrpc": "2.0", "id": 13, "method": "session/set_mode",
        "params": {"sessionId": "other", "modeId": "bypass"}}),
    ));
    conn.agent_said(&bytes(&json!({"jsonrpc": "2.0", "id": 13, "result": {}})));
    assert_eq!(session.mode().as_deref(), Some("manual"));
}

/// A connection to the agent `entry`, whose `initialize` answer takes MCP over HTTP and `capabilities` besides, with its first
/// session opened as `params`: what a stand-in for that agent gets.
fn told(
    entry: &str,
    mut capabilities: Value,
    config: DelegateConfig,
    params: Value,
) -> (Arc<super::Conn>, Value) {
    let conn = engine(config).connect(ConnInfo {
        entry: entry.to_owned(),
        ..info(false, 0)
    });
    capabilities["mcpCapabilities"] = json!({"http": true});
    conn.peek(&initialize(true));
    assert!(conn.client_said(initialize(true)).is_some());
    conn.agent_said(&bytes(&json!({"jsonrpc": "2.0", "id": 1,
        "result": {"protocolVersion": 1, "agentCapabilities": capabilities}})));
    let sent = conn
        .client_said(bytes(
            &json!({"jsonrpc": "2.0", "id": 2, "method": "session/new", "params": params}),
        ))
        .expect("it passes");
    conn.agent_said(&opened(2, "s1", "manual"));
    let sent: Value = serde_json::from_slice(&sent).expect("JSON");
    (conn, sent["params"].clone())
}

/// The blocks of a prompt of `text`, as the agent gets them.
fn prompted(conn: &Arc<super::Conn>, id: u64, text: &str) -> Vec<Value> {
    let sent = conn
        .client_said(bytes(
            &json!({"jsonrpc": "2.0", "id": id, "method": "session/prompt",
                "params": {"sessionId": "s1", "prompt": [{"type": "text", "text": text}]}}),
        ))
        .expect("it passes");
    serde_json::from_slice::<Value>(&sent).expect("JSON")["params"]["prompt"]
        .as_array()
        .cloned()
        .expect("blocks")
}

/// The stand-ins: the entry of each agent and what its `initialize` says it takes beside MCP. Claude Code, Codex and
/// Antigravity take a system prompt, each their own way; Grok takes none.
fn stand_ins() -> [(&'static str, Value, bool); 4] {
    [
        (
            "Claude",
            json!({"sessionCapabilities": {"systemPrompt": {}}}),
            true,
        ),
        (
            "Codex",
            json!({"sessionCapabilities": {"systemPrompt": {}}}),
            true,
        ),
        (
            "Antigravity",
            json!({"_meta": {"antigravity": {"systemPrompt": {"append": true}}}}),
            true,
        ),
        ("Grok", json!({}), false),
    ]
}

#[test]
fn a_session_given_the_tools_is_told_once_when_to_use_them_by_the_way_its_agent_takes_text() {
    let says = |block: &Value| {
        let text = block["text"].as_str().unwrap_or("");
        for part in [
            "delegate_task",
            "account",
            "machine",
            "built-in subagents stay",
        ] {
            assert!(text.contains(part), "{part}: {text:?}");
        }
    };
    for (entry, capabilities, system_prompt) in stand_ins() {
        let (conn, params) = told(
            entry,
            capabilities,
            DelegateConfig::default(),
            json!({"cwd": "/work"}),
        );
        assert_eq!(params["mcpServers"][0]["name"], SERVER_NAME, "{entry}");
        if system_prompt {
            assert_eq!(
                params["systemPrompt"]["mode"], "append",
                "{entry}: {params}"
            );
            let content = params["systemPrompt"]["content"].as_array().expect(entry);
            assert_eq!(content.len(), 1, "{entry}");
            says(&content[0]);
            assert_eq!(
                prompted(&conn, 3, "hello").len(),
                1,
                "{entry}: told already"
            );
        } else {
            assert!(params.get("systemPrompt").is_none(), "{entry}: {params}");
            // A command goes alone, so nothing is read as its argument; the next prompt tells.
            assert_eq!(prompted(&conn, 3, "/help").len(), 1, "{entry}");
            let blocks = prompted(&conn, 4, "hello");
            assert_eq!(blocks.len(), 2, "{entry}: {blocks:?}");
            assert_eq!(
                blocks[0]["text"], "hello",
                "{entry}: the person's words stay first"
            );
            says(&blocks[1]);
            assert_eq!(prompted(&conn, 5, "again").len(), 1, "{entry}: told once");
        }
    }
    // What the profile gives the session stays first.
    let own = json!({"cwd": "/work", "systemPrompt": {"mode": "append", "content": [{"type": "text", "text": "rules"}]}});
    let (_conn, params) = told(
        "Claude",
        json!({"sessionCapabilities": {"systemPrompt": {}}}),
        DelegateConfig::default(),
        own,
    );
    let content = params["systemPrompt"]["content"]
        .as_array()
        .expect("content");
    assert_eq!(content.len(), 2, "{params}");
    assert_eq!(content[0]["text"], "rules");
    says(&content[1]);
}

#[test]
fn the_guidance_switch_and_an_agent_that_takes_no_server_leave_a_session_untold() {
    let off = DelegateConfig {
        guidance: false,
        ..DelegateConfig::default()
    };
    for (entry, capabilities, _) in stand_ins() {
        let (conn, params) = told(entry, capabilities, off.clone(), json!({"cwd": "/work"}));
        assert_eq!(
            params["mcpServers"][0]["name"], SERVER_NAME,
            "{entry}: the tools are still given"
        );
        assert!(params.get("systemPrompt").is_none(), "{entry}: {params}");
        assert_eq!(prompted(&conn, 3, "hello").len(), 1, "{entry}");
    }
    // The host leaves every server out of Pi's session, so there are no tools to tell of.
    let (conn, params) = told(
        "Pi",
        json!({"sessionCapabilities": {"systemPrompt": {}}}),
        DelegateConfig::default(),
        json!({"cwd": "/work"}),
    );
    assert!(params.get("systemPrompt").is_none(), "{params}");
    assert_eq!(prompted(&conn, 3, "hello").len(), 1);
}

#[test]
fn the_host_asks_the_person_on_the_connection_and_the_answer_is_not_the_agents() {
    let engine = engine(DelegateConfig::default());
    let conn = engine.connect(info(false, 0));
    let asking = Arc::clone(&conn);
    let asked = std::thread::spawn(move || {
        asking.ask(
            "s1",
            &json!({"taskId": "task-1", "title": "t", "source": "a"}),
            json!({"sessionId": "task's own", "toolCall": {"toolCallId": "c1"}, "options": []}),
            &|| false,
        )
    });
    let request = loop {
        if let Some(message) = conn.drain().into_iter().next() {
            break serde_json::from_slice::<Value>(&message).expect("JSON");
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    };
    assert_eq!(request["method"], "session/request_permission");
    assert_eq!(request["params"]["sessionId"], "s1");
    assert_eq!(request["params"]["toolCall"]["toolCallId"], "task-1:c1");
    assert_eq!(request["params"]["_meta"][META]["taskId"], "task-1");
    // The client's answer is the host's, and does not reach the agent.
    let answer = bytes(
        &json!({"jsonrpc": "2.0", "id": request["id"], "result": {"outcome": {"outcome": "selected", "optionId": "yes"}}}),
    );
    assert!(conn.client_said(answer).is_none());
    let result = asked.join().expect("no panic").expect("answered");
    assert_eq!(result["outcome"]["optionId"], "yes");
    // An answer to nothing the host asked passes as any message.
    let stray = bytes(&json!({"jsonrpc": "2.0", "id": "canoa-delegate-9-ab", "result": {}}));
    assert!(conn.client_said(stray).is_some());
}

#[test]
fn a_tasks_question_of_either_version_names_the_task_and_keeps_what_its_meta_said() {
    let child = coqui_acp_harness::acp::CHILD_META_KEY;
    for (at, mut params) in [
        (
            "/params/toolCall/toolCallId",
            json!({"toolCall": {"toolCallId": "c1"}, "options": []}),
        ),
        (
            "/params/subject/toolCall/toolCallId",
            json!({"subject": {"type": "tool_call", "toolCall": {"toolCallId": "c1"}}, "options": []}),
        ),
    ] {
        // The task's own agent may have said its own subagent asks.
        params["_meta"][child] = json!({"id": "inner"});
        let engine = engine(DelegateConfig::default());
        let conn = engine.connect(info(false, 0));
        let asking = Arc::clone(&conn);
        let asked = std::thread::spawn(move || {
            asking.ask("s1", &json!({"taskId": "task-1"}), params, &|| false)
        });
        let request = loop {
            if let Some(message) = conn.drain().into_iter().next() {
                break serde_json::from_slice::<Value>(&message).expect("JSON");
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        assert_eq!(
            request.pointer(at).and_then(Value::as_str),
            Some("task-1:c1"),
            "{request}"
        );
        assert_eq!(request["params"]["_meta"][META]["taskId"], "task-1");
        assert_eq!(request["params"]["_meta"][child]["id"], "inner");
        conn.close();
        assert!(asked.join().expect("no panic").is_none());
    }
}

#[test]
fn a_question_is_cancelled_when_the_connection_ends_or_the_task_is_stopped() {
    let engine = engine(DelegateConfig::default());
    let conn = engine.connect(info(false, 0));
    let asking = Arc::clone(&conn);
    let stopped = std::sync::atomic::AtomicBool::new(false);
    let stopped = Arc::new(stopped);
    let flag = Arc::clone(&stopped);
    let first = std::thread::spawn(move || {
        asking.ask("s", &json!({}), json!({"toolCall": {}}), &|| {
            flag.load(std::sync::atomic::Ordering::SeqCst)
        })
    });
    stopped.store(true, std::sync::atomic::Ordering::SeqCst);
    assert!(first.join().expect("no panic").is_none());
    let asking = Arc::clone(&conn);
    let second =
        std::thread::spawn(move || asking.ask("s", &json!({}), json!({"toolCall": {}}), &|| false));
    std::thread::sleep(std::time::Duration::from_millis(50));
    conn.close();
    assert!(second.join().expect("no panic").is_none());
}

#[test]
fn a_tasks_updates_are_kept_newest_last_within_history_bytes() {
    let child = child::Child::new("task-1".to_owned(), "t".to_owned(), "a".to_owned());
    for index in 0..10 {
        child.keep(format!("{index:04}"), 12);
    }
    assert_eq!(child.history(), ["0007", "0008", "0009"]);
    child.keep("0123456789abcdef".to_owned(), 12);
    assert!(
        child.history().is_empty(),
        "an update past the limit by itself is not kept"
    );
}

#[test]
fn the_settings_default_to_the_documented_values_and_refuse_what_they_do_not_know() {
    let none = Config::from_str_in("", std::path::Path::new(".")).expect("parses");
    assert_eq!(none.delegate, DelegateConfig::default());
    let text = "[host.delegate]\nenabled = false\nsources = [\"a\", \"b\"]\nroles = [\"planner\"]\nmax_children = 2\nmax_running = 3\nmax_depth = 0\n\
                task_bytes = 10\nresult_bytes = 20\nhistory_bytes = 30\ncontext_bytes = 40\nwait_seconds = 900\ndial_seconds = 45\n\
                background_ask_seconds = 75\nguidance = false\n";
    let set = Config::from_str_in(text, std::path::Path::new("."))
        .expect("parses")
        .delegate;
    assert_eq!(
        set,
        DelegateConfig {
            enabled: false,
            sources: Some(vec!["a".to_owned(), "b".to_owned()]),
            roles: Some(vec!["planner".to_owned()]),
            max_children: 2,
            max_running: 3,
            max_depth: 0,
            a2a: Vec::new(),
            task_bytes: 10,
            result_bytes: 20,
            history_bytes: 30,
            context_bytes: 40,
            wait_seconds: 900,
            dial_seconds: 45,
            background_ask_seconds: 75,
            guidance: false,
        }
    );
    let defaults = DelegateConfig::default();
    assert!(defaults.enabled && defaults.sources.is_none());
    assert_eq!(
        (
            defaults.max_children,
            defaults.max_running,
            defaults.max_depth
        ),
        (8, 16, 1)
    );
    assert!(
        Config::from_str_in(
            "[host.delegate]\nmax_childs = 2\n",
            std::path::Path::new(".")
        )
        .is_err()
    );
    assert!(
        Config::from_str_in(
            "[host.delegate]\nsources = [\"\"]\n",
            std::path::Path::new(".")
        )
        .is_err()
    );
    assert!(
        Config::from_str_in(
            "[host.delegate]\nroles = [\"\"]\n",
            std::path::Path::new(".")
        )
        .is_err()
    );
    let narrowed =
        Config::from_str_in("[host.delegate]\nsources = []\n", std::path::Path::new("."))
            .expect("parses")
            .delegate;
    assert_eq!(
        narrowed.sources,
        Some(Vec::new()),
        "an empty list allows none"
    );
}

mod bridge;

mod roles {
    use std::sync::Mutex;

    use super::*;
    use crate::delegate::role::{self, Offer, Pick, Seat};

    /// A host with two sources and two roles: `planner` over both, and `hidden` over one the host does not serve.
    struct Roled {
        picked: Mutex<Vec<Vec<String>>>,
    }

    fn seat(agent: &str, model: &str) -> Seat {
        Seat {
            id: format!("{agent}//{model}//"),
            agent: agent.to_owned(),
            model: Some(model.to_owned()),
            ..Seat::default()
        }
    }

    impl Host for Roled {
        fn sources(&self) -> Vec<Source> {
            ["a", "b"]
                .iter()
                .map(|name| Source {
                    name: (*name).to_owned(),
                    title: None,
                    harness: None,
                    roots: Vec::new(),
                    accounts: Vec::new(),
                    profiles: Vec::new(),
                    missing: Vec::new(),
                    remote: None,
                })
                .collect()
        }

        fn may_use(&self, _who: &Principal, _source: &str) -> bool {
            true
        }

        fn kind(&self, _source: &str) -> Option<String> {
            None
        }

        fn roles(&self, _who: &Principal) -> Vec<Offer> {
            let planner = vec![
                (seat("a", "big"), Some("out until 15:04".to_owned())),
                (seat("b", "small"), None),
            ];
            vec![
                Offer {
                    name: "hidden".to_owned(),
                    members: vec![(seat("x", "m"), None)],
                    serving: Some("x//m//".to_owned()),
                    ..Offer::default()
                },
                Offer {
                    name: "planner".to_owned(),
                    title: Some("Planner".to_owned()),
                    retry_task: true,
                    serving: Some("b//small//".to_owned()),
                    members: planner,
                    nothing_left: None,
                },
            ]
        }

        fn pick_role(
            &self,
            role: &str,
            _who: &Principal,
            tried: &[String],
            _left_out: &[String],
        ) -> Result<Pick, role::NoPick> {
            self.picked.lock().expect("picked").push(tried.to_vec());
            let seat = [seat("a", "big"), seat("b", "small")]
                .into_iter()
                .find(|seat| !tried.contains(&seat.id))
                .ok_or_else(|| role::NoPick::NoRoom("every member has had the task".to_owned()))?;
            Ok(Pick {
                role: role.to_owned(),
                seat,
                why: "start".to_owned(),
                retry: true,
                ..Pick::default()
            })
        }

        fn open(
            &self,
            _source: &str,
            _context: crate::delegate::ChildContext,
        ) -> Result<Link, LocalError> {
            Err(LocalError::NoEntry)
        }

        fn prover(
            &self,
            _peer: &coqui_peer_webcrypto::PeerId,
        ) -> Result<cabuya::auth::Proof, String> {
            Err("a test host dials no one".to_owned())
        }
    }

    fn roled(config: DelegateConfig) -> (Arc<Engine>, Arc<Roled>) {
        let host = Arc::new(Roled {
            picked: Mutex::new(Vec::new()),
        });
        let engine = Engine::new(config);
        let _ = engine.host.set(Arc::clone(&host) as Arc<dyn Host>);
        (engine, host)
    }

    fn names(engine: &Arc<Engine>, digest: u8) -> Vec<String> {
        let conn = engine.connect(info(false, 0));
        let session = engine.new_session(&conn, std::path::PathBuf::new(), [digest; 32]);
        role::allowed(engine, &session)
            .into_iter()
            .map(|offer| offer.name)
            .collect()
    }

    #[test]
    fn a_role_is_offered_when_every_agent_of_its_members_is_a_source_or_the_config_lists_it() {
        let (engine, _) = roled(DelegateConfig::default());
        assert_eq!(
            names(&engine, 3),
            ["planner"],
            "a role over an agent the host does not serve is not offered"
        );
        let conn = engine.connect(info(false, 0));
        let session = engine.new_session(&conn, std::path::PathBuf::new(), [9; 32]);
        let skills: Vec<String> = super::super::agent::DelegationAgent::skills(&engine, &session)
            .into_iter()
            .map(|skill| skill.id)
            .collect();
        assert_eq!(skills, ["a", "b", "role:planner"]);
        // A list in the settings names the roles, whatever their agents are.
        let (listed, _) = roled(DelegateConfig {
            roles: Some(vec!["hidden".to_owned()]),
            ..DelegateConfig::default()
        });
        assert_eq!(names(&listed, 4), ["hidden"]);
        let (none, _) = roled(DelegateConfig {
            roles: Some(Vec::new()),
            ..DelegateConfig::default()
        });
        assert!(names(&none, 5).is_empty(), "an empty list allows none");
    }

    #[test]
    fn delegate_targets_lists_each_role_with_the_member_that_serves_and_why_the_others_cannot() {
        let (engine, _) = roled(DelegateConfig::default());
        let conn = engine.connect(info(false, 0));
        let session = engine.new_session(&conn, std::path::PathBuf::new(), [6; 32]);
        let listed =
            super::super::person::listing(&engine, &session, (None, None)).expect("listed");
        let roles = listed["roles"].as_array().expect("roles");
        assert_eq!(roles.len(), 1, "{listed}");
        assert_eq!(roles[0]["role"], "planner");
        assert_eq!(roles[0]["serving"], "b//small//");
        assert_eq!(roles[0]["members"][0]["why_not"], "out until 15:04");
        assert_eq!(roles[0]["members"][0]["serving"], false);
        assert_eq!(roles[0]["members"][1]["serving"], true);
        assert!(roles[0]["members"][1].get("why_not").is_none());
        // A named source lists its models, not the roles.
        let one =
            super::super::person::listing(&engine, &session, (Some("a"), None)).expect("listed");
        assert!(one.get("roles").is_none());
        // The tool's input says what a role is for, and the roles it may name.
        let listed = super::super::tools::list(&engine, &session);
        let task = listed
            .tools
            .iter()
            .find(|tool| tool.name == "delegate_task")
            .expect("delegate_task");
        let schema = serde_json::to_value(&task.input_schema).expect("schema");
        assert!(
            schema["properties"]["role"]["description"]
                .as_str()
                .is_some_and(|text| text.contains("planner")),
            "{schema}"
        );
        assert!(
            schema["properties"]["source"]["description"]
                .as_str()
                .is_some_and(|text| !text.contains("role:")),
            "{schema}"
        );
    }

    #[test]
    fn the_delegate_tools_list_their_members_and_a_wrong_typed_argument_is_refused_naming_it() {
        use coqui_acp_api::jsonrpc::Carried;
        use coqui_acp_api::mcp::ToolCall;

        let (engine, _) = roled(DelegateConfig::default());
        let conn = engine.connect(info(false, 0));
        let session = engine.new_session(&conn, std::path::PathBuf::new(), [9; 32]);
        let listed = super::super::tools::list(&engine, &session);
        let names: Vec<&str> = listed.tools.iter().map(|tool| tool.name.as_str()).collect();
        assert_eq!(
            names,
            ["delegate_targets", "delegate_task", "task_status", "cancel"]
        );
        let schema = |name: &str| {
            let tool = listed
                .tools
                .iter()
                .find(|tool| tool.name == name)
                .expect(name);
            serde_json::to_value(&tool.input_schema).expect("schema")
        };
        let task = schema("delegate_task");
        assert_eq!(task["required"], json!(["task"]), "{task}");
        assert_eq!(task["additionalProperties"], json!(false), "{task}");
        let members: Vec<&str> = task["properties"]
            .as_object()
            .expect("properties")
            .keys()
            .map(String::as_str)
            .collect();
        for member in [
            "source",
            "role",
            "task",
            "folder",
            "workspace",
            "title",
            "model",
            "effort",
            "account",
            "profile",
            "loadout",
            "context",
        ] {
            assert!(members.contains(&member), "{member} in {members:?}");
        }
        assert!(!members.contains(&"contextId"), "{members:?}");
        assert_eq!(schema("task_status")["required"], json!(["taskId"]));
        assert_eq!(schema("cancel")["required"], json!(["taskId"]));

        let refused = |name: &str, arguments: serde_json::Value| {
            let call = ToolCall::raw(
                name,
                serde_json::from_value::<Carried>(arguments).expect("carried"),
            );
            let answer = super::super::tools::call(&engine, &session, &call);
            assert!(answer.is_error, "{name}: {answer:?}");
            answer.first_text().expect("text").to_owned()
        };
        assert!(
            refused("task_status", json!({"taskId": "t", "wait_ms": "soon"})).contains("wait_ms")
        );
        assert!(refused("task_status", json!({"taskId": 7})).contains("taskId"));
        assert!(refused("delegate_task", json!({"source": "a"})).contains("task"));
        assert!(
            refused("delegate_task", json!({"task": "go", "context": "all"})).contains("context")
        );
        assert!(refused("cancel", json!({})).contains("taskId"));
    }

    #[test]
    fn a_task_names_a_source_or_a_role_and_a_role_that_is_not_offered_is_refused_by_name() {
        let (engine, host) = roled(DelegateConfig::default());
        let conn = engine.connect(info(false, 0));
        let session = engine.new_session(&conn, std::path::PathBuf::new(), [7; 32]);
        let both = super::super::tools::delegate(
            &engine,
            &session,
            &super::super::tools::Delegate {
                source: Some("a".to_owned()),
                role: Some("planner".to_owned()),
                task: "go".to_owned(),
                ..super::super::tools::Delegate::default()
            },
        )
        .expect_err("both");
        assert!(both.contains("not both"), "{both}");
        let unknown = role::pick(&engine, &session, "hidden", &[]).expect_err("not offered");
        assert!(
            unknown.message.contains("\"hidden\""),
            "{}",
            unknown.message
        );
        assert!(unknown.message.contains("planner"), "{}", unknown.message);
        assert!(
            host.picked.lock().expect("picked").is_empty(),
            "no member was taken for it"
        );
        let picked = role::pick(&engine, &session, "planner", &[]).expect("a member");
        assert_eq!(picked.seat.agent, "a");
        // The next member after the one that had it; at the end the host's own reason.
        let mut run = role::Run::new(picked);
        let next = role::next(&engine, &session, &run).expect("the second");
        assert_eq!(next.seat.agent, "b");
        run.tried.push(next.seat.id);
        assert_eq!(
            role::next(&engine, &session, &run).expect_err("none left"),
            "every member has had the task"
        );
        assert_eq!(
            host.picked.lock().expect("picked").last().map(Vec::len),
            Some(2),
            "the members that had the task are passed on"
        );
    }

    #[test]
    fn a_task_a_role_gave_says_its_member_and_attempt_in_task_status() {
        let (engine, _) = roled(DelegateConfig::default());
        let conn = engine.connect(info(false, 0));
        let session = engine.new_session(&conn, std::path::PathBuf::new(), [8; 32]);
        let child = child::Child::new("task-1".to_owned(), "t".to_owned(), "a".to_owned());
        assert!(
            child.served().is_none(),
            "a task that named its source has no member"
        );
        let run = role::Run::new(Pick {
            role: "planner".to_owned(),
            seat: seat("a", "big"),
            ..Pick::default()
        });
        child.serve(run.served());
        super::super::lock(&session.ended).push_back(child);
        let served = session.served_of("task-1").expect("served");
        assert_eq!(served["role"], "planner");
        assert_eq!(served["agent"], "a");
        assert_eq!(served["attempt"], 1);
        assert!(session.served_of("other").is_none());
    }
}

mod cut_off {
    use core::time::Duration;
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;

    use cabuya::mux::{Frame, Limits, Mux, Side};
    use coqui_transport::Channel as _;

    const WAIT: Duration = Duration::from_secs(20);

    /// What another host answers reaches this one over a link of streams: a reply cut off part way is the stream's failure,
    /// never the reply.
    #[test]
    fn a_message_the_other_side_finishes_in_the_middle_of_is_never_handed_over() {
        let (near, far) = crate::local::pair(1 << 16, Arc::new(AtomicBool::new(false)));
        Mux::run(&near, Side::Dialed, Limits::default(), None, |mux| {
            let asked = mux.open("a2a/1").expect("a stream");
            let Some(Frame::Open { stream, .. }) =
                Frame::decode(&far.receive(Some(WAIT)).expect("the link").expect("a frame"))
            else {
                panic!("the first frame opens the stream");
            };
            let part = b"half of ".to_vec();
            for frame in [Frame::More { stream, body: part }, Frame::Finish { stream }] {
                far.send(&frame.encode()).expect("sent");
            }
            let got = asked.receive(Some(WAIT));
            assert!(got.is_err(), "{got:?}");
        });
    }
}
