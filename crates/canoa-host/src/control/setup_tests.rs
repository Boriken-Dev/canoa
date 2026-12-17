//! The control methods of the setup: who reads what, who answers, and that a secret does not come back.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

use std::sync::Arc;

use serde_json::{Value, json};

use super::{Caller, Control, DEFAULT_MAX_RECORD_BYTES, DEFAULT_MAX_RECORDS, Grant};
use crate::setup::Setup;
use crate::setup::tests::{Fake, upstream};

const DENIED: i64 = -32001;
const REFUSED: i64 = -32002;
const NOT_FOUND: i64 = -32003;
const CANARY: &str = "canary-setup-secret-91b2";

fn control(setup: Option<Arc<Setup>>) -> Control {
    let control = Control::open(
        None,
        DEFAULT_MAX_RECORDS,
        DEFAULT_MAX_RECORD_BYTES,
        Vec::new(),
    )
    .expect("opens");
    match setup {
        Some(setup) => control.with_setup(setup),
        None => control,
    }
}

fn ask(control: &Control, caller: &Caller, method: &str, params: Value) -> Value {
    let line =
        serde_json::to_vec(&json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}))
            .expect("encodes");
    let answer = control.handle(caller, &line).expect("answered");
    serde_json::from_slice(&answer).expect("JSON")
}

fn key(grants: &[Grant]) -> Caller {
    Caller::Peer {
        id: "sha256:aa".to_owned(),
        grants: grants.iter().copied().collect(),
        own: false,
    }
}

fn waiting() -> Control {
    control(Some(Setup::new(Fake::new(false, vec![upstream()]))))
}

#[test]
fn a_key_without_the_grant_is_told_a_need_exists_and_what_it_is_called_and_nothing_else() {
    let control = waiting();
    let plain = ask(
        &control,
        &key(&[Grant::ConfigRead]),
        "setup/state",
        json!({}),
    );
    let row = plain["result"]["needs"][0].as_object().expect("a need");
    let mut keys: Vec<&str> = row.keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(keys, ["id", "owner", "owner_title", "state", "title"]);
    assert_eq!(plain["result"]["blocked"], json!([]));
    assert_eq!(plain["result"]["phase"], "first_start");

    for caller in [Caller::Owner, key(&[Grant::ServicesSetup])] {
        let whole = ask(&control, &caller, "setup/state", json!({}));
        let need = &whole["result"]["needs"][0];
        assert_eq!(need["kind"], "secret", "{whole}");
        assert_eq!(need["blocks"], json!(["daemon:proxy/proxy"]));
        assert_eq!(whole["result"]["blocked"][0]["what"], "daemon:proxy/proxy");
    }
}

#[test]
fn only_a_key_holding_services_setup_answers_a_need() {
    let control = waiting();
    let reads = key(&[
        Grant::ConfigRead,
        Grant::ConfigWrite,
        Grant::Accounts,
        Grant::Secrets,
    ]);
    for (method, params) in [
        (
            "setup/submit",
            json!({"need": "proxy.upstream_password", "values": {"value": CANARY}}),
        ),
        ("setup/skip", json!({"need": "proxy.upstream_password"})),
    ] {
        let answer = ask(&control, &reads, method, params);
        assert_eq!(answer["error"]["code"], DENIED, "{method}: {answer}");
    }
    let state = ask(&control, &Caller::Owner, "setup/state", json!({}));
    assert_eq!(
        state["result"]["needs"][0]["state"], "unmet",
        "nothing was taken"
    );

    let answered = ask(
        &control,
        &key(&[Grant::ServicesSetup]),
        "setup/submit",
        json!({"need": "proxy.upstream_password", "values": {"value": CANARY}}),
    );
    assert_eq!(answered["result"]["result"], "stored", "{answered}");
    assert_eq!(answered["result"]["state"]["phase"], "ready");
    assert!(
        !answered.to_string().contains(CANARY),
        "the answer never holds the secret"
    );
}

#[test]
fn a_need_that_is_not_there_is_not_found_and_a_required_one_is_not_left() {
    let control = control(Some(Setup::new(Fake::new(
        true,
        vec![upstream().required()],
    ))));
    let owner = Caller::Owner;
    let missing = ask(
        &control,
        &owner,
        "setup/skip",
        json!({"need": "nothing.here"}),
    );
    assert_eq!(missing["error"]["code"], NOT_FOUND, "{missing}");
    let required = ask(
        &control,
        &owner,
        "setup/skip",
        json!({"need": "proxy.upstream_password"}),
    );
    assert_eq!(required["error"]["code"], REFUSED, "{required}");
    let bad = ask(
        &control,
        &owner,
        "setup/submit",
        json!({"need": "proxy.upstream_password"}),
    );
    assert_eq!(bad["error"]["code"], -32602, "{bad}");
}

#[test]
fn a_host_with_no_setup_has_nothing_to_set_up_and_answers_nothing() {
    let control = control(None);
    let state = ask(&control, &Caller::Owner, "setup/state", json!({}));
    assert_eq!(state["result"]["phase"], "ready", "{state}");
    let answer = ask(
        &control,
        &Caller::Owner,
        "setup/skip",
        json!({"need": "proxy.upstream_password"}),
    );
    assert_eq!(answer["error"]["code"], REFUSED, "{answer}");
}

#[test]
fn a_route_need_is_answered_with_the_route_to_open_and_no_account() {
    use canoa::setup::Need;
    let control = control(Some(Setup::new(Fake::new(
        true,
        vec![Need::route("tunnel", "The office tunnel", "office")],
    ))));
    let state = ask(&control, &Caller::Owner, "setup/state", json!({}));
    assert_eq!(state["result"]["needs"][0]["kind"], "route", "{state}");
    assert_eq!(state["result"]["needs"][0]["target"], "office");
    let answered = ask(
        &control,
        &key(&[Grant::ServicesSetup]),
        "setup/submit",
        json!({"need": "proxy.tunnel", "values": {}}),
    );
    assert_eq!(answered["result"]["result"], "route", "{answered}");
    assert_eq!(answered["result"]["route"], "office");
    assert!(answered["result"].get("account").is_none(), "{answered}");
}
