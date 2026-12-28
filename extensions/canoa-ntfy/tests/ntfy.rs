//! The `ntfy` notifier against a ntfy-style server on loopback: a notice is posted with the right fields, an approval's buttons are
//! the phone's way back, and only an answer that carries the notice's nonce is taken.
#![cfg(feature = "standin")]
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

use std::time::{Duration, Instant};

use canoa::notifier::{
    Action, Notice, Notifier, NotifierError, ReplyRequest, ReplyTo, SendRequest, Urgency,
    WithdrawRequest,
};
use canoa_ntfy::Ntfy;
use canoa_ntfy::standin::Standin;
use serde_json::{Value, json};

const NONCE: &str = "0123456789abcdef0123456789abcdef";

fn settings(server: &Standin) -> String {
    json!({"server": server.url(), "topic": "boat"}).to_string()
}

fn notice() -> Notice {
    let mut notice = Notice::new(
        "n1",
        "finished",
        "Fix the build",
        "Claude finished its turn",
        100,
    );
    notice.urgency = Urgency::High;
    notice
}

fn approval() -> Notice {
    let mut notice = notice();
    notice.event = "permission".to_owned();
    notice.actions = vec![
        Action::new("allow", "Allow"),
        Action::new("reject", "Refuse"),
    ];
    notice.reply = Some(ReplyTo::new(NONCE));
    notice
}

fn error_of<T>(result: Result<T, coqui_acp_api::guatiao::library::ProviderError>) -> NotifierError {
    match result {
        Ok(_) => panic!("an error was expected"),
        Err(error) => NotifierError::from(error),
    }
}

#[test]
fn a_notice_is_posted_to_the_topic_with_its_words_and_priority() {
    let server = Standin::requiring("tk_secret");
    let mut with = json!({"server": server.url(), "topic": "boat", "token": "tk_secret"});
    let delivery = Ntfy
        .send(
            SendRequest::new(with.to_string(), notice()),
            &canoa::reach::NoReach,
        )
        .expect("sent");
    assert!(!delivery.replies);
    let [published] = server.published().try_into().expect("one notice");
    assert_eq!(published.topic, "boat");
    assert_eq!(published.body["title"], "Fix the build");
    assert_eq!(published.body["message"], "Claude finished its turn");
    assert_eq!(published.body["priority"], 4);
    assert!(published.body.get("actions").is_none());
    assert_eq!(published.authorization.as_deref(), Some("Bearer tk_secret"));
    let id: Value = serde_json::from_str(&delivery.id).expect("the delivery names the notice");
    assert_eq!(id["id"], "msg1");

    with["token"] = json!("tk_wrong");
    let refused = error_of(Ntfy.send(
        SendRequest::new(with.to_string(), notice()),
        &canoa::reach::NoReach,
    ));
    assert!(matches!(refused, NotifierError::Auth(_)), "{refused:?}");
    assert!(!refused.to_string().contains("tk_"));
    assert_eq!(server.published().len(), 1);
}

#[test]
fn a_notice_about_something_on_the_web_page_opens_it_there_and_has_no_button() {
    let server = Standin::start();
    let mut about = notice();
    about.event = "ask".to_owned();
    about.body = "Claude left 3 things for you".to_owned();
    about.open = Some("ask=a12".to_owned());
    for (page, link) in [
        ("https://canoa.example", "https://canoa.example/?ask=a12"),
        (
            "http://10.0.0.5:7000/u/ana/",
            "http://10.0.0.5:7000/u/ana/?ask=a12",
        ),
        (
            "https://canoa.example/?view=full",
            "https://canoa.example/?view=full&ask=a12",
        ),
    ] {
        let with = json!({"server": server.url(), "topic": "boat", "page": page});
        Ntfy.send(
            SendRequest::new(with.to_string(), about.clone()),
            &canoa::reach::NoReach,
        )
        .expect("sent");
        let published = server.published().pop().expect("a notice");
        assert_eq!(published.body["click"], link);
        assert!(
            published.body.get("actions").is_none(),
            "{}",
            published.body
        );
    }
    // No page set up, or nothing on it to bring up: the notice has nothing to open.
    for (with, notice) in [
        (
            json!({"server": server.url(), "topic": "boat"}),
            about.clone(),
        ),
        (
            json!({"server": server.url(), "topic": "boat", "page": "https://canoa.example"}),
            notice(),
        ),
    ] {
        Ntfy.send(
            SendRequest::new(with.to_string(), notice),
            &canoa::reach::NoReach,
        )
        .expect("sent");
        let published = server.published().pop().expect("a notice");
        assert!(published.body.get("click").is_none(), "{}", published.body);
    }
}

#[test]
fn redact_sends_the_brand_and_the_event_and_nothing_of_the_session() {
    let server = Standin::start();
    let with = json!({"server": server.url(), "topic": "boat", "redact": true});
    Ntfy.send(
        SendRequest::new(with.to_string(), notice()),
        &canoa::reach::NoReach,
    )
    .expect("sent");
    let [published] = server.published().try_into().expect("one notice");
    assert_eq!(published.body["title"], canoa::brand::NAME);
    assert_eq!(published.body["message"], "finished");
}

#[test]
fn settings_that_do_not_fit_are_refused_before_anything_is_sent() {
    let server = Standin::start();
    for (settings, word) in [
        (json!({"server": server.url()}), "topic"),
        (json!({"server": server.url(), "topic": "a b"}), "topic"),
        (json!({"server": "ftp://x", "topic": "boat"}), "server"),
        (
            json!({"server": "http://u:p@host", "topic": "boat"}),
            "server",
        ),
        (
            json!({"server": server.url(), "topic": "boat", "page": "file:///x"}),
            "page",
        ),
        (
            json!({"server": server.url(), "topic": "boat", "page": "https://u:p@canoa.example"}),
            "page",
        ),
        (
            json!({"server": server.url(), "topic": "boat", "timeout_seconds": 0}),
            "timeout",
        ),
        (
            json!({"server": server.url(), "topic": "boat", "token": "a b"}),
            "token",
        ),
        (json!({"server": server.url(), "topic": 5}), "topic"),
        (
            json!({"server": server.url(), "topic": "boat", "redact": "yes"}),
            "redact",
        ),
        (
            json!({"server": server.url(), "topic": "boat", "timeout_seconds": "ten"}),
            "timeout_seconds",
        ),
    ] {
        let error = error_of(Ntfy.send(
            SendRequest::new(settings.to_string(), notice()),
            &canoa::reach::NoReach,
        ));
        assert!(
            matches!(&error, NotifierError::Bad(why) if why.contains(word)),
            "{settings}: {error:?}"
        );
    }
    assert!(server.published().is_empty());
    let long = json!({"server": server.url(), "topic": "t".repeat(40)}).to_string();
    let error = error_of(Ntfy.send(SendRequest::new(long, approval()), &canoa::reach::NoReach));
    assert!(
        matches!(&error, NotifierError::Bad(why) if why.contains("too long")),
        "{error:?}"
    );
}

#[test]
fn a_server_that_refuses_or_is_gone_is_told_apart() {
    let server = Standin::start();
    server.refuse(429);
    let error = error_of(Ntfy.send(
        SendRequest::new(settings(&server), notice()),
        &canoa::reach::NoReach,
    ));
    assert!(
        matches!(&error, NotifierError::Rejected(why) if why.contains("429")),
        "{error:?}"
    );
    let address = server.url();
    drop(server);
    let gone = json!({"server": address, "topic": "boat", "timeout_seconds": 2}).to_string();
    let error = error_of(Ntfy.send(SendRequest::new(gone, notice()), &canoa::reach::NoReach));
    assert!(matches!(error, NotifierError::Unavailable(_)), "{error:?}");
}

#[test]
fn an_approval_carries_two_buttons_and_the_answer_comes_back_by_its_nonce() {
    let server = Standin::start();
    let delivery = Ntfy
        .send(
            SendRequest::new(settings(&server), approval()),
            &canoa::reach::NoReach,
        )
        .expect("sent");
    assert!(delivery.replies);
    let [published] = server.published().try_into().expect("one notice");
    let actions = published.body["actions"].as_array().expect("actions");
    assert_eq!(actions.len(), 2);
    let topic = format!("boat-r-{NONCE}");
    for (action, label) in actions.iter().zip(["Allow", "Refuse"]) {
        assert_eq!(action["action"], "http");
        assert_eq!(action["label"], label);
        assert_eq!(action["method"], "POST");
        assert_eq!(action["url"], format!("{}/{topic}", server.url()));
    }

    // The phone's button posts its body to its address.
    let press = |index: usize| {
        let action = &actions[index];
        ureq::post(action["url"].as_str().expect("url"))
            .send(action["body"].as_str().expect("body"))
            .expect("the button's post");
    };
    let ask = |wait_ms| {
        Ntfy.reply(
            ReplyRequest::new(settings(&server), delivery.id.clone(), wait_ms),
            &canoa::reach::NoReach,
        )
        .expect("asked")
    };

    let started = Instant::now();
    assert_eq!(ask(300), None, "no answer yet");
    assert!(started.elapsed() >= Duration::from_millis(250));

    // Anyone can post to the topic, but only the buttons carry the nonce.
    server.answer(&topic, "allow");
    server.answer(
        &topic,
        &json!({"action": "allow", "nonce": "other"}).to_string(),
    );
    assert_eq!(ask(300), None);

    press(1);
    let reply = ask(2000).expect("the answer");
    assert_eq!(
        (reply.action.as_str(), reply.nonce.as_str()),
        ("reject", NONCE)
    );
}

#[test]
fn an_answer_that_arrives_while_the_call_waits_ends_it() {
    let server = Standin::start();
    let delivery = Ntfy
        .send(
            SendRequest::new(settings(&server), approval()),
            &canoa::reach::NoReach,
        )
        .expect("sent");
    let topic = format!("boat-r-{NONCE}");
    let waiter = {
        let (settings, id) = (settings(&server), delivery.id.clone());
        std::thread::spawn(move || {
            let started = Instant::now();
            let reply = Ntfy
                .reply(
                    ReplyRequest::new(settings, id, 10_000),
                    &canoa::reach::NoReach,
                )
                .expect("asked");
            (reply, started.elapsed())
        })
    };
    std::thread::sleep(Duration::from_millis(300));
    server.answer(
        &topic,
        &json!({"action": "allow", "nonce": NONCE}).to_string(),
    );
    let (reply, took) = waiter.join().expect("joined");
    assert_eq!(reply.expect("answered").action, "allow");
    assert!(took < Duration::from_secs(5), "{took:?}");
}

#[test]
fn a_notice_answered_elsewhere_is_taken_away() {
    let server = Standin::start();
    let delivery = Ntfy
        .send(
            SendRequest::new(settings(&server), approval()),
            &canoa::reach::NoReach,
        )
        .expect("sent");
    Ntfy.withdraw(
        WithdrawRequest::new(settings(&server), delivery.id),
        &canoa::reach::NoReach,
    )
    .expect("withdrawn");
    assert_eq!(server.deleted(), [("boat".to_owned(), "msg1".to_owned())]);
}

#[test]
fn it_describes_itself_as_a_notifier_that_takes_replies() {
    let info = Ntfy.describe().expect("described");
    assert_eq!(info.id, "ntfy");
    assert!(info.replies);
    assert_eq!(info.problem(), None);
    assert!(info.schema.is_some() && info.form.is_some());
}

#[test]
fn redact_schema_defaults_to_false() {
    use guatiao::{FromValue as _, Map, TryAsRef};

    let info = Ntfy.describe().expect("described");
    let schema = info.schema.expect("schema");
    let redact = TryAsRef::<Map>::try_as_ref(&schema)
        .and_then(|map| map.get("properties"))
        .and_then(TryAsRef::<Map>::try_as_ref)
        .and_then(|props| props.get("redact"))
        .and_then(TryAsRef::<Map>::try_as_ref)
        .expect("redact schema");
    assert_eq!(
        redact.get("default").and_then(|v| bool::from_value(v).ok()),
        Some(false),
        "{redact:?}"
    );
}

#[test]
fn timeout_seconds_schema_requires_at_least_one_and_zero_is_refused() {
    use guatiao::{
        FromValue as _, Map, ToValue as _, TryAsRef,
        schema::{SchemaRef, validate_map},
    };

    let info = Ntfy.describe().expect("described");
    let schema = info.schema.expect("schema");
    let timeout = TryAsRef::<Map>::try_as_ref(&schema)
        .and_then(|map| map.get("properties"))
        .and_then(TryAsRef::<Map>::try_as_ref)
        .and_then(|props| props.get("timeout_seconds"))
        .and_then(TryAsRef::<Map>::try_as_ref)
        .expect("timeout_seconds schema");
    assert_eq!(
        timeout.get("minimum").and_then(|v| u64::from_value(v).ok()),
        Some(1),
        "{timeout:?}"
    );
    let mut bad = Map::new();
    bad.set("topic", "boat".to_value().expect("topic"));
    bad.set("timeout_seconds", 0u64.to_value().expect("zero"));
    let bad = guatiao::Value::from(bad);
    let schema_ref = SchemaRef::new(&schema).expect("object schema");
    assert!(
        validate_map(schema_ref, &bad).is_err(),
        "schema must refuse timeout_seconds = 0"
    );

    let server = Standin::start();
    let zero = json!({"server": server.url(), "topic": "boat", "timeout_seconds": 0});
    let error = error_of(Ntfy.send(
        SendRequest::new(zero.to_string(), notice()),
        &canoa::reach::NoReach,
    ));
    assert!(
        matches!(&error, NotifierError::Bad(why) if why.contains("timeout_seconds")),
        "{error:?}"
    );
    assert!(server.published().is_empty());
}
