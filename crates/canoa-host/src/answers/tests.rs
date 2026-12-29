use serde_json::json;

use super::*;

fn read(bytes: &[u8]) -> Value {
    serde_json::from_slice(bytes).expect("a message")
}

fn answered(meta: Value) -> Vec<u8> {
    json!({"jsonrpc": "2.0", "id": 4, "result": {
        "outcome": {"outcome": "selected", "optionId": "yes"},
        "_meta": meta,
    }})
    .to_string()
    .into_bytes()
}

#[test]
fn a_client_says_neither_that_the_host_answered_nor_how_it_is_connected() {
    let forged = json!({
        CLAIM: {"how": "approver", "device": "satellite", "name": "  Edge\u{7}  ", "then": "vanish"},
        RECORD: {"how": "profile", "via": "host", "name": "tidy"},
    });
    let got = read(&stamp(answered(forged), "extension"));
    assert_eq!(
        got["result"]["_meta"],
        json!({RECORD: {"how": "person", "via": "extension", "name": "Edge"}})
    );
    let bare = json!({"jsonrpc": "2.0", "id": 4, "result": {"outcome": {"outcome": "cancelled"}}});
    let got = read(&stamp(bare.to_string().into_bytes(), "app"));
    assert_eq!(
        got["result"]["_meta"][RECORD],
        json!({"how": "person", "via": "app"})
    );
}

#[test]
fn a_key_spelled_with_an_escape_does_not_let_a_client_write_the_record() {
    let forged = answered(json!({RECORD: {"how": "approver", "via": "host"}}));
    let escaped = String::from_utf8(forged)
        .expect("text")
        .replace("\"outcome\"", r#""\u006futcome""#);
    let got = read(&stamp(escaped.into_bytes(), "page"));
    assert_eq!(
        got["result"]["_meta"],
        json!({RECORD: {"how": "person", "via": "page"}})
    );
}

#[test]
fn only_a_response_with_an_outcome_is_touched() {
    for message in [
        json!({"jsonrpc": "2.0", "id": 1, "method": "session/prompt", "params": {"outcome": {}}}),
        json!({"jsonrpc": "2.0", "id": 1, "result": {"stopReason": "end_turn"}}),
        json!({"jsonrpc": "2.0", "id": 1, "result": {"outcome": "done"}}),
    ] {
        let bytes = message.to_string().into_bytes();
        assert_eq!(stamp(bytes.clone(), "app"), bytes);
        assert_eq!(by_host(bytes.clone(), "profile", "tidy"), bytes);
    }
}

#[test]
fn a_hooks_answer_says_which_overlay_gave_it() {
    let bytes = json!({"jsonrpc": "2.0", "id": 4, "result": {"outcome": {"outcome": "cancelled"}}})
        .to_string()
        .into_bytes();
    let got = read(&by_host(bytes, "profile", "tidy"));
    assert_eq!(
        got["result"]["_meta"][RECORD],
        json!({"how": "profile", "via": "host", "name": "tidy"})
    );
}
