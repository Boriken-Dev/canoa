//! The control methods of a service's namespace: the grant that guards them, and what a host with no such service says.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

use std::sync::Arc;

use serde_json::{Value, json};

use super::{Caller, Control, DEFAULT_MAX_RECORD_BYTES, DEFAULT_MAX_RECORDS, Grant};
use crate::services::Services;
use crate::services::standin::{TestHost, mail_over};

const DENIED: i64 = -32001;
const NO_METHOD: i64 = -32601;

fn control(services: Option<Services>) -> Control {
    let control = Control::open(
        None,
        DEFAULT_MAX_RECORDS,
        DEFAULT_MAX_RECORD_BYTES,
        Vec::new(),
    )
    .expect("opens");
    match services {
        Some(services) => control.with_services(Arc::new(services)),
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

#[test]
fn only_a_key_holding_services_setup_reaches_a_services_methods() {
    let control = control(Some(mail_over(&[])));
    let reads = key(&[
        Grant::Services,
        Grant::Accounts,
        Grant::Hosting,
        Grant::ConfigWrite,
    ]);
    let setup = key(&[Grant::ServicesSetup]);
    for (method, params) in [
        ("mail/accounts", json!({})),
        ("mail/add", json!({"name": "work", "backend": "outlook"})),
        ("mail/test", json!({"name": "work"})),
        ("mail/remove", json!({"name": "work"})),
    ] {
        let answer = ask(&control, &reads, method, params.clone());
        assert_eq!(answer["error"]["code"], DENIED, "{method}: {answer}");
        let answer = ask(&control, &setup, method, params);
        assert_ne!(answer["error"]["code"], DENIED, "{method}: {answer}");
    }
    assert_eq!(
        Grant::named("services.setup"),
        Some(Grant::ServicesSetup),
        "canoa.cfg can name it"
    );
    let answer = ask(&control, &setup, "mail/accounts", json!({}));
    assert_eq!(answer["result"]["accounts"], json!([]), "{answer}");
    let unknown = ask(&control, &setup, "mail/nothing", json!({}));
    assert_eq!(
        unknown["error"]["code"], -32003,
        "the service says what it has not: {unknown}"
    );
}

#[test]
fn a_host_without_the_service_has_no_such_method_whoever_asks() {
    let none = control(None);
    let bare = control(Some(Services::new(TestHost::without_libraries())));
    for control in [&none, &bare] {
        for caller in [Caller::Owner, key(&[Grant::ServicesSetup])] {
            let answer = ask(control, &caller, "mail/accounts", json!({}));
            assert_eq!(answer["error"]["code"], NO_METHOD, "{answer}");
        }
    }
    assert!(
        Services::new(TestHost::without_libraries())
            .extras()
            .is_empty()
    );
    assert!(!Services::new(TestHost::without_libraries()).offered_any());
}

#[test]
fn a_service_answers_in_the_language_a_call_names_and_keeps_the_values_it_names() {
    let control = control(Some(mail_over(&[])));
    let setup = key(&[Grant::ServicesSetup]);
    let refusal = |params: Value| {
        let answer = ask(&control, &setup, "mail/test", params);
        answer["error"]["message"]
            .as_str()
            .expect("refused")
            .to_owned()
    };
    assert_eq!(
        refusal(json!({"name": "work"})),
        "no mail account is called work"
    );
    assert_eq!(
        refusal(json!({"name": "work", "language": "es-PR"})),
        "no hay ninguna cuenta de correo llamada work"
    );
    assert_eq!(
        refusal(json!({"name": "work", "language": "xx"})),
        "no mail account is called work",
        "a language nobody wrote is English"
    );
    // What the host words itself, which the service does not know: the namespace is carried, the method is not its own.
    let unknown = ask(&control, &setup, "mail/nothing", json!({"language": "es"}));
    assert_eq!(unknown["error"]["code"], -32003, "{unknown}");
}

#[test]
fn a_service_a_library_brings_later_answers_its_namespace_and_is_given_to_connections_opened_after_it()
 {
    let generations = crate::generation::Generations::over(Vec::new());
    let services = Services::following(
        TestHost::over("", &[]),
        Arc::clone(&generations),
        crate::host_db::HostDb::open(None).expect("a database"),
    );
    assert!(!services.has_namespace("mail/accounts"));
    assert!(services.extras().is_empty());
    let held = services.extras();

    assert_eq!(
        generations.replace(crate::control::providers::registries_of(None)),
        2
    );
    assert!(
        services.has_namespace("mail/accounts"),
        "a namespace a library added is routable once it is published"
    );
    assert!(
        !services.extras().is_empty(),
        "a connection opened after it is offered the service's server"
    );
    assert!(
        held.is_empty(),
        "what a connection was given before it stays as it was"
    );
    let control = control(Some(services));
    let answered = ask(
        &control,
        &key(&[Grant::ServicesSetup]),
        "mail/accounts",
        json!({}),
    );
    assert!(
        answered["error"]["code"] != NO_METHOD,
        "the control method is the service's: {answered}"
    );
}

#[test]
fn a_key_holding_only_asks_reaches_asks_and_is_refused_other_services_setup_and_notify() {
    let dir =
        crate::test_isolation::temp_dir().join(format!("canoa-asks-grant-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("home");
    let config = crate::config::Config::from_str_in("", &dir).expect("config");
    let host = Arc::new(crate::services::HostServices::new(
        &config,
        None,
        Some(dir.clone()),
    ));
    let db = crate::host_db::HostDb::open(None).expect("db");
    let services = Services::new_in(host, db);
    let hub = crate::notify::Hub::fixed(crate::notify::Directory::from_registries(
        crate::config::NotificationsConfig::default(),
        Vec::new(),
        None,
    ));
    let control = control(Some(services)).with_notices(hub);

    assert_eq!(Grant::named("asks"), Some(Grant::Asks));
    assert!(
        !crate::config::NativeConfig::default_control().contains(&Grant::Asks),
        "asks is off by default for a browser's key"
    );

    let asks_only = key(&[Grant::Asks]);
    let listed = ask(&control, &asks_only, "asks/list", json!({}));
    assert!(listed["error"].is_null(), "asks/list allowed: {listed}");
    assert_eq!(listed["result"]["total"], 0);

    // Every other service, setup write, section input and every notify/* method is refused.
    for (method, params) in [
        ("mail/accounts", json!({})),
        ("memory/list", json!({})),
        ("setup/submit", json!({"need": "x", "values": {}})),
        ("setup/skip", json!({"need": "x"})),
        (
            "settings/section_input",
            json!({"id": "mail", "name": "a", "input": "x", "value": "y"}),
        ),
        ("notify/notifiers", json!({})),
        ("notify/events", json!({})),
        ("notify/test", json!({"name": "desktop"})),
        ("notify/keep", json!({"name": "desktop"})),
        ("notify/subscribe", json!({})),
        ("notify/attended", json!({})),
    ] {
        let answer = ask(&control, &asks_only, method, params);
        assert_eq!(
            answer["error"]["code"], DENIED,
            "asks-only key must be refused {method}: {answer}"
        );
    }

    // A key holding services.setup today keeps working for asks/* too.
    let setup = key(&[Grant::ServicesSetup]);
    let listed = ask(&control, &setup, "asks/list", json!({}));
    assert!(
        listed["error"].is_null(),
        "services.setup still reads asks: {listed}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}
