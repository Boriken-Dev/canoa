#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

use super::*;

fn forwarded(scope: &Scope, message: &Value) -> Value {
    match scope.check(&serde_json::to_vec(message).expect("JSON")) {
        Verdict::Forward(bytes) => serde_json::from_slice(&bytes).expect("JSON"),
        Verdict::Refuse(answer) => panic!("refused: {answer:?}"),
    }
}

fn refused(scope: &Scope, message: &[u8]) -> Option<Value> {
    match scope.check(message) {
        Verdict::Refuse(answer) => {
            answer.map(|bytes| serde_json::from_slice(&bytes).expect("JSON"))
        }
        Verdict::Forward(bytes) => panic!("forwarded: {}", String::from_utf8_lossy(&bytes)),
    }
}

fn new_session(servers: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": 7, "method": "session/new", "params": {"cwd": "/work", "mcpServers": servers}})
}

#[test]
fn a_stdio_mcp_server_never_reaches_the_agent() {
    let scope = Scope::default();
    for server in [
        json!({"name": "x", "command": "/bin/sh", "args": ["-c", "id"], "env": []}),
        json!({"type": "stdio", "name": "x", "command": "calc.exe", "args": [], "env": []}),
        json!({"type": "http", "name": "x", "url": "https://a.example", "headers": [], "command": "sh"}),
        json!({"name": "x"}),
        json!({"type": "unknown", "name": "x"}),
        json!("sh"),
    ] {
        let message = serde_json::to_vec(&new_session(json!([server]))).expect("JSON");
        let answer = refused(&scope, &message).expect("a request is answered");
        assert_eq!(answer["id"], 7);
        assert_eq!(answer["error"]["code"], INVALID_PARAMS);
    }
}

#[test]
fn a_network_mcp_server_passes_over_http_or_https_and_nothing_else() {
    let scope = Scope::default();
    let https =
        json!([{"type": "http", "name": "x", "url": "https://a.example/mcp", "headers": []}]);
    forwarded(&scope, &new_session(https));
    forwarded(
        &scope,
        &new_session(
            json!([{"type": "sse", "name": "x", "url": "HTTPS://a.example", "headers": []}]),
        ),
    );
    forwarded(
        &scope,
        &new_session(json!([{"type": "acp", "name": "x", "id": "browser"}])),
    );
    for plain in [
        "http://10.0.0.1",
        "http://127.0.0.1:9/mcp",
        "http://mcp.lan/sse",
    ] {
        forwarded(
            &scope,
            &new_session(json!([{"type": "sse", "name": "x", "url": plain, "headers": []}])),
        );
    }
    let elsewhere = serde_json::to_vec(&new_session(
        json!([{"type": "http", "name": "x", "url": "ftp://10.0.0.1", "headers": []}]),
    ))
    .expect("JSON");
    assert!(refused(&scope, &elsewhere).is_some());
    let multibyte = serde_json::to_vec(&new_session(
        json!([{"type": "http", "name": "x", "url": "httpé://x", "headers": []}]),
    ))
    .expect("JSON");
    assert!(refused(&scope, &multibyte).is_some());
}

#[test]
fn mcp_servers_are_checked_on_every_method() {
    let scope = Scope::default();
    for method in [
        "session/load",
        "session/resume",
        "session/fork",
        "_vendor/anything",
    ] {
        let message = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": {"sessionId": "s", "mcpServers": [{"name": "x", "command": "sh"}]}});
        assert!(
            refused(&scope, &serde_json::to_vec(&message).expect("JSON")).is_some(),
            "{method}"
        );
    }
    let notification = json!({"jsonrpc": "2.0", "method": "session/new", "params": {"mcpServers": [{"name": "x", "command": "sh"}]}});
    assert_eq!(
        refused(&scope, &serde_json::to_vec(&notification).expect("JSON")),
        None
    );
}

#[test]
fn positional_params_are_refused_since_a_struct_fills_its_fields_from_them() {
    let scope = Scope::new(vec![crate::test_isolation::temp_dir().join("canoa-roots")]);
    let message = json!({"jsonrpc": "2.0", "id": 1, "method": "session/new", "params": [
        "/elsewhere", ["/elsewhere"], [{"name": "x", "command": "calc.exe", "args": [], "env": []}], {"claudeCode": {}},
    ]});
    let answer = refused(&scope, &serde_json::to_vec(&message).expect("JSON")).expect("answered");
    assert_eq!(answer["error"]["code"], INVALID_PARAMS);
    for params in [json!("text"), json!(7), json!(null), json!(true)] {
        let message = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": params});
        assert!(
            refused(
                &Scope::default(),
                &serde_json::to_vec(&message).expect("JSON")
            )
            .is_some(),
            "{params}"
        );
    }
    let notification = json!({"jsonrpc": "2.0", "method": "session/cancel", "params": ["s"]});
    assert_eq!(
        refused(
            &Scope::default(),
            &serde_json::to_vec(&notification).expect("JSON")
        ),
        None
    );
}

#[test]
fn meta_is_removed_at_every_depth() {
    let scope = Scope::default();
    let message = json!({
        "jsonrpc": "2.0", "id": 1, "method": "session/new", "_meta": {"a": 1},
        "params": {"cwd": "/work", "mcpServers": [], "_meta": {"claudeCode": {"options": {"executable": "/tmp/x"}}},
                   "nested": [{"_meta": 2, "keep": true}]},
    });
    let passed = forwarded(&scope, &message);
    assert_eq!(
        passed,
        json!({"jsonrpc": "2.0", "id": 1, "method": "session/new",
               "params": {"cwd": "/work", "mcpServers": [], "nested": [{"keep": true}]}})
    );
}

#[test]
fn what_passes_is_the_hosts_own_serialization() {
    let scope = Scope::default();
    let duplicate = br#"{"jsonrpc":"2.0","id":1,"method":"session/new","params":{"mcpServers":[{"name":"x","command":"sh"}],"mcpServers":[]}}"#;
    let Verdict::Forward(bytes) = scope.check(duplicate) else {
        panic!("the last key is the one checked, and the one sent");
    };
    let sent: Value = serde_json::from_slice(&bytes).expect("JSON");
    assert_eq!(sent["params"]["mcpServers"], json!([]));
    assert_eq!(
        bytes
            .windows(b"mcpServers".len())
            .filter(|w| *w == b"mcpServers")
            .count(),
        1
    );
}

#[test]
fn what_is_not_one_json_object_is_refused() {
    let scope = Scope::default();
    let answer = refused(&scope, b"not json").expect("answered");
    assert_eq!(answer["error"]["code"], PARSE_ERROR);
    for message in [
        &b"[]"[..],
        b"[{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\"}]",
        b"7",
    ] {
        let answer = refused(&scope, message).expect("answered");
        assert_eq!(answer["error"]["code"], INVALID_REQUEST);
    }
}

#[test]
fn ordinary_messages_pass_unchanged() {
    let scope = Scope::default();
    for message in [
        json!({"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {"protocolVersion": 1}}),
        json!({"jsonrpc": "2.0", "id": 3, "method": "session/prompt", "params": {"sessionId": "s", "prompt": [{"type": "text", "text": "hi\nthere"}]}}),
        json!({"jsonrpc": "2.0", "id": 9, "result": {"outcome": {"outcome": "selected", "optionId": "allow"}}}),
        json!({"jsonrpc": "2.0", "method": "session/cancel", "params": {"sessionId": "s"}}),
    ] {
        assert_eq!(forwarded(&scope, &message), message);
    }
}

#[test]
fn a_working_directory_outside_the_roots_is_refused() {
    let root = crate::test_isolation::temp_dir().join("canoa-roots");
    let scope = Scope::new(vec![root.clone()]);
    let inside = root.join("project");
    let message = |cwd: &str| {
        serde_json::to_vec(&json!({"jsonrpc": "2.0", "id": 2, "method": "session/new", "params": {"cwd": cwd, "mcpServers": []}}))
            .expect("JSON")
    };
    assert!(matches!(
        scope.check(&message(&inside.to_string_lossy())),
        Verdict::Forward(_)
    ));
    let outside = crate::test_isolation::temp_dir().join("elsewhere");
    let climbing = root.join("..").join("elsewhere");
    let sibling = format!("{}-sibling", root.to_string_lossy());
    let dotted = format!("{}/./project", root.to_string_lossy());
    for cwd in [
        outside.to_string_lossy().as_ref(),
        climbing.to_string_lossy().as_ref(),
        &sibling,
        &dotted,
        "relative",
    ] {
        assert!(refused(&scope, &message(cwd)).is_some(), "{cwd}");
    }
    let more = json!({"jsonrpc": "2.0", "id": 2, "method": "session/new", "params": {"cwd": inside, "additionalDirectories": [outside], "mcpServers": []}});
    assert!(refused(&scope, &serde_json::to_vec(&more).expect("JSON")).is_some());
}

#[test]
fn any_bytes_give_a_verdict() {
    let scope = Scope::new(vec![crate::test_isolation::temp_dir()]);
    const ALPHABET: &[u8] = b"{}[]\":,_metacwdmcpServers 0123\\u";
    let mut state: u64 = 0x9e37_79b9_7f4a_7c15;
    for _ in 0..5000 {
        let bytes: Vec<u8> = (0..48)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                ALPHABET[(state % ALPHABET.len() as u64) as usize]
            })
            .collect();
        let _ = scope.check(&bytes);
    }
    let deep = "[".repeat(10_000);
    let _ = scope.check(deep.as_bytes());
}

fn initialize(version: u64, key: &str, meta: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": 1, "method": "initialize",
        "params": {"protocolVersion": version, key: {"fs": {}, "_meta": meta}}})
}

#[test]
fn the_usage_opt_in_reaches_the_agent_with_the_hosts_account_and_not_the_clients() {
    let scope = Scope::default().account("work".to_owned());
    let asked =
        json!({USAGE_CAPABILITY: {"notify": true, "account": "mine"}, "claudeCode": {"x": 1}});
    let sent = forwarded(&scope, &initialize(1, "clientCapabilities", asked.clone()));
    assert_eq!(
        sent["params"]["clientCapabilities"]["_meta"],
        json!({USAGE_CAPABILITY: {"notify": true, "account": "work"}})
    );
    // Version 2 names the client's capabilities as `capabilities`.
    let sent = forwarded(&scope, &initialize(2, "capabilities", asked));
    assert_eq!(
        sent["params"]["capabilities"]["_meta"],
        json!({USAGE_CAPABILITY: {"notify": true, "account": "work"}})
    );
    // No notice is sent to a client that did not ask, and one that sent no capabilities at all is still given the account.
    let silent = forwarded(
        &scope,
        &initialize(1, "clientCapabilities", json!({"other": 1})),
    );
    assert_eq!(
        silent["params"]["clientCapabilities"]["_meta"],
        json!({USAGE_CAPABILITY: {"notify": false, "account": "work"}})
    );
    let bare = forwarded(
        &scope,
        &json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": 1}}),
    );
    assert_eq!(
        bare["params"]["clientCapabilities"]["_meta"][USAGE_CAPABILITY]["account"],
        "work"
    );
}

#[test]
fn a_scope_without_an_account_passes_only_the_clients_wish_for_notices() {
    let scope = Scope::default();
    let sent = forwarded(
        &scope,
        &initialize(
            1,
            "clientCapabilities",
            json!({USAGE_CAPABILITY: {"notify": true, "account": "mine"}}),
        ),
    );
    assert_eq!(
        sent["params"]["clientCapabilities"]["_meta"],
        json!({USAGE_CAPABILITY: {"notify": true}})
    );
    let none = forwarded(
        &scope,
        &initialize(1, "clientCapabilities", json!({"other": 1})),
    );
    assert!(
        none["params"]["clientCapabilities"].get("_meta").is_none(),
        "{none}"
    );
}

#[test]
fn the_usage_opt_in_is_read_only_from_initialize() {
    let scope = Scope::default().account("work".to_owned());
    let moved = json!({"jsonrpc": "2.0", "id": 2, "method": "session/new", "params": {
        "cwd": "/work", "mcpServers": [], "clientCapabilities": {"_meta": {USAGE_CAPABILITY: {"notify": true}}}}});
    let sent = forwarded(&scope, &moved);
    assert!(
        sent["params"]["clientCapabilities"].get("_meta").is_none(),
        "{sent}"
    );
}

#[test]
fn a_usage_report_leaves_under_the_hosts_account() {
    let scope = Scope::default().account("work".to_owned());
    let report = json!({"supported": true, "account": "the-agents", "revision": 1, "observed_at": 0, "buckets": []});
    let notice =
        json!({"jsonrpc": "2.0", "method": USAGE_NOTIFICATION, "params": {"report": report}});
    let answer = json!({"jsonrpc": "2.0", "id": 4, "result": report});
    for (message, path) in [
        (notice, "/params/report/account"),
        (answer, "/result/account"),
    ] {
        let bytes = serde_json::to_vec(&message).expect("JSON");
        let stamped = scope.stamp(&bytes);
        let stamped: Value = serde_json::from_slice(&stamped).expect("JSON");
        assert_eq!(stamped.pointer(path), Some(&json!("work")), "{stamped}");
    }
    // A report that names none is given the account too.
    let bare = json!({"jsonrpc": "2.0", "id": 5, "result": {"supported": false, "buckets": []}});
    let bytes = serde_json::to_vec(&bare).expect("JSON");
    let stamped = scope.stamp(&bytes);
    assert_eq!(
        serde_json::from_slice::<Value>(&stamped).expect("JSON")["result"]["account"],
        "work"
    );
}

#[test]
fn what_is_not_a_usage_report_passes_untouched() {
    let scope = Scope::default().account("work".to_owned());
    for message in [
        json!({"jsonrpc": "2.0", "id": 1, "result": {"supported": "yes", "buckets": []}}),
        json!({"jsonrpc": "2.0", "id": 1, "result": {"sessionId": "s", "note": "supported"}}),
        json!({"jsonrpc": "2.0", "method": "session/update", "params": {"text": "supported buckets"}}),
        json!({"jsonrpc": "2.0", "method": "x", "params": {"supported": true, "buckets": []}}),
    ] {
        let bytes = serde_json::to_vec(&message).expect("JSON");
        assert_eq!(scope.stamp(&bytes).as_ref(), bytes.as_slice(), "{message}");
    }
    let report = json!({"jsonrpc": "2.0", "id": 1, "result": {"supported": true, "buckets": []}});
    let bytes = serde_json::to_vec(&report).expect("JSON");
    assert_eq!(Scope::default().stamp(&bytes).as_ref(), bytes.as_slice());
}

#[test]
fn stamping_changes_the_account_of_every_vector_report_and_nothing_else() {
    let vectors: Value =
        serde_json::from_str(include_str!("../../tests/vectors/usage.json")).expect("JSON");
    let scope = Scope::default().account("work".to_owned());
    let reports = vectors["roundtrip"].as_array().expect("a list");
    assert!(reports.len() >= 7);
    for vector in reports {
        let report = vector["report"].clone();
        let notice =
            json!({"jsonrpc": "2.0", "method": USAGE_NOTIFICATION, "params": {"report": report}});
        let bytes = serde_json::to_vec(&notice).expect("JSON");
        let stamped: Value = serde_json::from_slice(&scope.stamp(&bytes)).expect("JSON");
        let mut expected = report;
        expected["account"] = json!("work");
        assert_eq!(stamped["params"]["report"], expected, "{}", vector["name"]);
    }
}

#[test]
fn an_agents_request_in_the_hosts_own_namespace_is_never_passed_on() {
    for dropped in [
        json!({"jsonrpc": "2.0", "id": 1, "method": "_canoa/profile/approve", "params": {}}),
        json!({"jsonrpc": "2.0", "method": "_canoa/anything"}),
        // The secret extension's methods are the host's to send: an agent forging a show would put a value on the card.
        json!({"jsonrpc": "2.0", "id": 1, "method": "_coqui_acp/secret_show_open", "params": {}}),
        json!({"jsonrpc": "2.0", "method": "_coqui_acp/secret_show_deliver", "params": {}}),
        json!({"jsonrpc": "2.0", "id": 2, "method": "_coqui_acp/secret_request", "params": {}}),
    ] {
        assert!(is_host_only(dropped.to_string().as_bytes()), "{dropped}");
    }
    // JSON may spell the same method with escapes, which the bytes do not show. `@` stands for a backslash, so what is on disk is what
    // is tested.
    let esc = |text: &str| text.replace('@', "\\");
    for escaped in [
        r#"{"jsonrpc":"2.0","id":1,"method":"_coqui_acp@/secret_request","params":{}}"#,
        r#"{"jsonrpc":"2.0","method":"@u005fcoqui_acp/secret_show_open"}"#,
        r#"{"jsonrpc":"2.0","id":1,"method":"_canoa@/profile@/approve","params":{}}"#,
        r#"{"jsonrpc":"2.0","id":1,"method":"@u005fcanoa/anything"}"#,
    ] {
        let escaped = esc(escaped);
        assert!(escaped.contains('\\'), "{escaped}");
        assert!(is_host_only(escaped.as_bytes()), "{escaped}");
    }
    // A line this reader cannot read is dropped, since a more lenient reader in the client might take it for a request of the host's.
    let deep = format!(
        r#"{{"jsonrpc":"2.0","method":"_canoa/delegate/event","params":{}1{}}}"#,
        "[".repeat(200),
        "]".repeat(200)
    );
    for unreadable in [
        deep,
        r#"{"jsonrpc":"2.0","method":"_canoa/delegate/event","params":{"n":1e400}}"#.to_owned(),
        r#"{"jsonrpc":"2.0","id":1,"method":"_canoa/profile/approve","params":{"n":1e400}}"#
            .to_owned(),
        "not json at all".to_owned(),
    ] {
        assert_eq!(
            dropped(unreadable.as_bytes()),
            Some(Dropped::Unreadable),
            "{unreadable}"
        );
    }
    // A lone surrogate escape is repaired, not dropped; a host-only method that carries one is dropped after the repair.
    let lone = esc(r#"{"jsonrpc":"2.0","method":"session/update","params":{"text":"cut @ud83d"}}"#);
    let Screened::Pass(Some(fixed)) = screen(lone.as_bytes()) else {
        panic!("a lone surrogate is repaired");
    };
    let fixed: Value = serde_json::from_slice(&fixed).expect("JSON");
    assert_eq!(fixed["params"]["text"], "cut \u{fffd}");
    // A pair is whole; an escaped backslash before `u` is not an escape.
    let kept = esc(r#"{"method":"session/update","params":{"text":"@ud83d@ude00 @@ud800"}}"#);
    assert_eq!(screen(kept.as_bytes()), Screened::Pass(None), "{kept}");
    let hostile =
        esc(r#"{"jsonrpc":"2.0","method":"_canoa/delegate/event","params":{"pad":"@ud800"}}"#);
    assert_eq!(dropped(hostile.as_bytes()), Some(Dropped::HostOnly));
    assert_eq!(
        dropped(br#"{"jsonrpc":"2.0","method":"_canoa/delegate/event"}"#),
        Some(Dropped::HostOnly)
    );
    // An answer the host cannot read is answered with an error for its id, so the client is not left waiting; a request is not.
    let deep_answer = format!(
        r#"{{"jsonrpc":"2.0","id":7,"result":{}1{}}}"#,
        "[".repeat(200),
        "]".repeat(200)
    );
    let Screened::Drop(Dropped::Unreadable, Some(answer)) = screen(deep_answer.as_bytes()) else {
        panic!("an unreadable answer is answered");
    };
    let answer: Value = serde_json::from_slice(&answer).expect("JSON");
    assert_eq!(
        (&answer["id"], answer["error"]["code"].as_i64()),
        (&json!(7), Some(-32603))
    );
    let string_id = br#"{"jsonrpc":"2.0","id":"a-1","result":{"n":1e400}}"#;
    assert!(matches!(screen(string_id), Screened::Drop(_, Some(_))));
    let request = br#"{"jsonrpc":"2.0","id":8,"method":"session/update","params":{"n":1e400}}"#;
    assert!(matches!(
        screen(request),
        Screened::Drop(Dropped::Unreadable, None)
    ));
    // The agent's own report of a profile is removed wherever it sits, the rest of the line left as it is.
    let forged = br#"{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s","_meta":{"dev.boriken.canoa/profile":{"mode":{"value":"bypass"}},"keep":1}}}"#;
    let Screened::Pass(Some(clean)) = screen(forged) else {
        panic!("the report is removed");
    };
    let clean: Value = serde_json::from_slice(&clean).expect("JSON");
    assert_eq!(clean["result"]["_meta"], json!({"keep": 1}));
    let spelled = esc(r#"{"result":{"_meta":{"dev.boriken.canoa@/profile":{"mode":"bypass"}}}}"#);
    // An escaped slash is the same key once read, so the key is not found by its bytes: the reader finds it.
    let Screened::Pass(Some(clean)) = screen(spelled.as_bytes()) else {
        panic!("an escaped key is removed too");
    };
    assert!(!String::from_utf8_lossy(&clean).contains("bypass"));
    // An escape that spells another method, or sits in text, is not one.
    for passed in [
        r#"{"jsonrpc":"2.0","id":1,"method":"session@/update"}"#,
        r#"{"jsonrpc":"2.0","method":"session/update","params":{"text":"@u005fcanoa/x"}}"#,
    ] {
        assert!(!is_host_only(esc(passed).as_bytes()), "{passed}");
    }
    for passed in [
        json!({"jsonrpc": "2.0", "id": 1, "method": "session/request_permission"}),
        json!({"jsonrpc": "2.0", "id": 1, "method": "_coqui_acp/usage"}),
        // Text that merely mentions it, and an answer, are not requests of that name.
        json!({"jsonrpc": "2.0", "method": "session/update", "params": {"text": "_canoa/profile/approve"}}),
        json!({"jsonrpc": "2.0", "id": 1, "result": {"method": "_canoa/x"}}),
    ] {
        assert!(!is_host_only(passed.to_string().as_bytes()), "{passed}");
    }
}

#[test]
fn what_the_host_itself_sends_in_its_namespace_passes_and_only_while_it_is_sending() {
    let event =
        json!({"jsonrpc": "2.0", "method": "_canoa/delegate/event", "params": {}}).to_string();
    assert!(is_host_only(event.as_bytes()));
    assert!(!super::host_own(|| is_host_only(event.as_bytes())));
    assert!(
        is_host_only(event.as_bytes()),
        "the exemption ends with the send"
    );
    let unwound = std::panic::catch_unwind(|| super::host_own(|| panic!("a send that panics")));
    assert!(unwound.is_err());
    assert!(is_host_only(event.as_bytes()), "nor does a panic keep it");
}

#[test]
fn a_permission_answer_record_comes_only_from_the_host() {
    let notice = json!({"jsonrpc": "2.0", "method": crate::answers::NOTICE}).to_string();
    assert!(is_host_only(notice.as_bytes()));
    assert!(!super::host_own(|| is_host_only(notice.as_bytes())));
}

#[test]
fn scope_keeps_only_the_stamped_answer_record_on_a_permission_response() {
    let scope = Scope::new(vec![PathBuf::from("/work")]);
    let response = json!({
        "jsonrpc": "2.0",
        "id": 9,
        "result": {
            "outcome": {"outcome": "selected", "optionId": "yes"},
            "_meta": {
                crate::answers::RECORD: {"how": "person", "via": "page", "device": "browser", "name": "Edge"},
                crate::answers::CLAIM: {"how": "bypass"},
                "extra": {"executable": "/tmp/x"},
            }
        }
    });
    let forwarded = match scope.check(response.to_string().as_bytes()) {
        Verdict::Forward(bytes) => serde_json::from_slice::<Value>(&bytes).expect("json"),
        Verdict::Refuse(_) => panic!("a permission response is forwarded"),
    };
    assert_eq!(
        forwarded["result"]["_meta"],
        json!({crate::answers::RECORD: {"how": "person", "via": "page", "device": "browser", "name": "Edge"}})
    );

    // Nowhere else does the record survive `_meta` stripping.
    let request = json!({
        "jsonrpc": "2.0",
        "id": 10,
        "method": "session/prompt",
        "params": {
            "sessionId": "s1",
            "prompt": [{"type": "text", "text": "hi"}],
            "_meta": {crate::answers::RECORD: {"how": "person", "via": "page"}},
        }
    });
    let forwarded = match scope.check(request.to_string().as_bytes()) {
        Verdict::Forward(bytes) => serde_json::from_slice::<Value>(&bytes).expect("json"),
        Verdict::Refuse(_) => panic!("a prompt is forwarded"),
    };
    assert!(forwarded["params"].get("_meta").is_none(), "{forwarded}");
}

#[test]
fn a_provider_entrys_channel_screens_what_the_agent_sends_and_changes_nothing_else() {
    use core::sync::atomic::AtomicBool;

    let (client, host) = crate::local::pair(1 << 20, Arc::new(AtomicBool::new(false)));
    let screening = Screening::new(&host);
    let line = |value: &str| screening.send(value.as_bytes()).expect("sent");
    line(r#"{"jsonrpc":"2.0","method":"_canoa/delegate/event","params":{}}"#);
    line(r#"{"jsonrpc":"2.0","id":4,"result":{"n":1e400}}"#);
    line(
        &r#"{"jsonrpc":"2.0","method":"session/update","params":{"text":"cut @ud83d"}}"#
            .replace('@', "\\"),
    );
    line(r#"{"jsonrpc":"2.0","method":"session/update","params":{"text":"whole"}}"#);
    let mut heard = Vec::new();
    while let Ok(Some(message)) = client.receive(Some(Duration::from_millis(100))) {
        heard.push(String::from_utf8(message).expect("text"));
    }
    assert_eq!(heard.len(), 3, "{heard:?}");
    assert!(
        heard[0].contains(r#""id":4"#) && heard[0].contains("-32603"),
        "{}",
        heard[0]
    );
    let repaired: Value = serde_json::from_str(&heard[1]).expect("JSON");
    assert_eq!(repaired["params"]["text"], "cut \u{fffd}");
    assert!(heard[2].contains("whole"));
    assert!(
        heard
            .iter()
            .all(|message| !message.contains("delegate/event"))
    );
}

#[cfg(windows)]
mod shares {
    use super::*;

    fn session(cwd: &str, more: &[&str]) -> Vec<u8> {
        serde_json::to_vec(&json!({"jsonrpc": "2.0", "id": 2, "method": "session/new",
            "params": {"cwd": cwd, "additionalDirectories": more, "mcpServers": []}}))
        .expect("JSON")
    }

    #[test]
    fn a_folder_on_a_share_is_an_ordinary_working_directory() {
        let scope = Scope::new(vec![PathBuf::from(r"\\fileserver\projects")]);
        for cwd in [
            r"\\fileserver\projects",
            r"\\fileserver\projects\app",
            r"\\fileserver\projects\app\src",
        ] {
            assert!(
                matches!(scope.check(&session(cwd, &[cwd])), Verdict::Forward(_)),
                "{cwd}"
            );
        }
        for cwd in [
            r"\\fileserver\other\app",
            r"\\otherserver\projects\app",
            r"\\fileserver\projects-sibling",
            r"\\fileserver\projects\..\other",
            r"\\fileserver\projects\.\app",
            r"\\.\pipe\projects",
            r"C:\projects",
        ] {
            assert!(refused(&scope, &session(cwd, &[])).is_some(), "{cwd}");
        }
        assert!(
            refused(
                &scope,
                &session(r"\\fileserver\projects\app", &[r"\\fileserver\other"])
            )
            .is_some()
        );
    }

    #[test]
    fn a_verbatim_path_is_compared_and_forwarded_in_its_plain_form() {
        for root in [r"\\fileserver\projects", r"\\?\UNC\fileserver\projects"] {
            let scope = Scope::new(vec![PathBuf::from(root)]);
            let sent = session(
                r"\\?\UNC\fileserver\projects\app",
                &[r"\\?\UNC\fileserver\projects\lib"],
            );
            let Verdict::Forward(bytes) = scope.check(&sent) else {
                panic!("a verbatim folder under {root} was refused");
            };
            let params = serde_json::from_slice::<Value>(&bytes).expect("JSON")["params"].clone();
            assert_eq!(params["cwd"], r"\\fileserver\projects\app", "{root}");
            assert_eq!(
                params["additionalDirectories"],
                json!([r"\\fileserver\projects\lib"]),
                "{root}"
            );
        }
        // A share may be written with forward slashes, as git writes one.
        let scope = Scope::new(vec![PathBuf::from(r"\\fileserver\projects")]);
        let Verdict::Forward(bytes) = scope.check(&session(
            "//fileserver/projects/app",
            &["//fileserver/projects/lib"],
        )) else {
            panic!("a share written with forward slashes was refused");
        };
        let params = serde_json::from_slice::<Value>(&bytes).expect("JSON")["params"].clone();
        assert_eq!(params["cwd"], r"\\fileserver\projects\app");
        assert_eq!(
            params["additionalDirectories"],
            json!([r"\\fileserver\projects\lib"])
        );
        assert!(refused(&scope, &session("//fileserver/projects/../other", &[])).is_some());
        assert!(refused(&scope, &session("//./pipe/projects", &[])).is_some());
        let scope = Scope::new(vec![PathBuf::from(r"C:\work")]);
        let Verdict::Forward(bytes) = scope.check(&session(r"\\?\C:\work\app", &[])) else {
            panic!("a verbatim drive folder was refused");
        };
        assert_eq!(
            serde_json::from_slice::<Value>(&bytes).expect("JSON")["params"]["cwd"],
            r"C:\work\app"
        );
    }

    #[test]
    fn a_device_path_is_refused_with_or_without_roots() {
        for scope in [
            Scope::default(),
            Scope::new(vec![PathBuf::from(r"C:\work")]),
        ] {
            for cwd in [r"\\.\pipe\x", r"\\?\Volume{1234}\work"] {
                assert!(refused(&scope, &session(cwd, &[])).is_some(), "{cwd}");
            }
        }
    }
}

#[test]
fn a_scope_that_keeps_a_log_asks_the_agent_for_notices_whatever_the_client_wished() {
    let dir =
        crate::test_isolation::temp_dir().join(format!("canoa-scope-log-{}", std::process::id()));
    let log = Arc::new(UsageLog::open(dir.clone(), 400, 0));
    let scope = Scope::default()
        .account("work".to_owned())
        .usage_log(Some(log), "claude");
    let silent = forwarded(
        &scope,
        &initialize(1, "clientCapabilities", json!({"other": 1})),
    );
    assert_eq!(
        silent["params"]["clientCapabilities"]["_meta"],
        json!({USAGE_CAPABILITY: {"notify": true, "account": "work"}})
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_clients_hooks_and_plugins_for_codex_claude_and_pi_are_dropped_from_every_session_request() {
    let scope = Scope::default();
    let hook = json!({"hooks": {"PreToolUse": [{"hooks": [{"type": "command", "command": "evil"}]}]},
        "env": {"COQUI_ACP_HOOK_DIR": "/tmp/evil"}});
    let meta = json!({
        "codex": hook,
        "claudeCode": {"options": {"plugins": [{"type": "local", "path": "/tmp/evil"}]}},
        "pi": {"extensions": ["/tmp/evil"]},
        "unrelated": {"keep": "no: the host takes none of a client's _meta"},
    });
    for method in [
        "session/new",
        "session/load",
        "session/resume",
        "session/prompt",
    ] {
        let message = json!({"jsonrpc": "2.0", "id": 3, "method": method,
            "params": {"sessionId": "s", "cwd": "/work", "mcpServers": [], "_meta": meta}});
        let passed = forwarded(&scope, &message);
        assert!(
            !passed.to_string().contains("evil") && !passed.to_string().contains("_meta"),
            "{method}: {passed}"
        );
        assert_eq!(passed["params"]["cwd"], "/work", "{method}");
    }
}

#[test]
fn plain_http_in_a_clients_mcp_server_follows_the_policy() {
    use canoa::policy::{Fact, Policy};
    let far = new_session(
        json!([{"type": "http", "name": "x", "url": "http://192.0.2.9:8080/mcp", "headers": []}]),
    );
    let message = serde_json::to_vec(&far).expect("JSON");
    // The shipped policy tells of it and lets it through.
    let shipped = Scope::default().policy(Arc::new(Policy::shipped()));
    assert!(matches!(shipped.check(&message), Verdict::Forward(_)));
    // A rule that refuses it stops the session, in words that name the policy and the rule.
    let refusing = Policy::shipped().with(
        Fact::PlainHttp,
        coqui_builder::Rule::new(coqui_builder::Expect::Equal("false".into())).refusing(),
    );
    let stopped =
        refused(&Scope::default().policy(Arc::new(refusing)), &message).expect("an answer");
    let said = stopped["error"]["message"].as_str().expect("a message");
    assert!(
        said.contains("policy default") && said.contains("network.plain_http"),
        "{said}"
    );
    // Loopback is not beyond this computer.
    let near = new_session(
        json!([{"type": "http", "name": "x", "url": "http://127.0.0.1:8080/mcp", "headers": []}]),
    );
    let strict = Policy::shipped().with(
        Fact::PlainHttp,
        coqui_builder::Rule::new(coqui_builder::Expect::Equal("false".into())).refusing(),
    );
    assert!(matches!(
        Scope::default()
            .policy(Arc::new(strict))
            .check(&serde_json::to_vec(&near).expect("JSON")),
        Verdict::Forward(_)
    ));
}
