//! `accounts`, `add`, `test` and `remove` as the host relays them, and the service's answer to the question of whether it has anything
//! to give a session: the account written with its password with the host and none in the table or in any answer, the sign-in test
//! against the loopback Exchange stand-in, and the tools following each change.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

use std::sync::Arc;

use canoa::session_service::{
    Answer, ControlCall, Refusal, Registration, ServiceHost, SessionService, ToolCall,
};
use canoa_microsoft_mail::standin::{Mailbox, Standin};
use serde_json::{Value, json};

use crate::service::{MailSection, MailService};
use crate::testkit::FakeHost;

const PASSWORD: &str = "CANARY-mail-setup-pw-51c2";

/// A host in memory, known to the providers of the process.
struct World {
    host: Arc<FakeHost>,
    registration: Registration,
}

fn world() -> World {
    let host = FakeHost::new();
    let registration = canoa::session_service::register(Arc::clone(&host) as Arc<dyn ServiceHost>);
    World { host, registration }
}

impl World {
    /// The answer of control method `method`, or why it refused.
    fn control(&self, method: &str, params: Value) -> Result<Value, (Refusal, String)> {
        let reply = MailService
            .control(
                self.registration.context(),
                ControlCall::new(method, params.to_string()),
                &canoa::reach::NoReach,
            )
            .expect("the provider answers");
        match (reply.result, reply.refusal) {
            (Some(result), _) => Ok(serde_json::from_str(&result).expect("JSON")),
            (None, why) => Err((why.expect("a refusal"), reply.message.expect("a message"))),
        }
    }

    fn offered(&self) -> bool {
        MailService
            .offered(self.registration.context(), &canoa::reach::NoReach, false)
            .expect("answers")
    }
}

fn exchange(standin: &Standin, name: &str, password: &str) -> Value {
    json!({
        "name": name, "backend": "ews", "server": standin.server(),
        "user": "EXAMPLE\\me", "password": password,
    })
}

#[test]
fn an_account_added_is_listed_tested_used_by_the_tools_and_removed_with_its_password() {
    let standin = Standin::start(Mailbox::sample(), Some(("EXAMPLE\\me", "s3cret")));
    let world = world();
    let none = world.control("accounts", json!({})).expect("lists");
    assert_eq!(none["accounts"], json!([]), "{none}");
    let backends = none["backends"].as_array().expect("backends");
    let backend_ids: Vec<&str> = backends.iter().filter_map(|b| b["id"].as_str()).collect();
    assert_eq!(backend_ids, ["ews", "graph", "outlook"]);
    for b in backends {
        assert!(b["title"].as_str().is_some_and(|t| !t.is_empty()), "{b}");
        assert!(b["schema"].is_object(), "{b}");
        assert!(b["form"].is_object(), "{b}");
    }
    assert!(!world.offered(), "no account, nothing to give a session");

    let added = world
        .control("add", exchange(&standin, "work", "s3cret"))
        .expect("adds");
    assert_eq!(added["account"]["name"], "work", "{added}");
    assert_eq!(added["account"]["backend_title"], "Exchange Server");
    assert_eq!(added["account"]["state"], "password stored");
    assert!(world.offered(), "the tools follow the accounts at once");
    let table = world.host.text();
    assert!(
        table.contains("\"work\"") && !table.contains("s3cret"),
        "{table}"
    );

    let listed = world.control("accounts", json!({})).expect("lists");
    assert_eq!(listed["accounts"][0]["backend"], "ews");
    assert_eq!(listed["tools"], true);

    let tested = world
        .control("test", json!({"name": "work"}))
        .expect("tests");
    assert_eq!(tested["ok"], true, "{tested}");
    assert!(
        tested["folders"].as_u64().is_some_and(|n| n > 0),
        "{tested}"
    );
    assert!(
        tested["message"]
            .as_str()
            .is_some_and(|text| text.starts_with("Signed in. ") && text.ends_with(" folders.")),
        "{tested}"
    );

    let outcome = MailService
        .call(
            world.registration.context(),
            ToolCall::new("mail_list", "{}"),
            &canoa::reach::NoReach,
        )
        .expect("answers");
    let answer: Value = serde_json::from_str(&outcome.result.expect("a result")).expect("JSON");
    assert_eq!(answer["isError"], false, "{answer}");
    assert!(
        answer["content"][0]["text"]
            .as_str()
            .is_some_and(|text| text.contains("\"work\"")),
        "a session that starts now reads the mailbox with the stored password: {answer}"
    );

    let gone = world
        .control("remove", json!({"name": "work"}))
        .expect("removes");
    assert_eq!(gone["removed"], true, "{gone}");
    assert!(!world.offered(), "the tools lose the mailbox at once");
    assert!(!world.host.text().contains("work"));
    let (why, _) = world
        .control("test", json!({"name": "work"}))
        .expect_err("no such account");
    assert_eq!(why, Refusal::NotFound);
}

#[test]
fn an_account_is_edited_in_place_keeping_its_name_and_the_password_it_rests_under() {
    let standin = Standin::start(Mailbox::sample(), Some(("EXAMPLE\\me", "s3cret")));
    let world = world();
    world
        .control("add", exchange(&standin, "work", "s3cret"))
        .expect("adds");
    let rest = |world: &World| {
        world
            .host
            .config_now()
            .accounts
            .get("work")
            .and_then(|account| account.id.clone())
            .expect("the password rests under an id")
    };
    let id = rest(&world);
    assert!(world.host.keeps(&id));

    // Values given replace the row's settings; no password given, the one saved stays and still signs in.
    let edited = world
        .control(
            "edit",
            // As the host hands it on for the person's own application.
            json!({"name": "work", "backend": "ews", "server": standin.server(), "user": "EXAMPLE\\me", "email": "me@example.test",
                "may_keep_at_destination": true}),
        )
        .expect("edits");
    assert_eq!(edited["account"]["name"], "work", "{edited}");
    assert_eq!(edited["account"]["settings"]["email"], "me@example.test");
    assert_eq!(rest(&world), id, "the id is kept");
    assert!(world.host.keeps(&id), "the password is kept");
    assert_eq!(
        world.control("accounts", json!({})).expect("lists")["accounts"]
            .as_array()
            .map(Vec::len),
        Some(1),
        "no second account"
    );
    let tested = world
        .control("test", json!({"name": "work"}))
        .expect("tests");
    assert_eq!(tested["ok"], true, "{tested}");

    // A password given replaces the saved one under the same id.
    let mut again = exchange(&standin, "work", "s3cret");
    again["email"] = json!("me@example.test");
    world.control("edit", again).expect("edits again");
    assert_eq!(rest(&world), id);
    assert!(!world.host.text().contains("s3cret"));

    // Only an account that exists can be edited, and its backend does not change.
    let (why, _) = world
        .control("edit", exchange(&standin, "nobody", "s3cret"))
        .expect_err("no such account");
    assert_eq!(why, Refusal::BadParams);
    let (why, _) = world
        .control("edit", json!({"name": "work", "backend": "graph"}))
        .expect_err("the backend stays");
    assert_eq!(why, Refusal::BadParams);
}

#[test]
fn a_change_is_put_to_the_person_and_made_only_on_the_answer() {
    let standin = Standin::start(Mailbox::sample(), Some(("EXAMPLE\\me", "s3cret")));
    let world = world();
    world
        .control("add", exchange(&standin, "work", "s3cret"))
        .expect("adds");
    let context = || world.registration.context();
    let archive = ToolCall::new(
        "mail_archive",
        json!({"ids": ["work:AAMk/4+x="]}).to_string(),
    );
    let asked = MailService
        .call(context(), archive, &canoa::reach::NoReach)
        .expect("answers");
    let question = asked
        .ask
        .expect("the person is asked before anything changes");
    assert!(asked.result.is_none());
    assert!(question.title.contains("1 message"), "{}", question.title);
    assert!(
        question.text.contains("Move to the Archive folder"),
        "{}",
        question.text
    );
    assert!(!standin.operations().iter().any(|op| op == "MoveItem"));

    let declined = MailService
        .resume(
            context(),
            canoa::session_service::Resume::new(
                "mail_archive",
                question.state.clone(),
                Answer::Declined,
            ),
            &canoa::reach::NoReach,
        )
        .expect("answers");
    let said: Value = serde_json::from_str(&declined.result.expect("a result")).expect("JSON");
    assert!(
        said["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("\"declined\":true"),
        "{said}"
    );
    assert!(
        !standin.operations().iter().any(|op| op == "MoveItem"),
        "a no changes nothing"
    );

    let silent = MailService
        .resume(
            context(),
            canoa::session_service::Resume::new("mail_archive", question.state, Answer::Silent),
            &canoa::reach::NoReach,
        )
        .expect("answers");
    assert!(
        silent
            .note
            .is_some_and(|note| note.contains("without asking")),
        "the session is told when nobody was asked"
    );
    assert!(standin.operations().iter().any(|op| op == "MoveItem"));
}

#[test]
fn a_wrong_password_is_a_test_that_failed_in_the_connectors_words_never_an_error_or_a_leak() {
    let standin = Standin::start(Mailbox::sample(), Some(("EXAMPLE\\me", "s3cret")));
    let world = world();
    let added = world
        .control("add", exchange(&standin, "work", PASSWORD))
        .expect("adds");
    let tested = world
        .control("test", json!({"name": "work"}))
        .expect("tests");
    assert_eq!(tested["ok"], false, "{tested}");
    assert!(
        tested["problem"]
            .as_str()
            .is_some_and(|why| !why.is_empty() && !why.contains(PASSWORD)),
        "{tested}"
    );
    let listed = world.control("accounts", json!({})).expect("lists");
    for answer in [&added, &tested, &listed] {
        assert!(!answer.to_string().contains(PASSWORD), "{answer}");
    }
    assert!(!world.host.text().contains(PASSWORD));
}

#[test]
fn what_the_service_would_refuse_is_refused_with_its_words_and_changes_nothing() {
    let world = world();
    let before = world.host.text();
    for (params, why, code) in [
        (
            json!({"name": "work", "backend": "ews", "server": "ftp://mail.example.com/EWS/Exchange.asmx", "user": "u", "password": "p"}),
            "http or https address",
            Refusal::Refused,
        ),
        (
            json!({"name": "work", "backend": "ews", "server": "https://mail.example.com/EWS", "user": "u"}),
            "needs a password",
            Refusal::BadParams,
        ),
        (
            json!({"name": "Bad Name", "backend": "outlook"}),
            "lower-case letters",
            Refusal::BadParams,
        ),
        (
            json!({"name": "work", "backend": "imap"}),
            "no mail backend",
            Refusal::BadParams,
        ),
        (
            json!({"backend": "ews"}),
            "name is a string",
            Refusal::BadParams,
        ),
    ] {
        let (got, message) = world
            .control("add", params.clone())
            .expect_err(&params.to_string());
        assert!(message.contains(why), "{params}: {message}");
        assert_eq!(got, code, "{params}: {message}");
    }
    assert_eq!(world.host.text(), before);
    assert!(!world.offered());
    let (why, _) = world
        .control("nothing", json!({}))
        .expect_err("no such method");
    assert_eq!(why, Refusal::NotFound);
}

#[test]
fn the_service_describes_the_server_its_tools_and_its_skill_and_the_section_is_the_mail_page() {
    let info = MailService.describe().expect("describes");
    assert_eq!(info.problem(), None);
    assert_eq!(info.id, "mail");
    assert_eq!(info.server.as_deref(), Some("canoa-mail"));
    let names: Vec<&str> = info.tools.iter().map(|tool| tool.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "mail_list",
            "mail_search",
            "mail_read",
            "mail_related",
            "mail_draft",
            "mail_move",
            "mail_archive",
            "mail_update"
        ]
    );
    assert!(
        !names.iter().any(|name| name.contains("send")),
        "no tool sends"
    );
    assert_eq!(info.skill.as_deref(), Some("canoa-mail"));
    use canoa::settings_section::SettingsSection as _;
    let section = MailSection.describe().expect("describes");
    assert_eq!((section.id.as_str(), section.problem()), ("mail", None));
}

#[test]
fn one_host_discovers_the_service_and_its_settings_provider_under_distinct_ids() {
    use canoa::settings_section::SettingsSection;
    use coqui_acp_api::guatiao::library::Registry;

    let mut registry = Registry::new("canoa", env!("CARGO_PKG_VERSION"));
    let loading = registry
        .register_local(crate::LIBRARY, crate::library)
        .expect("registers");
    assert!(loading.loaded().is_some(), "accepted");

    let service_ids: Vec<String> = registry
        .offers::<dyn SessionService>()
        .map(|offer| offer.id().to_owned())
        .collect();
    let section_ids: Vec<String> = registry
        .offers::<dyn SettingsSection>()
        .map(|offer| offer.id().to_owned())
        .collect();
    // The public service id stays `mail`; the Settings page's provider has an id of its own.
    assert_eq!(service_ids, ["mail"]);
    assert_eq!(section_ids, ["mail_section"]);
    assert!(registry.offer::<dyn SessionService>("mail").is_some());
    assert!(
        registry
            .offer::<dyn SettingsSection>("mail_section")
            .is_some()
    );
    // The page itself is still the `mail` section of Settings.
    let offer = registry
        .offer::<dyn SettingsSection>("mail_section")
        .and_then(Result::ok)
        .expect("offered");
    let section = offer
        .default_instance()
        .and_then(|section| section.describe().ok())
        .expect("describes");
    assert_eq!(section.id, "mail");
}

#[test]
fn the_mail_section_is_a_collection_over_the_services_own_methods() {
    use canoa::settings_section::SettingsSection as _;
    let section = MailSection.describe().expect("describes");
    let collection = section.collection.expect("a collection");
    assert_eq!(
        [
            collection.list.as_str(),
            collection.add.as_str(),
            collection.remove.as_str(),
            collection.test.as_deref().unwrap_or(""),
            collection.edit.as_deref().unwrap_or(""),
        ],
        [
            "mail/accounts",
            "mail/add",
            "mail/remove",
            "mail/test",
            "mail/edit"
        ]
    );
    assert_eq!(
        (
            collection.items.as_str(),
            collection.kinds.as_str(),
            collection.kind_member.as_str()
        ),
        ("accounts", "backends", "backend")
    );
}

#[test]
fn a_tool_call_with_a_wrong_typed_argument_is_answered_as_an_error_that_names_it() {
    let world = world();
    let outcome = MailService
        .call(
            world.registration.context(),
            ToolCall::new("mail_search", json!({"limit": "many"}).to_string()),
            &canoa::reach::NoReach,
        )
        .expect("answers");
    let answer: Value = serde_json::from_str(&outcome.result.expect("a result")).expect("JSON");
    assert_eq!(answer["isError"], true, "{answer}");
    let text = answer["content"][0]["text"].as_str().expect("text");
    assert!(
        text.contains("the arguments of mail_search") && text.contains("limit"),
        "{text}"
    );
}

/// The answer a tool gave `call`, the text of its one block read as JSON.
fn answer_of(world: &World, tool: &str, args: &Value) -> Value {
    let outcome = MailService
        .call(
            world.registration.context(),
            ToolCall::new(tool, args.to_string()),
            &canoa::reach::NoReach,
        )
        .expect("answers");
    let answer: Value = serde_json::from_str(&outcome.result.expect("a result")).expect("JSON");
    assert_eq!(answer["isError"], false, "{tool}: {answer}");
    serde_json::from_str(answer["content"][0]["text"].as_str().expect("text")).expect("JSON")
}

/// The member names of a JSON object, sorted.
fn keys_of(value: &Value) -> Vec<&str> {
    let mut keys: Vec<&str> = value
        .as_object()
        .expect("an object")
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    keys
}

#[test]
fn each_tool_answers_the_members_it_always_did() {
    let standin = Standin::start(Mailbox::sample(), Some(("EXAMPLE\\me", "s3cret")));
    let world = world();
    world
        .control("add", exchange(&standin, "work", "s3cret"))
        .expect("adds");
    let listed = answer_of(&world, "mail_list", &json!({}));
    assert_eq!(keys_of(&listed), ["accounts", "note"]);
    assert_eq!(
        keys_of(&listed["accounts"][0]),
        ["backend", "folders", "name"]
    );
    assert_eq!(
        keys_of(&listed["accounts"][0]["folders"][0]),
        ["messages", "path", "unread"]
    );
    let found = answer_of(&world, "mail_search", &json!({"limit": 2}));
    assert_eq!(keys_of(&found), ["more", "note", "results", "total"]);
    assert_eq!(found["results"].as_array().map(Vec::len), Some(2));
    let row = &found["results"][0];
    assert_eq!(
        keys_of(row),
        [
            "flagged",
            "from",
            "has_attachments",
            "id",
            "preview",
            "received",
            "subject",
            "to",
            "unread"
        ]
    );
    assert_eq!(keys_of(&row["from"]), ["address", "name"]);
    let id = row["id"].as_str().expect("an id").to_owned();
    let read = answer_of(&world, "mail_read", &json!({"id": id}));
    for member in ["attachments", "body", "message_id", "truncated", "subject"] {
        assert!(read.get(member).is_some(), "{member}: {read}");
    }
    let thread = answer_of(&world, "mail_read", &json!({"id": id, "thread": true}));
    assert_eq!(keys_of(&thread), ["note", "older_not_shown", "thread"]);
    assert!(thread["thread"][0].get("body").is_some());
    let related = answer_of(&world, "mail_related", &json!({"id": id}));
    assert_eq!(keys_of(&related), ["note", "results", "to"]);
    assert!(related["results"][0]["related_by"].is_array());
    let draft = answer_of(
        &world,
        "mail_draft",
        &json!({"to": "a@example.test", "subject": "s", "body": "b"}),
    );
    assert_eq!(keys_of(&draft), ["draft", "note", "saved", "sent", "where"]);
    assert_eq!(
        (&draft["saved"], &draft["sent"]),
        (&json!(true), &json!(false))
    );
}

#[test]
fn a_control_call_asking_for_spanish_is_answered_in_spanish_and_any_other_language_in_english() {
    let standin = Standin::start(Mailbox::sample(), Some((r"EXAMPLE\me", "s3cret")));
    let world = world();
    let mut spanish = exchange(&standin, "work", "s3cret");
    spanish["language"] = json!("es-PR");
    let added = world.control("add", spanish).expect("adds");
    assert_eq!(added["account"]["state"], "contraseña guardada", "{added}");
    assert_eq!(added["account"]["backend_title"], "Exchange Server");
    world
        .control("add", json!({"name": "late", "backend": "outlook"}))
        .expect("adds");

    let listed = world
        .control("accounts", json!({"language": "es"}))
        .expect("lists");
    let ews = &listed["backends"][0];
    assert_eq!(
        ews["description"],
        "Conecta con Exchange Web Services (EWS) con inicio de sesión básico o con la sesión de Windows."
    );
    assert_eq!(ews["schema"]["properties"]["server"]["title"], "Servidor");
    assert_eq!(
        ews["schema"]["properties"]["password"]["title"],
        "Contraseña"
    );
    assert_eq!(
        listed["backends"][2]["no_secret_state"],
        "sesión iniciada por Outlook"
    );
    assert_eq!(
        listed["accounts"][1]["state"],
        "sesión iniciada por Outlook"
    );
    assert!(
        ews.get("texts").is_none(),
        "the table is not part of the answer: {ews}"
    );

    let (_, message) = world
        .control(
            "add",
            json!({"name": "work", "backend": "outlook", "language": "es"}),
        )
        .expect_err("the name is taken");
    assert_eq!(message, "ya existe una cuenta de correo llamada work");
    let (_, message) = world
        .control("test", json!({"name": "nobody", "language": "es"}))
        .expect_err("no such account");
    assert_eq!(message, "no hay ninguna cuenta de correo llamada nobody");

    let tested = world
        .control("test", json!({"name": "work", "language": "es"}))
        .expect("tests");
    assert!(
        tested["problem"].is_string()
            || tested["message"]
                .as_str()
                .is_some_and(|text| text.starts_with("Sesión iniciada.")),
        "{tested}"
    );

    for language in [json!("fr"), json!(null), json!("en")] {
        let english = world
            .control("accounts", json!({"language": language}))
            .expect("lists");
        assert_eq!(english["accounts"][0]["state"], "password stored");
        assert_eq!(
            english["backends"][0]["schema"]["properties"]["server"]["title"],
            "Server"
        );
        assert_eq!(
            english["backends"][2]["no_secret_state"],
            "signed in by Outlook"
        );
        assert!(english["backends"][0].get("texts").is_none());
    }
    let (_, message) = world
        .control(
            "add",
            json!({"name": "work", "backend": "outlook", "language": "fr"}),
        )
        .expect_err("the name is taken");
    assert_eq!(message, "a mail account called work exists");
}

#[test]
fn the_mail_page_carries_its_spanish_words_and_a_host_says_them_for_a_person_who_reads_spanish() {
    use canoa::settings_section::SettingsSection as _;
    let section = MailSection.describe().expect("describes");
    assert_eq!(section.problem(), None);
    let texts = section.texts.expect("texts");
    let spanish = canoa::texts::table(&texts, "es").expect("Spanish");
    for english in [
        section.title.as_str(),
        section.help.as_deref().unwrap_or_default(),
        section.keywords.as_deref().unwrap_or_default(),
    ] {
        assert!(spanish.contains_key(english), "{english}");
    }
    let collection = section.collection.expect("a collection");
    for english in [
        collection.add_label,
        collection.empty,
        collection.empty_help,
        collection.kind_label,
        collection.test_label,
        collection.remove_note,
    ] {
        let english = english.expect("the words are the provider's");
        assert!(spanish.contains_key(&english), "{english}");
    }
}
