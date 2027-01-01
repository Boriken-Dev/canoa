//! `notify/*`: the grant that guards them, the catalog of events, the test notice and the link's own subscription.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

use std::sync::Arc;

use serde_json::{Value, json};

use super::notify::Link;
use super::{Caller, Control, DEFAULT_MAX_RECORD_BYTES, DEFAULT_MAX_RECORDS, Grant};
use crate::config::NotificationsConfig;
use crate::notify::{Directory, Hub};

const DENIED: i64 = -32001;
const REFUSED: i64 = -32002;
const NOT_FOUND: i64 = -32003;

fn hub() -> Arc<Hub> {
    Hub::fixed(Directory::from_registries(
        NotificationsConfig::default(),
        Vec::new(),
        None,
    ))
}

fn control(hub: Option<Arc<Hub>>) -> Control {
    let control = Control::open(
        None,
        DEFAULT_MAX_RECORDS,
        DEFAULT_MAX_RECORD_BYTES,
        Vec::new(),
    )
    .expect("opens");
    match hub {
        Some(hub) => control.with_notices(hub),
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
fn only_a_caller_holding_notify_reaches_the_methods_and_the_owner_does() {
    let control = control(Some(hub()));
    for method in [
        "notify/notifiers",
        "notify/events",
        "notify/test",
        "notify/keep",
    ] {
        let answer = ask(
            &control,
            &key(&[Grant::ConfigRead]),
            method,
            json!({"name": "desktop"}),
        );
        assert_eq!(answer["error"]["code"], DENIED, "{method}: {answer}");
    }
    let answer = ask(&control, &key(&[Grant::Notify]), "notify/events", json!({}));
    assert!(answer["error"].is_null(), "{answer}");
    let answer = ask(&control, &Caller::Owner, "notify/events", json!({}));
    assert!(answer["error"].is_null(), "{answer}");
    assert_eq!(Grant::named("notify"), Some(Grant::Notify));
}

#[test]
fn the_link_methods_need_a_link_when_asked_as_plain_requests() {
    let control = control(Some(hub()));
    for method in ["notify/subscribe", "notify/attended"] {
        let answer = ask(&control, &Caller::Owner, method, json!({}));
        assert_eq!(answer["error"]["code"], REFUSED, "{method}: {answer}");
    }
}

#[test]
fn the_catalog_lists_each_event_with_where_it_goes_and_the_host_events_start_off() {
    let control = control(Some(hub()));
    let answer = ask(&control, &Caller::Owner, "notify/events", json!({}));
    let events = answer["result"]["events"].as_array().expect("a list");
    let ids: Vec<&str> = events
        .iter()
        .filter_map(|each| each["id"].as_str())
        .collect();
    assert_eq!(
        ids,
        [
            "permission",
            "question",
            "ask",
            "finished",
            "failed",
            "usage_warn",
            "usage_stop",
            "update_failed",
            "host_restarted",
            "host_updated",
            "setup_changed"
        ]
    );
    let row = |id: &str| events.iter().find(|each| each["id"] == id).expect("a row");
    assert_eq!(row("permission")["notifiers"], json!(["desktop"]));
    assert_eq!(row("setup_changed")["notifiers"], json!(["desktop"]));
    assert_eq!(row("host_restarted")["notifiers"], json!([]));
    assert_eq!(row("host_updated")["set"], false);
}

#[test]
fn desktop_is_listed_first_with_no_removal_and_a_test_says_why_nobody_was_told() {
    let hub = hub();
    let control = control(Some(Arc::clone(&hub)));
    let answer = ask(&control, &Caller::Owner, "notify/notifiers", json!({}));
    let notifiers = answer["result"]["notifiers"].as_array().expect("a list");
    assert_eq!(notifiers[0]["name"], "desktop");
    assert_eq!(notifiers[0]["removable"], false);
    assert_eq!(notifiers[0]["state"], "no window is open");
    let answer = ask(
        &control,
        &Caller::Owner,
        "notify/test",
        json!({"name": "desktop"}),
    );
    assert_eq!(answer["result"]["ok"], false, "{answer}");
    assert!(
        answer["result"]["why"]
            .as_str()
            .is_some_and(|why| why.contains("no window"))
    );
    let window = hub.subscribe("en");
    let answer = ask(
        &control,
        &Caller::Owner,
        "notify/test",
        json!({"name": "desktop"}),
    );
    assert_eq!(answer["result"]["ok"], true, "{answer}");
    let lines = window.take();
    assert_eq!(lines.len(), 1);
    let line: Value = serde_json::from_slice(&lines[0]).expect("JSON");
    assert_eq!(line["params"]["body"], "Test");
    let answer = ask(
        &control,
        &Caller::Owner,
        "notify/test",
        json!({"name": "ghost"}),
    );
    assert_eq!(answer["error"]["code"], NOT_FOUND, "{answer}");
}

#[test]
fn only_a_window_whose_key_may_read_services_is_marked_to_be_told_what_a_service_moved() {
    let hub = hub();
    let control = control(Some(Arc::clone(&hub)));
    for (grants, told) in [
        (&[Grant::Notify][..], false),
        (&[Grant::Notify, Grant::ServicesSetup][..], true),
    ] {
        let link = Link::new(Some(Arc::clone(&hub)));
        let line = serde_json::to_vec(
            &json!({"jsonrpc": "2.0", "id": 1, "method": "notify/subscribe", "params": {}}),
        )
        .expect("encodes");
        let answer: Value =
            serde_json::from_slice(&control.notify_link(&key(grants), &link, &line)).expect("JSON");
        assert!(answer["result"].is_object(), "{answer}");
        hub.push_to_service("asks/changed", b"{\"method\":\"asks/changed\"}");
        assert_eq!(link.pending().len() == 1, told, "{grants:?}");
    }
}

#[test]
fn asks_watch_sends_only_asks_changed_and_needs_neither_notify_nor_services_setup() {
    let hub = hub();
    let control = control(Some(Arc::clone(&hub)));

    // A key with neither asks nor services.setup is refused asks/watch.
    let link = Link::new(Some(Arc::clone(&hub)));
    let watch = serde_json::to_vec(
        &json!({"jsonrpc": "2.0", "id": 1, "method": "asks/watch", "params": {}}),
    )
    .expect("encodes");
    let refused: Value =
        serde_json::from_slice(&control.asks_watch(&key(&[Grant::Notify]), &link, &watch))
            .expect("JSON");
    assert_eq!(refused["error"]["code"], DENIED, "{refused}");

    // A key with ONLY Grant::Asks subscribes through asks/watch, gets asks/changed, and gets no desktop notices or other service pushes.
    let asks_link = Link::new(Some(Arc::clone(&hub)));
    let ok: Value =
        serde_json::from_slice(&control.asks_watch(&key(&[Grant::Asks]), &asks_link, &watch))
            .expect("JSON");
    assert!(ok["result"].is_object(), "{ok}");
    assert!(
        !hub.has_window(),
        "an asks-only watcher does not count as a desktop window"
    );
    // notify/subscribe is still refused to an asks-only key.
    let sub = serde_json::to_vec(
        &json!({"jsonrpc": "2.0", "id": 2, "method": "notify/subscribe", "params": {}}),
    )
    .expect("encodes");
    let refused_sub: Value =
        serde_json::from_slice(&control.notify_link(&key(&[Grant::Asks]), &asks_link, &sub))
            .expect("JSON");
    assert_eq!(refused_sub["error"]["code"], DENIED, "{refused_sub}");

    hub.push_to_windows(b"{\"method\":\"setup/changed\"}");
    hub.push_to_service("mail/changed", b"{\"method\":\"mail/changed\"}");
    hub.push_to_service("asks/changed", b"{\"method\":\"asks/changed\"}");
    let pending = asks_link.pending();
    assert_eq!(
        pending.len(),
        1,
        "only asks/changed reached the asks watcher"
    );
    assert_eq!(pending[0], b"{\"method\":\"asks/changed\"}");

    // A key holding services.setup also passes asks/watch.
    let setup_link = Link::new(Some(Arc::clone(&hub)));
    let ok: Value = serde_json::from_slice(&control.asks_watch(
        &key(&[Grant::ServicesSetup]),
        &setup_link,
        &watch,
    ))
    .expect("JSON");
    assert!(ok["result"].is_object(), "{ok}");
    hub.push_to_service("asks/changed", b"{\"method\":\"asks/changed\"}");
    assert_eq!(setup_link.pending().len(), 1);
}

#[test]
fn a_host_that_tells_nobody_refuses_the_methods_in_words() {
    let control = control(None);
    let answer = ask(&control, &Caller::Owner, "notify/events", json!({}));
    assert_eq!(answer["error"]["code"], REFUSED, "{answer}");
}

#[test]
fn a_link_subscribes_once_reports_what_the_person_looks_at_and_ends_with_the_link() {
    let hub = hub();
    let link = Link::new(Some(Arc::clone(&hub)));
    let early = link.call("notify/attended", &json!({"session": "s1"}));
    assert!(early.is_err(), "ask for notices first");
    link.call("notify/subscribe", &json!({"language": "es"}))
        .expect("subscribed");
    link.call("notify/subscribe", &json!({"language": "es"}))
        .expect("again");
    assert!(hub.has_window());
    link.call("notify/attended", &json!({"session": "s1"}))
        .expect("attended");
    let done = hub.fire(
        "finished",
        crate::notify::Occurrence {
            session: Some(canoa::notifier::SessionRef::new("s1")),
            ..crate::notify::Occurrence::default()
        },
    );
    assert!(done.is_none(), "the person is looking at s1");
    link.call("notify/attended", &json!({"session": null}))
        .expect("looked away");
    let sent = hub
        .fire(
            "finished",
            crate::notify::Occurrence {
                session: Some(canoa::notifier::SessionRef::new("s1")),
                ..crate::notify::Occurrence::default()
            },
        )
        .expect("told")
        .join()
        .expect("ends");
    assert_eq!(sent[0].outcome, Ok(()));
    let lines = link.pending();
    assert_eq!(lines.len(), 1);
    let line: Value = serde_json::from_slice(&lines[0]).expect("JSON");
    assert_eq!(line["params"]["body"], "El agente terminó su turno");
    drop(link);
    assert!(!hub.has_window());
}

mod vault {
    //! A notifier whose entry has a sensitive `token`, which the host keeps as a secret.
    use canoa::notifier::{Delivery, Notifier, NotifierInfo, SendRequest};
    use canoa::reach::HostReach;
    use coqui_acp_api::guatiao::library::ProviderError;
    use coqui_acp_api::guatiao::{FromValue, Provider, Schema, Secret, ToValue};
    use guatiao_intake::Form;

    #[derive(ToValue, FromValue, Schema, Form)]
    #[map(crate = ::coqui_acp_api::guatiao)]
    #[allow(dead_code, reason = "only its description is read")]
    struct VaultSettings {
        #[schema(title = "Topic")]
        topic: String,
        #[schema(title = "Token")]
        #[form(widget = "password")]
        token: Option<Secret<String>>,
    }

    #[derive(Default, Provider)]
    #[provider(Notifier, id = "vault_notifier", crate = ::coqui_acp_api::guatiao)]
    struct Vault;

    impl Notifier for Vault {
        fn describe(&self) -> Result<NotifierInfo, ProviderError> {
            NotifierInfo::new("vault", "Vault").taking::<VaultSettings>()
        }

        fn send(&self, request: SendRequest, _: &dyn HostReach) -> Result<Delivery, ProviderError> {
            Ok(Delivery::new(request.notice.id))
        }
    }

    coqui_acp_api::guatiao::local_providers!(
        id = "vault-standin",
        version = "1.0.0",
        providers = [Vault]
    );
}

const PLACEHOLDER: &str = canoa::settings_section::SECRET_PLACEHOLDER;

fn vault_hub() -> Arc<Hub> {
    vault_at("alerts", None)
}

fn vault_at(topic: &str, keeping: Option<crate::notify::directory::Keeping>) -> Arc<Hub> {
    let mut registry =
        coqui_acp_api::guatiao::library::Registry::new("canoa", env!("CARGO_PKG_VERSION"));
    registry
        .register_local("vault-standin", vault::library)
        .expect("registers");
    let mut config = NotificationsConfig::default();
    let mut settings = serde_json::Map::new();
    settings.insert("topic".to_owned(), json!(topic));
    config.notifiers.insert(
        "phone".to_owned(),
        crate::config::NotifierConfig {
            provider: "vault".to_owned(),
            origin: None,
            settings: crate::config::Settings::literal(settings),
        },
    );
    Hub::fixed(Directory::from_registries(
        config,
        vec![("standins".to_owned(), registry)],
        keeping,
    ))
}

fn sealed(tmp: &std::path::Path) -> crate::config::Config {
    crate::config::Config::from_str_in("[secrets]\naccounts = \"file\"\n", tmp)
        .expect("a configuration")
}

fn scratch(name: &str) -> std::path::PathBuf {
    let dir = crate::test_isolation::temp_dir()
        .join(format!("canoa-notify-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("directory");
    dir
}

fn phone(hub: &Arc<Hub>, keeper: &super::settings_sections::Keeper<'_>) -> Value {
    let answer = super::notify::notifiers(Some(hub), None, Some(keeper)).expect("listed");
    answer["notifiers"]
        .as_array()
        .expect("a list")
        .iter()
        .find(|row| row["name"] == "phone")
        .expect("the phone")
        .clone()
}

fn kept(keeper: &super::settings_sections::Keeper<'_>) -> Option<String> {
    keeper
        .get_named("notifiers/phone/token")
        .expect("asked")
        .map(|text| text.to_string())
}

#[test]
fn a_notifier_answers_its_kept_token_as_the_placeholder_and_never_its_value() {
    let tmp = scratch("answer");
    let config = sealed(&tmp);
    let keeper = super::settings_sections::Keeper::new(&config, Some(&tmp));
    let hub = vault_hub();
    let before = phone(&hub, &keeper);
    assert_eq!(before["settings"], json!({"topic": "alerts"}));
    keeper
        .put_named("notifiers/phone/token", "s3cret")
        .expect("kept");
    let row = phone(&hub, &keeper);
    assert_eq!(
        row["settings"],
        json!({"topic": "alerts", "token": PLACEHOLDER})
    );
    assert!(row.get("secrets_set").is_none(), "{row}");
    let answer = super::notify::notifiers(Some(&hub), None, Some(&keeper)).expect("listed");
    assert!(!answer.to_string().contains("s3cret"), "{answer}");
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn keeping_the_placeholder_leaves_the_token_kept() {
    let tmp = scratch("placeholder");
    let config = sealed(&tmp);
    let keeper = super::settings_sections::Keeper::new(&config, Some(&tmp));
    let hub = vault_hub();
    keeper
        .put_named("notifiers/phone/token", "s3cret")
        .expect("kept");
    let saved = super::notify::keep(
        Some(&hub),
        &keeper,
        &json!({"name": "phone", "values": {"token": PLACEHOLDER}}),
    )
    .expect("saved");
    assert_eq!(saved["saved"], true);
    assert_eq!(kept(&keeper).as_deref(), Some("s3cret"));
    super::notify::keep(
        Some(&hub),
        &keeper,
        &json!({"name": "phone", "values": {"token": "fresh"}}),
    )
    .expect("saved");
    assert_eq!(kept(&keeper).as_deref(), Some("fresh"));
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn a_member_left_out_is_forgotten() {
    let tmp = scratch("forget");
    let config = sealed(&tmp);
    let keeper = super::settings_sections::Keeper::new(&config, Some(&tmp));
    let hub = vault_hub();
    keeper
        .put_named("notifiers/phone/token", "s3cret")
        .expect("kept");
    super::notify::keep(Some(&hub), &keeper, &json!({"name": "phone", "values": {}}))
        .expect("saved");
    assert_eq!(kept(&keeper), None);
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn a_placeholder_with_nothing_kept_is_refused_and_nothing_is_written() {
    let tmp = scratch("unpaired");
    let config = sealed(&tmp);
    let keeper = super::settings_sections::Keeper::new(&config, Some(&tmp));
    let hub = vault_hub();
    let refused = super::notify::keep(
        Some(&hub),
        &keeper,
        &json!({"name": "phone", "values": {"token": PLACEHOLDER}}),
    )
    .expect_err("refused");
    assert_eq!(i64::from(refused.0), -32602, "{refused:?}");
    assert_eq!(kept(&keeper), None);
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn kept_destination_for_a_notifier() {
    let tmp = scratch("destination");
    let config = sealed(&tmp);
    let keeper = super::settings_sections::Keeper::new(&config, Some(&tmp));
    let hub = vault_at("https://one.example.test", None);
    super::notify::keep(
        Some(&hub),
        &keeper,
        &json!({"name":"phone","values":{"token":"sample"}}),
    )
    .expect("saved");
    let keeping = crate::notify::keeping(&Arc::new(config.clone()), Some(tmp.clone()));
    let caller = key(&[Grant::ConfigWrite]);
    let current = vault_at("https://one.example.test", keeping.clone());
    let directory = current.directory().expect("directory");
    assert!(directory.resolve("phone").is_ok());
    super::notify::before_change(
        &directory,
        &keeper,
        caller.keep_rule(),
        &json!({"section":"notifications", "value":{"notifiers":{"phone":{"provider":"vault","topic":"https://two.example.test"}}}}),
    )
    .expect("the notifier reports the change on use");
    let other = vault_at("https://two.example.test", keeping);
    let directory = other.directory().expect("directory");
    assert!(
        directory
            .resolve("phone")
            .is_err_and(|why| why.contains("token"))
    );
}

#[test]
fn saved_form_keeps_the_previous_pair_when_a_receipt_cannot_be_written() {
    let tmp = scratch("pair");
    let config = sealed(&tmp);
    let keeper = super::settings_sections::Keeper::new(&config, Some(&tmp));
    let mut keeper = keeper;
    keeper.put_named("phone", "first").expect("saved");
    keeper.refuse_pairs = true;
    let target = canoa::destination::Destination::new();
    keeper
        .put_for("phone", "second", &target)
        .expect_err("store is full");
    assert_eq!(
        keeper
            .get_named("phone")
            .expect("read")
            .as_deref()
            .map(String::as_str),
        Some("first")
    );
    let elsewhere =
        canoa::destination::Destination::from([("provider".to_owned(), "x".to_owned())]);
    assert!(
        keeper.moved("phone", &elsewhere).expect("read").is_none(),
        "the earlier secret was given no destination by the failed write"
    );
}

fn phone_save(typed: bool, by_path: bool) {
    let home = super::speech_lend_tests::home(
        if typed { "fresh-phone" } else { "same-phone" },
        &[],
        None,
        "[notifications.notifiers.phone]\nprovider = \"vault\"\nsettings = { topic = \"https://one.example.test\" }\n",
    );
    let config = sealed(&home.root);
    let keeping = crate::notify::keeping(&Arc::new(config.clone()), Some(home.root.clone()));
    let path = home.cfg.clone();
    let hub = Hub::new(
        Box::new(move || {
            let text = std::fs::read_to_string(&path).expect("file");
            let config = crate::config::Config::from_str_in(&text, path.parent().expect("home"))
                .expect("config");
            let topic = config.notifications.notifiers["phone"]
                .settings
                .text("topic")
                .expect("topic");
            vault_at(topic, keeping.clone()).directory()
        }),
        None,
    );
    let host = super::speech_lend_tests::say_control(&home).with_notices(hub);
    let save = |token: &str| {
        ask(
            &host,
            &Caller::Owner,
            "notify/keep",
            json!({"name":"phone","values":{"token":token}}),
        )
    };
    let first = save("first");
    assert_eq!(first["result"]["saved"], true, "{first}");
    let entry = json!({"provider":"vault","settings":{"topic":"https://two.example.test"}});
    let (method, params) = if by_path {
        // As the application saves it.
        (
            "config/change",
            json!({"ops":[{"path":["notifications","notifiers","phone"],"value":entry}]}),
        )
    } else {
        (
            "config/set",
            json!({"section":"notifications","value":{"notifiers":{"phone":entry}}}),
        )
    };
    let changed = ask(&host, &Caller::Owner, method, params);
    assert!(changed["error"].is_null(), "{changed}");
    let answer = save(if typed { "fresh" } else { PLACEHOLDER });
    let keeper = super::settings_sections::Keeper::new(&config, Some(&home.root));
    if typed {
        assert_eq!(answer["result"]["saved"], true, "{answer}");
        assert_eq!(kept(&keeper).as_deref(), Some("fresh"));
        let tested = ask(
            &host,
            &Caller::Owner,
            "notify/test",
            json!({"name":"phone"}),
        );
        assert_eq!(tested["result"]["ok"], true, "{tested}");
    } else {
        assert_eq!(answer["error"]["data"]["setting"], "topic", "{answer}");
        assert_eq!(kept(&keeper).as_deref(), Some("first"));
        let listed = ask(&host, &Caller::Owner, "notify/notifiers", json!({}));
        assert!(
            listed["result"]["notifiers"]
                .as_array()
                .expect("rows")
                .iter()
                .any(|row| row["name"] == "phone"
                    && row["state"] == "Enter token again because topic changed."),
            "{listed}"
        );
    }
}

#[test]
fn saved_form_accepts_a_new_token_after_the_address_is_saved() {
    phone_save(true, false);
    phone_save(true, true);
}

#[test]
fn saved_form_asks_for_the_token_at_the_new_address() {
    phone_save(false, false);
    phone_save(false, true);
}
