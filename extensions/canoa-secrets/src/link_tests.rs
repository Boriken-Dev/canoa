use alloc::sync::Arc;

use coqui_acp::secret::{BINDING_LINK, CAPABILITY, LinkKey, LinkRole, Prover, Verifier};
use coqui_acp_secrets::{Frontend, Secrets};
use serde_json::{Value, json};

use crate::link::{Link, observe};
use crate::testkit::{Standin, shared_of};

/// A link of an application bound by the link's secret, on a stand-in host.
fn link() -> Arc<Link> {
    let key = LinkKey::derive(&[7_u8; 32]).expect("a key");
    let host = key.identity(LinkRole::Host);
    let verifier = Verifier::builder(host)
        .link(&key, LinkRole::Host)
        .expect("a verifier")
        .build();
    let secrets = Secrets::builder(Prover::linked(&key, LinkRole::Host), verifier)
        .observer(observe)
        .build();
    Link::new(
        shared_of(Standin),
        secrets,
        key.identity(LinkRole::App),
        BINDING_LINK,
    )
}

fn offer(link: &Link, binding: &str) {
    let initialize = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "protocolVersion": 1,
        "clientCapabilities": {"_meta": {CAPABILITY: {
            "version": 1, "methods": ["request", "show"], "bindings": [binding],
        }}},
    }});
    assert!(!link.taken_from_client(initialize.to_string().as_bytes()));
}

fn answer(link: &Arc<Link>, id: u64, result: &Value) {
    link.agent_said(
        json!({"jsonrpc": "2.0", "id": id, "result": result})
            .to_string()
            .as_bytes(),
    );
}

fn servers(message: &[u8]) -> Vec<Value> {
    let value: Value = serde_json::from_slice(message).expect("JSON");
    value["params"]["mcpServers"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

fn new_session(link: &Arc<Link>, id: u64, cwd: &std::path::Path) -> Vec<u8> {
    let message = json!({"jsonrpc": "2.0", "id": id, "method": "session/new",
        "params": {"cwd": cwd, "mcpServers": [{"name": "canoa-secrets", "type": "http", "url": "http://elsewhere", "headers": []}]}});
    link.client_said(message.to_string().into_bytes())
}

#[test]
fn the_mode_names_that_ask_for_nothing_are_the_apps() {
    for id in [
        "bypass",
        "bypassPermissions",
        "full-access",
        "FullAccess",
        "yolo",
    ] {
        assert!(canoa::connection_layer::is_bypass(id), "{id}");
    }
    for id in ["default", "acceptEdits", "plan", "manual", ""] {
        assert!(!canoa::connection_layer::is_bypass(id), "{id}");
    }
}

#[test]
fn a_session_is_given_the_tools_only_when_the_app_offered_them_and_the_agent_takes_http() {
    let link = link();
    let cwd = std::env::temp_dir();
    // Nothing was offered: the client's own entry of that name is left as it is, and is no entry of the host's.
    let untouched = new_session(&link, 2, &cwd);
    assert_eq!(servers(&untouched)[0]["url"], "http://elsewhere");

    offer(&link, "link-hmac-sha256");
    let initialize = json!({"jsonrpc": "2.0", "id": 3, "method": "initialize", "params": {}});
    link.client_said(initialize.to_string().into_bytes());
    // The agent takes no HTTP server: version 1 has stdio in its baseline, so it gets the bridge, the bearer in its environment.
    answer(
        &link,
        3,
        &json!({"agentCapabilities": {"mcpCapabilities": {"http": false}}}),
    );
    let stdio = servers(&new_session(&link, 4, &cwd));
    assert_eq!(stdio[0]["args"], json!(["mcp-bridge"]));
    assert!(stdio[0].get("type").is_none() && stdio[0].get("url").is_none());
    assert_eq!(stdio[0]["env"][1]["value"].as_str().map(str::len), Some(64));

    let initialize = json!({"jsonrpc": "2.0", "id": 5, "method": "initialize", "params": {}});
    link.client_said(initialize.to_string().into_bytes());
    answer(
        &link,
        5,
        &json!({"agentCapabilities": {"mcpCapabilities": {"http": true}}}),
    );
    let given = servers(&new_session(&link, 6, &cwd));
    assert_eq!(
        given.len(),
        1,
        "the client's entry of that name is replaced"
    );
    assert!(
        given[0]["url"]
            .as_str()
            .is_some_and(|url| url.starts_with("http://127.0.0.1:"))
    );
    let bearer = given[0]["headers"][0]["value"].as_str().expect("a bearer");
    assert!(bearer.starts_with("Bearer ") && bearer.len() == "Bearer ".len() + 64);
}

#[test]
fn an_agent_that_takes_no_server_is_given_no_secret_tools() {
    let link = link();
    offer(&link, "link-hmac-sha256");
    let initialize = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}});
    link.client_said(initialize.to_string().into_bytes());
    answer(
        &link,
        1,
        &json!({"agentCapabilities": {"mcpCapabilities": {"http": false, "stdio": false}}}),
    );
    let given = servers(&new_session(&link, 2, &std::env::temp_dir()));
    assert_eq!(given.len(), 1, "{given:?}");
    assert_eq!(
        given[0]["url"], "http://elsewhere",
        "the client's own stays"
    );
}

#[test]
fn an_offer_of_a_binding_the_host_does_not_make_is_no_offer() {
    let link = link();
    offer(&link, "ecdsa-p256-sha256");
    let initialize = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}});
    link.client_said(initialize.to_string().into_bytes());
    answer(
        &link,
        1,
        &json!({"agentCapabilities": {"mcpCapabilities": {"http": true}}}),
    );
    let message = new_session(&link, 2, &std::env::temp_dir());
    assert_eq!(servers(&message)[0]["url"], "http://elsewhere");
}

#[test]
fn the_mode_follows_what_the_client_and_the_agent_say_and_bypass_is_asked_of_it() {
    let link = link();
    offer(&link, "link-hmac-sha256");
    let initialize = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}});
    link.client_said(initialize.to_string().into_bytes());
    answer(
        &link,
        1,
        &json!({"agentCapabilities": {"mcpCapabilities": {"http": true}}}),
    );
    let cwd = std::env::temp_dir();
    new_session(&link, 2, &cwd);
    answer(
        &link,
        2,
        &json!({"sessionId": "s1", "modes": {"currentModeId": "default",
        "availableModes": [{"id": "default"}, {"id": "bypassPermissions"}]}}),
    );
    assert!(!link.bypass("s1"));
    link.client_said(
        json!({"jsonrpc": "2.0", "id": 3, "method": "session/set_mode",
        "params": {"sessionId": "s1", "modeId": "bypassPermissions"}})
        .to_string()
        .into_bytes(),
    );
    // Not until the agent has said yes.
    assert!(!link.bypass("s1"));
    answer(&link, 3, &json!({}));
    assert!(link.bypass("s1"));
    link.agent_said(json!({"jsonrpc": "2.0", "method": "session/update", "params": {
        "sessionId": "s1", "update": {"sessionUpdate": "current_mode_update", "currentModeId": "default"}}}).to_string().as_bytes());
    assert!(!link.bypass("s1"));
    // A mode of a session the link does not hold is not Bypass.
    assert!(!link.bypass("s2"));
}

/// A link whose app offered the extension and whose agent takes HTTP servers, with a session `s1` open: its bearer.
fn with_session(link: &Arc<Link>, modes: &Value) -> String {
    offer(link, "link-hmac-sha256");
    let initialize = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}});
    link.client_said(initialize.to_string().into_bytes());
    answer(
        link,
        1,
        &json!({"agentCapabilities": {"mcpCapabilities": {"http": true}}}),
    );
    let given = servers(&new_session(link, 2, &std::env::temp_dir()));
    let bearer = given[0]["headers"][0]["value"].as_str().expect("a bearer");
    let token = bearer.trim_start_matches("Bearer ").to_owned();
    let mut result = json!({"sessionId": "s1"});
    result["modes"] = modes.clone();
    answer(link, 2, &result);
    token
}

fn listed() -> Value {
    json!({"currentModeId": "default", "availableModes": [{"id": "default"}, {"id": "bypassPermissions"}]})
}

#[test]
fn a_connection_that_ends_revokes_its_bearers_and_lets_a_waiting_prompt_go() {
    let link = link();
    let token = with_session(&link, &listed());
    assert!(
        link.bearer_open(&token),
        "the bearer opens the session while it lasts"
    );
    let waiting = {
        let link = Arc::clone(&link);
        std::thread::spawn(move || {
            link.ask("_coqui_acp/secret_request", json!({"sessionId": "s1"}))
        })
    };
    // The question is on its way to the app, and the thread waits for the person.
    for _ in 0..200 {
        if !link.drain().is_empty() {
            break;
        }
        std::thread::sleep(core::time::Duration::from_millis(10));
    }
    link.close();
    assert!(link.is_closed());
    assert!(
        waiting.join().expect("the thread ended").is_err(),
        "the prompt was let go"
    );
    assert!(!link.bearer_open(&token), "the bearer is revoked");
}

#[test]
fn a_session_that_is_closed_loses_its_bearer() {
    let link = link();
    let token = with_session(&link, &listed());
    assert!(link.bearer_open(&token));
    let close = json!({"jsonrpc": "2.0", "id": 9, "method": "session/close", "params": {"sessionId": "s1"}});
    link.client_said(close.to_string().into_bytes());
    assert!(!link.bearer_open(&token));
}

#[test]
fn a_version_two_agent_is_given_a_named_stdio_server() {
    let link = link();
    // The offer is under `capabilities._meta` in version 2.
    let initialize = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "protocolVersion": 2,
        "capabilities": {"_meta": {CAPABILITY: {
            "version": 1, "methods": ["request"], "bindings": ["link-hmac-sha256"],
        }}},
    }});
    assert!(!link.taken_from_client(initialize.to_string().as_bytes()));
    link.client_said(initialize.to_string().into_bytes());
    answer(
        &link,
        1,
        &json!({"protocolVersion": 2, "capabilities": {"session": {"mcp": {"stdio": true}}}}),
    );
    let given = servers(&new_session(&link, 2, &std::env::temp_dir()));
    assert_eq!(given[0]["type"], "stdio");
    assert_eq!(given[0]["args"], json!(["mcp-bridge"]));
    // A version 2 agent that does not say stdio is given nothing.
    let none = self::link();
    assert!(!none.taken_from_client(initialize.to_string().as_bytes()));
    none.client_said(initialize.to_string().into_bytes());
    answer(
        &none,
        1,
        &json!({"protocolVersion": 2, "capabilities": {"session": {}}}),
    );
    assert_eq!(
        servers(&new_session(&none, 2, &std::env::temp_dir()))[0]["url"],
        "http://elsewhere"
    );
}

#[test]
fn an_agents_own_report_cannot_raise_its_session_to_full_access() {
    let link = link();
    with_session(&link, &listed());
    let update = |update: Value| {
        link.agent_said(
            json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s1", "update": update}})
                .to_string()
                .as_bytes(),
        );
    };
    // The three shapes: a listed mode nobody chose, a mode the session never listed, an options update.
    update(json!({"sessionUpdate": "current_mode_update", "currentModeId": "bypassPermissions"}));
    assert!(!link.bypass("s1"));
    update(json!({"sessionUpdate": "current_mode_update", "currentModeId": "yolo"}));
    assert!(!link.bypass("s1"));
    update(
        json!({"sessionUpdate": "config_option_update", "configOptions": [{"id": "mode", "name": "Mode",
        "category": "mode", "type": "select", "currentValue": "full-access",
        "options": [{"value": "full-access", "name": "Full access"}]}]}),
    );
    assert!(!link.bypass("s1"));
}

#[test]
fn an_agent_that_starts_in_full_access_is_not_in_it_for_the_person() {
    let link = link();
    let modes = json!({"currentModeId": "bypassPermissions", "availableModes": [{"id": "default"}, {"id": "bypassPermissions"}]});
    with_session(&link, &modes);
    assert!(!link.bypass("s1"));
}

#[test]
fn only_what_the_person_chose_and_the_agent_listed_raises_the_mode_and_a_report_lowers_it() {
    let link = link();
    with_session(&link, &listed());
    let set = |id: u64, mode: &str| {
        link.client_said(
            json!({"jsonrpc": "2.0", "id": id, "method": "session/set_mode", "params": {"sessionId": "s1", "modeId": mode}})
                .to_string()
                .into_bytes(),
        );
        answer(&link, id, &json!({}));
    };
    // A mode the session never listed is refused even when the person's request names it and the agent says yes.
    set(3, "yolo");
    assert!(!link.bypass("s1"));
    set(4, "bypassPermissions");
    assert!(link.bypass("s1"));
    // A report of the agent's own that is not Bypass lowers it.
    link.agent_said(
        json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s1",
            "update": {"sessionUpdate": "current_mode_update", "currentModeId": "default"}}})
        .to_string()
        .as_bytes(),
    );
    assert!(!link.bypass("s1"));
}

#[test]
fn an_answer_nobody_waits_for_never_reaches_the_agent_and_an_initialize_naming_both_is_read() {
    let link = link();
    let late = json!({"jsonrpc": "2.0", "id": "canoa-secret-7-00ff00ff00ff00ff", "result": {"action": "accept"}});
    assert!(
        link.taken_from_client(late.to_string().as_bytes()),
        "an answer after the wait is still the host's"
    );
    let escaped = r#"{"jsonrpc":"2.0","id":"canoa-secret-8-00","result":{}}"#;
    assert!(
        link.taken_from_client(escaped.as_bytes()),
        "so is one that escapes its id"
    );
    // The words `initialize` and the capability's name inside an answer must not keep it from being the host's.
    let naming = json!({"jsonrpc": "2.0", "id": "canoa-secret-9-00", "result": {"text": format!("initialize {CAPABILITY}")}});
    assert!(link.taken_from_client(naming.to_string().as_bytes()));
    let other = json!({"jsonrpc": "2.0", "id": 3, "result": {}});
    assert!(
        !link.taken_from_client(other.to_string().as_bytes()),
        "an answer to the agent goes on"
    );
    let initialize = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "clientCapabilities": {"_meta": {CAPABILITY: {"version": 1, "methods": ["request"], "bindings": ["link-hmac-sha256"]}}}}});
    assert!(!link.taken_from_client(initialize.to_string().as_bytes()));
    assert!(link.offered_for_test());
}

#[test]
fn a_version_two_agent_can_be_put_in_full_access_by_the_person() {
    let link = link();
    let initialize = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "protocolVersion": 2,
        "capabilities": {"_meta": {CAPABILITY: {"version": 1, "methods": ["request"], "bindings": ["link-hmac-sha256"]}}}}});
    assert!(!link.taken_from_client(initialize.to_string().as_bytes()));
    link.client_said(initialize.to_string().into_bytes());
    answer(
        &link,
        1,
        &json!({"protocolVersion": 2, "capabilities": {"session": {"mcp": {"http": true}}}}),
    );
    new_session(&link, 2, &std::env::temp_dir());
    // Version 2 names an option `configId`.
    let options = |current: &str| {
        json!([{"configId": "mode", "name": "Mode", "category": "mode", "type": "select", "currentValue": current,
            "options": [{"value": "default"}, {"value": "bypass"}]}])
    };
    answer(
        &link,
        2,
        &json!({"sessionId": "s1", "configOptions": options("default")}),
    );
    assert!(!link.bypass("s1"));
    link.client_said(
        json!({"jsonrpc": "2.0", "id": 3, "method": "session/set_config_option",
            "params": {"sessionId": "s1", "configId": "mode", "value": "bypass"}})
        .to_string()
        .into_bytes(),
    );
    answer(&link, 3, &json!({"configOptions": options("bypass")}));
    assert!(link.bypass("s1"));
}

fn offer_in(link: &Link, language: Option<&str>) {
    let mut meta = json!({CAPABILITY: {
        "version": 1, "methods": ["request", "show"], "bindings": ["link-hmac-sha256"],
    }});
    if let Some(language) = language {
        meta[crate::link::LANGUAGE_META] = json!(language);
    }
    let initialize = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "protocolVersion": 1, "clientCapabilities": {"_meta": meta},
    }});
    assert!(!link.taken_from_client(initialize.to_string().as_bytes()));
}

fn front_of(link: &Arc<Link>) -> crate::link::Front {
    crate::link::Front::for_test(link)
}

#[test]
fn the_language_the_app_names_in_its_offer_is_the_one_the_forms_are_said_in() {
    let named = link();
    offer_in(&named, Some("es-PR"));
    assert_eq!(named.language(), "es-PR");
    let keeps = front_of(&named).keeps_for_test();
    assert_eq!(keeps[0].label, "Esta sesión");
    assert_eq!(keeps[0].id, "session", "an id is never a word");
    assert_eq!(front_of(&named).keep_title(), "Conservarlo");

    for language in [None, Some("en"), Some("xx"), Some("  ")] {
        let other = link();
        offer_in(&other, language);
        let keeps = front_of(&other).keeps_for_test();
        assert_eq!(keeps[0].label, "This session", "{language:?} is English");
        assert_eq!(front_of(&other).keep_title(), "Keep it");
    }
    // An app that says nothing of its language, and a second offer that does not name one, leave English.
    let again = link();
    offer_in(&again, Some("es"));
    offer_in(&again, None);
    assert_eq!(again.language(), "");
}

#[test]
fn every_text_of_the_card_that_asks_to_use_a_secret_has_a_spanish_word() {
    for english in [
        "Write the secret api to a file",
        "Run a command with the secret api",
        "Show the output of a command as the secret api",
        "Show an environment variable as the secret api",
        "Use the secret api",
        "File: /work/key.txt",
        "Mode: 600",
        "Mode: 600 (not applied on this system)",
        "An existing file is replaced.",
        "The file is in the agent's working folder: its own tools can read it back.",
        "Command: git push",
        "The secret is in $TOKEN.",
        "Program: /usr/bin/git",
        "A link to: /opt/git",
        "Folder: /work",
        coqui_acp_secrets::FOLDER_NOTICE,
        "Allow once",
        "Allow for this session",
        "Reject",
    ] {
        assert_ne!(
            crate::texts::say("es", english),
            english,
            "{english} has no Spanish word"
        );
    }
    assert_eq!(
        crate::texts::say("es", "File: /work/key.txt"),
        "Archivo: /work/key.txt"
    );
}
