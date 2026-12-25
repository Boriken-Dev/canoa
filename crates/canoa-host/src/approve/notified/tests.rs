//! The `notified` approver against a ntfy-style server on loopback: a request reaches the phone as a notice with two buttons, the
//! button the person presses answers it, and what the host owes the other approvers and the window around it holds.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use canoa::approver::{Approver, Choice, SessionRef as ApproverSession, Step, Tool};
use canoa_ntfy::standin::Standin;
use coqui_acp_api::guatiao::library::Registry;
use serde_json::{Value, json};

use super::*;
use crate::approve::chain::{Chain, Outcome, Presence, Settle, Settled};
use crate::approve::config::{Detail, Entry};
use crate::config::{NotificationsConfig, NotifierConfig, Settings};

/// A hub whose one notifier, `phone`, is the `ntfy` provider posting to `server`.
fn hub(server: &Standin) -> Arc<Hub> {
    let mut registry = Registry::new("canoa", env!("CARGO_PKG_VERSION"));
    let loading = registry
        .register_local("canoa-ntfy", canoa_ntfy::library)
        .expect("registers");
    assert!(loading.loaded().is_some());
    let mut settings = serde_json::Map::new();
    settings.insert("server".to_owned(), json!(server.url()));
    settings.insert("topic".to_owned(), json!("boat"));
    let mut config = NotificationsConfig::default();
    config.notifiers.insert(
        "phone".to_owned(),
        NotifierConfig {
            provider: "ntfy".to_owned(),
            origin: None,
            settings: Settings::literal(settings),
        },
    );
    Hub::fixed(Directory::from_registries(
        config,
        vec![("ntfy".to_owned(), registry)],
        None,
    ))
}

fn request(id: &str) -> Request {
    let mut tool = Tool::new("execute", "Bash", "Run the tests");
    tool.command = Some("cargo test".to_owned());
    let mut session = ApproverSession::new("s1", "claude");
    session.title = Some("Fix the build".to_owned());
    Request::new(id, session, tool)
}

/// What the phone's buttons post: each action's address and body, as the notice the server was sent carries them.
fn buttons(server: &Standin, index: usize) -> Vec<(String, String)> {
    server.published()[index].body["actions"]
        .as_array()
        .expect("actions")
        .iter()
        .map(|action| {
            (
                action["url"].as_str().expect("url").to_owned(),
                action["body"].as_str().expect("body").to_owned(),
            )
        })
        .collect()
}

fn press(button: &(String, String)) {
    ureq::post(&button.0)
        .send(button.1.as_str())
        .expect("the button's post");
}

fn waiting(answer: &canoa::approver::Answer) -> &str {
    assert_eq!(answer.step, Step::Waiting, "{answer:?}");
    answer.ticket.as_deref().expect("a ticket")
}

#[test]
fn a_request_reaches_the_phone_and_the_button_pressed_answers_it() {
    let server = Standin::start();
    let notified = Notified::new(hub(&server), "phone".to_owned());
    let asked = notified
        .ask(request("r1"), &crate::reach::host())
        .expect("asked");
    let ticket = waiting(&asked).to_owned();

    let [published] = server.published().try_into().expect("one notice");
    assert_eq!(published.topic, "boat");
    assert_eq!(published.body["title"], "Fix the build");
    assert_eq!(
        published.body["message"],
        "claude asks leave to use Bash: Run the tests (cargo test)"
    );
    assert_eq!(published.body["priority"], 4);
    let labels: Vec<&str> = published.body["actions"]
        .as_array()
        .expect("actions")
        .iter()
        .filter_map(|action| action["label"].as_str())
        .collect();
    assert_eq!(labels, ["Allow", "Refuse"]);

    let none = notified
        .wait(Ticket::new(ticket.clone(), 200), &crate::reach::host())
        .expect("waited");
    assert_eq!(none.step, Step::Waiting, "nobody has pressed anything");

    press(&buttons(&server, 0)[0]);
    let answered = notified
        .wait(Ticket::new(ticket.clone(), 2000), &crate::reach::host())
        .expect("waited");
    assert_eq!(
        (answered.step, answered.choice),
        (Step::Answered, Some(Choice::Allow))
    );
    // It was taken once: the ticket is spent and the notice is cleared from the phone.
    let again = notified
        .wait(Ticket::new(ticket, 100), &crate::reach::host())
        .expect("waited");
    assert_eq!(again.step, Step::Abstain);
    assert_eq!(server.deleted().len(), 1);
}

#[test]
fn the_refuse_button_refuses_and_an_answer_with_another_nonce_is_dropped() {
    let server = Standin::start();
    let notified = Notified::new(hub(&server), "phone".to_owned());
    let ticket = waiting(
        &notified
            .ask(request("r2"), &crate::reach::host())
            .expect("asked"),
    )
    .to_owned();
    let buttons = buttons(&server, 0);
    let topic = buttons[0].0.rsplit('/').next().expect("topic").to_owned();

    // Someone who found the topic answers in the person's name without the nonce.
    server.answer(&topic, r#"{"action":"allow","nonce":"guess"}"#);
    server.answer(&topic, "allow");
    let none = notified
        .wait(Ticket::new(ticket.clone(), 200), &crate::reach::host())
        .expect("waited");
    assert_eq!(none.step, Step::Waiting);

    press(&buttons[1]);
    let answered = notified
        .wait(Ticket::new(ticket, 2000), &crate::reach::host())
        .expect("waited");
    assert_eq!(answered.choice, Some(Choice::Reject));
}

#[test]
fn withdrawing_takes_the_notice_from_the_phone_and_forgets_the_request() {
    let server = Standin::start();
    let notified = Notified::new(hub(&server), "phone".to_owned());
    let ticket = waiting(
        &notified
            .ask(request("r3"), &crate::reach::host())
            .expect("asked"),
    )
    .to_owned();
    notified
        .withdraw(Ticket::new(ticket.clone(), 0), &crate::reach::host())
        .expect("withdrawn");
    assert_eq!(server.deleted(), [("boat".to_owned(), "msg1".to_owned())]);
    let gone = notified
        .wait(Ticket::new(ticket, 100), &crate::reach::host())
        .expect("waited");
    assert_eq!(gone.step, Step::Abstain);
}

#[test]
fn a_notifier_that_takes_no_answer_or_does_not_exist_cannot_be_asked_through() {
    let server = Standin::start();
    let hub = hub(&server);
    for name in ["desktop", "nowhere"] {
        let notified = Notified::new(Arc::clone(&hub), name.to_owned());
        assert!(
            notified.ask(request("r4"), &crate::reach::host()).is_err(),
            "{name}"
        );
    }
    assert!(server.published().is_empty());
}

fn entry(timeout: Option<Duration>) -> Entry {
    Entry {
        name: "phone".to_owned(),
        provider: ID.to_owned(),
        settings: serde_json::Map::new(),
        notifier: Some("phone".to_owned()),
        detail: Detail::Command,
        timeout,
        only_when_away: false,
    }
}

fn settling() -> (Settle, mpsc::Receiver<Settled>) {
    let (tx, rx) = mpsc::channel();
    let tx = Mutex::new(tx);
    (
        Arc::new(move |settled| {
            let _ = tx.lock().expect("sender").send(settled);
        }),
        rx,
    )
}

fn chain_over(server: &Standin, timeout: Option<Duration>) -> Chain {
    let notified: Arc<dyn Approver> = Arc::new(Notified::new(hub(server), "phone".to_owned()));
    Chain::of(
        vec![(entry(timeout), notified)],
        None,
        Duration::from_millis(50),
    )
}

#[test]
fn the_chain_settles_a_request_with_the_answer_pressed_on_the_phone() {
    let server = Standin::start();
    let chain = chain_over(&server, None);
    let (settle, settled) = settling();
    let asking = chain
        .asking(
            &request("r5"),
            true,
            Presence {
                window: true,
                attended: false,
            },
            settle,
        )
        .expect("asking");
    let until = Instant::now() + Duration::from_secs(5);
    while server.published().is_empty() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
    }
    press(&buttons(&server, 0)[0]);
    let done = settled
        .recv_timeout(Duration::from_secs(5))
        .expect("settled");
    assert_eq!(
        done,
        Settled {
            by: "phone".to_owned(),
            outcome: Outcome::Allowed
        }
    );
    drop(asking);
}

#[test]
fn a_request_nobody_answers_in_time_is_refused_with_no_window_and_stays_with_one() {
    for (window, refused) in [(false, true), (true, false)] {
        let server = Standin::start();
        let chain = chain_over(&server, Some(Duration::from_secs(1)));
        let (settle, settled) = settling();
        let asking = chain.asking(
            &request("r6"),
            true,
            Presence {
                window,
                attended: false,
            },
            settle,
        );
        // The member's time to answer starts once its notice is posted, which a loaded machine may be slow to do: the end is waited
        // for as an event, not for a time counted from the question. The notice is taken from the phone when the member's time
        // is up, and for a request the window holds nothing settles, which is seen once that has happened.
        let until = Instant::now() + Duration::from_secs(60);
        while server.deleted().is_empty() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(server.deleted().len(), 1, "window: {window}");
        if refused {
            let done = settled
                .recv_timeout(Duration::from_secs(60))
                .expect("refused after the timeout");
            assert_eq!(done.outcome, Outcome::Refused);
        } else {
            assert!(
                settled.try_recv().is_err(),
                "the window still holds the request"
            );
        }
        drop(asking);
    }
}

#[test]
fn the_window_answering_first_takes_the_notice_back() {
    let server = Standin::start();
    let chain = chain_over(&server, None);
    let (settle, settled) = settling();
    let asking = chain
        .asking(
            &request("r7"),
            true,
            Presence {
                window: true,
                attended: false,
            },
            settle,
        )
        .expect("asking");
    let until = Instant::now() + Duration::from_secs(5);
    while server.published().is_empty() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
    }
    asking.end();
    let until = Instant::now() + Duration::from_secs(5);
    while server.deleted().is_empty() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(server.deleted().len(), 1);
    assert!(settled.try_recv().is_err(), "the window's answer stands");
}

#[test]
fn an_entry_that_is_not_shown_the_command_sends_the_phone_none() {
    let server = Standin::start();
    let mut plain = entry(None);
    plain.detail = Detail::Tool;
    let notified: Arc<dyn Approver> = Arc::new(Notified::new(hub(&server), "phone".to_owned()));
    let chain = Chain::of(vec![(plain, notified)], None, Duration::from_millis(50));
    let (settle, _settled) = settling();
    let asking = chain
        .asking(
            &request("r8"),
            true,
            Presence {
                window: true,
                attended: false,
            },
            settle,
        )
        .expect("asking");
    let until = Instant::now() + Duration::from_secs(5);
    while server.published().is_empty() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
    }
    let body: Value = server.published()[0].body.clone();
    assert_eq!(
        body["message"],
        "claude asks leave to use Bash: Run the tests"
    );
    drop(asking);
}
