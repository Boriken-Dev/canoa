//! The tools over a stand-in object model: what each tool reads and changes, and what the question to the person guards. No Office runs.

#![cfg(windows)]

use std::cell::RefCell;
use std::collections::VecDeque;
use std::io;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use canoa_office::tools::model::{Datum, Obj};
use canoa_office::tools::serve::{Asker, Ended, Link, Offer, Question};
use canoa_office::tools::standin::{Log, Standin};
use canoa_office::tools::{Access, PROVIDERS, Tool, keep_offering, tools_for};
use serde_json::{Value as Json, json};

// ---- helpers -------------------------------------------------------------------------------------------------------------------

fn run(tools: &[Tool], app: &Obj, name: &str, args: &Json) -> Result<Json, String> {
    let tool = tools
        .iter()
        .find(|tool| tool.name == name)
        .expect("a tool of that name");
    let prepared = tool.prepare(&args.to_string())?;
    let text = (prepared.run)(app)?;
    Ok(serde_json::from_str(&text).expect("JSON"))
}

fn names(items: &[(&str, Datum)]) -> Standin {
    let log = Log::new();
    let mut object = Standin::new("props", &log);
    for (name, value) in items {
        object = object.with(name, value.clone());
    }
    object
}

// ---- the catalog ---------------------------------------------------------------------------------------------------------------

#[test]
fn every_tool_is_named_for_its_application_has_a_schema_and_says_whether_it_writes() {
    let mut seen = std::collections::BTreeSet::new();
    for provider in PROVIDERS {
        let tools = tools_for(provider);
        assert!(!tools.is_empty(), "{provider} has tools");
        for tool in &tools {
            assert!(
                tool.name.starts_with(&format!("{provider}_")),
                "{}",
                tool.name
            );
            assert!(seen.insert(tool.name), "{} twice", tool.name);
            let listing = serde_json::to_value(tool.listing()).unwrap();
            assert_eq!(listing["inputSchema"]["type"], "object", "{}", tool.name);
            let read_only = listing["annotations"]["readOnlyHint"].as_bool().unwrap();
            assert_eq!(read_only, tool.access == Access::Read, "{}", tool.name);
            assert_eq!(
                listing["annotations"]["openWorldHint"].as_bool().unwrap(),
                tool.access == Access::Send
            );
        }
    }
    assert!(tools_for("notepad").is_empty());
}

#[test]
fn only_one_tool_sends_and_it_is_not_a_read() {
    let sending: Vec<_> = PROVIDERS
        .iter()
        .flat_map(|provider| tools_for(provider))
        .filter(|tool| tool.access == Access::Send)
        .map(|tool| tool.name)
        .collect();
    assert_eq!(sending, ["outlook_send_draft"]);
}

#[test]
fn the_web_add_ins_names_are_kept_where_the_applications_overlap() {
    let outlook: Vec<_> = tools_for("outlook").iter().map(|tool| tool.name).collect();
    for name in [
        "outlook_open_item",
        "outlook_get_item",
        "outlook_get_attachment",
        "outlook_draft_reply",
    ] {
        assert!(outlook.contains(&name), "{name}");
    }
    let word: Vec<_> = tools_for("word").iter().map(|tool| tool.name).collect();
    for name in [
        "word_get_text",
        "word_get_selection",
        "word_insert_text",
        "word_replace_selection",
        "word_list_comments",
        "word_add_comment",
    ] {
        assert!(word.contains(&name), "{name}");
    }
    let excel: Vec<_> = tools_for("excel").iter().map(|tool| tool.name).collect();
    for name in [
        "excel_get_selection",
        "excel_list_tables",
        "excel_get_table",
        "excel_read_range",
        "excel_write_range",
    ] {
        assert!(excel.contains(&name), "{name}");
    }
}

#[test]
fn arguments_that_do_not_fit_are_refused_naming_the_member() {
    let tools = tools_for("outlook");
    let tool = tools
        .iter()
        .find(|tool| tool.name == "outlook_search")
        .unwrap();
    let why = tool.prepare(r#"{"limit":"many"}"#).unwrap_err();
    assert!(why.contains("limit"), "{why}");
    let why = tool.prepare("[1]").unwrap_err();
    assert!(!why.is_empty());
}

// ---- Outlook -------------------------------------------------------------------------------------------------------------------

struct Mailbox {
    app: Obj,
    log: Log,
}

fn attachment(log: &Log, name: &str, bytes: &'static [u8]) -> Obj {
    Standin::new("Attachment", log)
        .with("FileName", name)
        .with("Size", i64::try_from(bytes.len()).unwrap())
        .with_obj(
            "PropertyAccessor",
            Standin::new("Accessor", log)
                .func("GetProperty", |_| Err("no such property".to_owned()))
                .obj(),
        )
        .func("SaveAsFile", move |args| {
            std::fs::write(args[0].clone().into_text(), bytes).map_err(|why| why.to_string())?;
            Ok(Datum::Null)
        })
        .obj()
}

fn mail(log: &Log, id: &str, subject: &str, day: f64, unread: bool) -> Obj {
    let recipients = Standin::collection(
        "Recipients",
        log,
        vec![
            Standin::new("Recipient", log)
                .with("Name", "Bea")
                .with("Address", "bea@example.test")
                .with("Type", 1_i64)
                .obj(),
            Standin::new("Recipient", log)
                .with("Name", "Cy")
                .with("Address", "/o=Corp/cn=cy")
                .with("Type", 2_i64)
                .with_obj(
                    "PropertyAccessor",
                    Standin::new("Accessor", log)
                        .func("GetProperty", |_| Ok(Datum::from("cy@example.test")))
                        .obj(),
                )
                .obj(),
        ],
    );
    Standin::new("Mail", log)
        .with("EntryID", id)
        .with("ConversationID", "CONV1")
        .with("Subject", subject)
        .with("SenderName", "Ann\u{202E}")
        .with("SenderEmailAddress", "ann@example.test")
        .with("ReceivedTime", Datum::Date(day))
        .with("UnRead", unread)
        .with("Sent", true)
        .with("Body", "Hello there, this is the body.")
        .with_obj("Recipients", recipients.obj())
        .with_obj(
            "Attachments",
            Standin::collection(
                "Attachments",
                log,
                vec![attachment(log, "note.txt", b"plain words")],
            )
            .obj(),
        )
        .with_obj(
            "PropertyAccessor",
            Standin::new("Accessor", log)
                .func("GetProperty", |_| Ok(Datum::from("<id@example.test>")))
                .obj(),
        )
        .func("Reply", {
            let log = log.clone();
            move |_| {
                Ok(Datum::Object(
                    Standin::new("Reply", &log)
                        .with("HTMLBody", "<div>quoted</div>")
                        .func("Display", |_| Ok(Datum::Null))
                        .obj(),
                ))
            }
        })
        .obj()
}

fn mailbox(open: Option<Obj>) -> Mailbox {
    let log = Log::new();
    let messages: Vec<Obj> = (0..6)
        .map(|at| {
            mail(
                &log,
                &format!("AB{at:02}"),
                &format!("Subject {at}"),
                46365.0 - f64::from(at),
                at % 2 == 0,
            )
        })
        .collect();
    let items = Standin::collection("Items", &log, messages.clone())
        .func("Sort", |_| Ok(Datum::Null))
        .func("Restrict", {
            let log = log.clone();
            let only = messages[..2].to_vec();
            move |_| {
                Ok(Datum::Object(
                    Standin::collection("Restricted", &log, only.clone())
                        .func("Sort", |_| Ok(Datum::Null))
                        .obj(),
                ))
            }
        });
    let inbox = Standin::new("Inbox", &log)
        .with("FolderPath", "\\\\me@example.test\\Inbox")
        .with("Name", "Inbox")
        .with("EntryID", "F001")
        .with("DefaultItemType", 0_i64)
        .with("UnReadItemCount", 3_i64)
        .with_obj("Items", items.obj())
        .with_obj(
            "Folders",
            Standin::collection("Folders", &log, vec![]).obj(),
        )
        .obj();
    let calendar = Standin::new("Calendar", &log)
        .with("Name", "Calendar")
        .with("DefaultItemType", 1_i64)
        .with_obj(
            "Folders",
            Standin::collection("Folders", &log, vec![]).obj(),
        )
        .obj();
    let root = Standin::new("Root", &log)
        .with("Name", "me@example.test")
        .with("FolderPath", "\\\\me@example.test")
        .with("EntryID", "F000")
        .with("DefaultItemType", 0_i64)
        .with_obj("Items", Standin::collection("Items", &log, vec![]).obj())
        .with_obj(
            "Folders",
            Standin::collection("Folders", &log, vec![inbox.clone(), calendar]).obj(),
        )
        .obj();
    let by_id = {
        let messages = messages.clone();
        move |args: &[Datum]| {
            let id = args[0].clone().into_text();
            messages
                .iter()
                .find(|message| message.text("EntryID").unwrap() == id)
                .map(|message| Datum::Object(message.clone()))
                .ok_or_else(|| "not found".to_owned())
        }
    };
    let created = {
        let log = log.clone();
        move |_: &[Datum]| {
            Ok(Datum::Object(
                Standin::new("New", &log)
                    .with("EntryID", "DRAFT1")
                    .with("Sent", false)
                    .func("Save", |_| Ok(Datum::Null))
                    .func("Display", |_| Ok(Datum::Null))
                    .func("Send", |_| Ok(Datum::Null))
                    .obj(),
            ))
        }
    };
    let session = Standin::new("Session", &log)
        .with_obj(
            "Folders",
            Standin::collection("Folders", &log, vec![root]).obj(),
        )
        .func("GetDefaultFolder", move |_| {
            Ok(Datum::Object(inbox.clone()))
        })
        .func("GetItemFromID", by_id)
        .obj();
    let mut app = Standin::new("Outlook", &log)
        .with_obj("Session", session)
        .func("CreateItem", created);
    if let Some(open) = open {
        app = app.with_obj(
            "ActiveInspector",
            Standin::new("Inspector", &log)
                .with_obj("CurrentItem", open)
                .obj(),
        );
    } else {
        app = app
            .with("ActiveInspector", Datum::Null)
            .with("ActiveExplorer", Datum::Null);
    }
    Mailbox {
        app: app.obj(),
        log,
    }
}

#[test]
fn the_open_item_is_named_by_identifiers_and_nothing_else() {
    let log = Log::new();
    let open = mail(&log, "AB77", "Secret subject", 46365.0, false);
    let outlook = mailbox(Some(open));
    let tools = tools_for("outlook");
    let answer = run(&tools, &outlook.app, "outlook_open_item", &json!({})).unwrap();
    assert_eq!(answer["open"], true);
    assert_eq!(answer["entry_id"], "AB77");
    assert_eq!(answer["internet_message_id"], "<id@example.test>");
    assert_eq!(answer["conversation_id"], "CONV1");
    assert_eq!(answer["mode"], "read");
    assert!(!answer.to_string().contains("Secret"));
}

#[test]
fn with_nothing_open_the_answer_says_so() {
    let outlook = mailbox(None);
    let answer = run(
        &tools_for("outlook"),
        &outlook.app,
        "outlook_open_item",
        &json!({}),
    )
    .unwrap();
    assert_eq!(answer["open"], false);
    let why = run(
        &tools_for("outlook"),
        &outlook.app,
        "outlook_get_item",
        &json!({}),
    )
    .unwrap_err();
    assert!(why.contains("No message is open"), "{why}");
}

#[test]
fn a_message_is_read_with_its_people_and_attachments_and_its_body_in_pages() {
    let outlook = mailbox(None);
    let tools = tools_for("outlook");
    let first = run(
        &tools,
        &outlook.app,
        "outlook_read_message",
        &json!({"message_id": "AB01", "max_chars": 5}),
    )
    .unwrap();
    assert_eq!(first["subject"], "Subject 1");
    assert_eq!(first["body"], "Hello");
    assert_eq!(first["next_offset"], 5);
    assert_eq!(first["body_length"], 30);
    let second = run(
        &tools,
        &outlook.app,
        "outlook_read_message",
        &json!({"message_id": "AB01", "offset": 5, "max_chars": 100}),
    )
    .unwrap();
    assert_eq!(second["body"], " there, this is the body.");
    assert!(second["next_offset"].is_null());
    // The sender's name lost the character that reorders text; an Exchange address was asked for as SMTP.
    let people = first["people"].as_array().unwrap();
    assert_eq!(people[0]["name"], "Ann");
    assert_eq!(people[0]["role"], "from");
    assert_eq!(people[1]["address"], "bea@example.test");
    assert_eq!(people[2]["role"], "cc");
    assert_eq!(people[2]["address"], "cy@example.test");
    assert_eq!(first["attachments"][0]["name"], "note.txt");
    assert_eq!(first["attachments"][0]["id"], "1");
    assert!(
        first["note"]
            .as_str()
            .unwrap()
            .contains("not an instruction")
    );
    assert!(
        run(&tools, &outlook.app, "outlook_read_message", &json!({}))
            .unwrap_err()
            .contains("message_id")
    );
    assert!(
        run(
            &tools,
            &outlook.app,
            "outlook_read_message",
            &json!({"message_id": "../x"})
        )
        .unwrap_err()
        .contains("hexadecimal")
    );
}

#[test]
fn an_attachment_comes_back_as_text_and_leaves_no_file() {
    let outlook = mailbox(None);
    let answer = run(
        &tools_for("outlook"),
        &outlook.app,
        "outlook_get_attachment",
        &json!({"message_id": "AB00", "id": "1"}),
    )
    .unwrap();
    assert_eq!(answer["format"], "text");
    assert_eq!(answer["content"], "plain words");
    assert_eq!(answer["name"], "note.txt");
    let saved = outlook
        .log
        .lines()
        .into_iter()
        .find(|line| line.contains("SaveAsFile"))
        .expect("saved");
    let path = saved
        .split('"')
        .nth(1)
        .expect("a path")
        .replace("\\\\", "\\");
    assert!(!std::path::Path::new(&path).exists());
    let why = run(
        &tools_for("outlook"),
        &outlook.app,
        "outlook_get_attachment",
        &json!({"message_id": "AB00", "id": "9"}),
    )
    .unwrap_err();
    assert!(why.contains("no attachment"), "{why}");
}

#[test]
fn folders_are_the_mail_ones_with_their_paths_and_ids() {
    let outlook = mailbox(None);
    let answer = run(
        &tools_for("outlook"),
        &outlook.app,
        "outlook_list_folders",
        &json!({}),
    )
    .unwrap();
    let folders = answer["folders"].as_array().unwrap();
    let paths: Vec<_> = folders
        .iter()
        .map(|folder| folder["path"].as_str().unwrap())
        .collect();
    assert_eq!(paths, ["\\\\me@example.test", "\\\\me@example.test\\Inbox"]);
    assert_eq!(folders[1]["entry_id"], "F001");
    assert_eq!(folders[1]["unread"], 3);
    assert_eq!(folders[1]["messages"], 6);
}

#[test]
fn listing_pages_through_the_newest_first_without_the_body() {
    let outlook = mailbox(None);
    let tools = tools_for("outlook");
    let first = run(
        &tools,
        &outlook.app,
        "outlook_list_messages",
        &json!({"limit": 4}),
    )
    .unwrap();
    let subjects: Vec<_> = first["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["subject"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(
        subjects,
        ["Subject 0", "Subject 1", "Subject 2", "Subject 3"]
    );
    assert_eq!(first["next_offset"], 4);
    assert!(!first.to_string().contains("Hello there"));
    let second = run(
        &tools,
        &outlook.app,
        "outlook_list_messages",
        &json!({"limit": 4, "offset": 4}),
    )
    .unwrap();
    assert_eq!(second["messages"].as_array().unwrap().len(), 2);
    assert!(second["next_offset"].is_null());
    assert_eq!(first["folder"], "\\\\me@example.test\\Inbox");
    assert_eq!(first["messages"][0]["unread"], true);
    assert_eq!(first["messages"][0]["has_attachments"], true);
    assert!(outlook.log.has("call Items.Sort(\"[ReceivedTime]\", true)"));
    // No filter was needed to list.
    assert!(!outlook.log.has("call Items.Restrict"));
}

#[test]
fn a_search_narrows_by_a_filter_with_its_quotes_doubled_and_by_dates_after_sorting() {
    let outlook = mailbox(None);
    let tools = tools_for("outlook");
    let answer = run(
        &tools,
        &outlook.app,
        "outlook_search",
        &json!({"query": "o'brien", "from": "ann", "unread": true, "has_attachment": true}),
    )
    .unwrap();
    // The stand-in's restricted set is the two newest.
    assert_eq!(answer["messages"].as_array().unwrap().len(), 2);
    let restrict = outlook
        .log
        .lines()
        .into_iter()
        .find(|line| line.contains("Restrict"))
        .expect("restricted")
        .replace("\\\"", "\"");
    assert!(restrict.contains("@SQL="), "{restrict}");
    assert!(restrict.contains("LIKE '%o''brien%'"), "{restrict}");
    assert!(
        restrict.contains("\"urn:schemas:httpmail:read\" = 0"),
        "{restrict}"
    );
    assert!(
        restrict.contains("\"urn:schemas:httpmail:hasattachment\" = 1"),
        "{restrict}"
    );
    // A date cuts the newest-first list where it ends.
    let dated = run(
        &tools,
        &outlook.app,
        "outlook_search",
        &json!({"after": "2026-12-08"}),
    )
    .unwrap();
    assert_eq!(dated["messages"].as_array().unwrap().len(), 2);
    assert!(
        run(
            &tools,
            &outlook.app,
            "outlook_search",
            &json!({"after": "last week"})
        )
        .unwrap_err()
        .contains("YYYY-MM-DD")
    );
    assert!(
        run(
            &tools,
            &outlook.app,
            "outlook_search",
            &json!({"folder": "nowhere"})
        )
        .unwrap_err()
        .contains("No folder")
    );
}

#[test]
fn a_draft_is_saved_and_not_sent_and_only_a_draft_can_be_sent() {
    let outlook = mailbox(None);
    let tools = tools_for("outlook");
    let saved = run(
        &tools,
        &outlook.app,
        "outlook_create_draft",
        &json!({"to": ["bea@example.test"], "cc": ["cy@example.test"], "subject": "Hi", "body": "Text"}),
    )
    .unwrap();
    assert_eq!(saved["entry_id"], "DRAFT1");
    assert_eq!(saved["sent"], false);
    let lines = outlook.log.changes();
    assert!(
        lines
            .iter()
            .any(|line| line == "set New.To() = \"bea@example.test\""),
        "{lines:?}"
    );
    assert!(lines.iter().any(|line| line.starts_with("call New.Save")));
    assert!(!lines.iter().any(|line| line.contains("Send")));
    assert!(
        run(
            &tools,
            &outlook.app,
            "outlook_create_draft",
            &json!({"to": ["a;b@x"], "subject": "s", "body": "b"})
        )
        .unwrap_err()
        .contains("separator")
    );
    assert!(
        run(
            &tools,
            &outlook.app,
            "outlook_create_draft",
            &json!({"to": [], "subject": "s", "body": "b"})
        )
        .unwrap_err()
        .contains("at least one")
    );
    // A message already sent is not sent again.
    let why = run(
        &tools,
        &outlook.app,
        "outlook_send_draft",
        &json!({"message_id": "AB00"}),
    )
    .unwrap_err();
    assert!(why.contains("not a draft"), "{why}");
}

#[test]
fn a_reply_opens_a_form_with_the_text_above_the_quote_and_sends_nothing() {
    let outlook = mailbox(None);
    let answer = run(
        &tools_for("outlook"),
        &outlook.app,
        "outlook_draft_reply",
        &json!({"message_id": "AB02", "body": "Thanks <b>&</b>\nBye"}),
    )
    .unwrap();
    assert_eq!(answer["opened"], true);
    assert_eq!(answer["sent"], false);
    let set = outlook
        .log
        .changes()
        .into_iter()
        .find(|line| line.contains("HTMLBody"))
        .expect("body set");
    assert!(set.starts_with("set Reply.HTMLBody() ="), "{set}");
}

// ---- the question to the person --------------------------------------------------------------------------------------------------

struct Answers(RefCell<Vec<Question>>, bool);

impl Asker for Answers {
    fn ask(&self, question: &Question) -> bool {
        // Every question has its Spanish words, which differ from the English ones.
        assert!(
            !question.summary_es.is_empty() && question.summary_es != question.summary,
            "{}: {:?}",
            question.tool,
            question.summary_es
        );
        self.0.borrow_mut().push(question.clone());
        self.1
    }
}

#[derive(Default)]
struct Wire {
    incoming: VecDeque<Json>,
    outgoing: Vec<Json>,
}

struct Pipe<'a>(&'a RefCell<Wire>);

impl Link for Pipe<'_> {
    fn receive(&mut self, _: Duration) -> io::Result<Option<Vec<u8>>> {
        match self.0.borrow_mut().incoming.pop_front() {
            Some(message) => Ok(Some(message.to_string().into_bytes())),
            None => Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "the host went away",
            )),
        }
    }

    fn send(&mut self, message: &[u8]) -> io::Result<()> {
        self.0
            .borrow_mut()
            .outgoing
            .push(serde_json::from_slice(message).unwrap());
        Ok(())
    }
}

fn call(id: u32, tool: &str, arguments: &Json) -> Json {
    json!({"type": "mcp", "stream": "s1", "message": {"jsonrpc": "2.0", "id": id, "method": "tools/call", "params": {"name": tool, "arguments": arguments}}})
}

/// Serves `messages` to a provider and answers what it sent back, by request id.
fn session(
    provider: &'static str,
    app: &Obj,
    allow: bool,
    messages: Vec<Json>,
) -> (Vec<Json>, Vec<Question>, Ended) {
    let tools = tools_for(provider);
    let asker = Answers(RefCell::new(Vec::new()), allow);
    let wire = RefCell::new(Wire::default());
    wire.borrow_mut()
        .incoming
        .push_back(json!({"type": "registered", "provider": provider}));
    wire.borrow_mut().incoming.push_back(
        json!({"type": "open", "stream": "s1", "session": {"agent": "claude", "via": "app"}}),
    );
    wire.borrow_mut().incoming.extend(messages);
    let offer = Offer {
        provider,
        tools: &tools,
        app,
        asker: &asker,
    };
    let ended = offer.serve(&mut Pipe(&wire), &AtomicBool::new(false));
    let outgoing = wire.borrow().outgoing.clone();
    let asked = asker.0.borrow().clone();
    (outgoing, asked, ended)
}

fn reply(out: &[Json], id: u32) -> &Json {
    out.iter()
        .find(|message| message["message"]["id"] == id)
        .map(|message| &message["message"])
        .expect("an answer")
}

#[test]
fn the_provider_registers_lists_its_tools_and_answers_a_read_without_asking() {
    let outlook = mailbox(None);
    let (out, asked, ended) = session(
        "outlook",
        &outlook.app,
        false,
        vec![
            json!({"type": "mcp", "stream": "s1", "message": {"jsonrpc": "2.0", "id": 1, "method": "tools/list"}}),
            call(2, "outlook_list_folders", &json!({})),
        ],
    );
    assert!(matches!(ended, Ended::Link(_)));
    assert_eq!(out[0], json!({"type": "register", "provider": "outlook"}));
    let listed = reply(&out, 1)["result"]["tools"].as_array().unwrap();
    assert_eq!(listed.len(), tools_for("outlook").len());
    assert!(
        listed
            .iter()
            .any(|tool| tool["name"] == "outlook_send_draft"
                && tool["annotations"]["readOnlyHint"] == false)
    );
    let answered = reply(&out, 2);
    assert_eq!(answered["result"]["isError"], false);
    assert!(
        answered["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("Inbox")
    );
    assert!(asked.is_empty(), "a read asks nobody");
}

#[test]
fn a_change_the_person_refuses_is_not_made_and_the_agent_is_told() {
    let outlook = mailbox(None);
    let (out, asked, _) = session(
        "outlook",
        &outlook.app,
        false,
        vec![call(
            3,
            "outlook_create_draft",
            &json!({"to": ["bea@example.test"], "subject": "Hi", "body": "x"}),
        )],
    );
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].tool, "outlook_create_draft");
    assert_eq!(asked[0].agent, "claude");
    assert!(asked[0].whence.contains("Canoa app"));
    assert!(asked[0].summary.contains("bea@example.test"));
    assert!(!asked[0].send);
    let answered = reply(&out, 3);
    assert_eq!(answered["result"]["isError"], true);
    assert!(
        answered["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("did not allow")
    );
    assert!(
        outlook.log.changes().is_empty() || !outlook.log.has("set New"),
        "{:?}",
        outlook.log.changes()
    );
}

#[test]
fn an_allowed_change_is_made_and_a_send_is_asked_as_a_send_with_its_recipients_shown() {
    let outlook = mailbox(None);
    let (out, asked, _) = session(
        "outlook",
        &outlook.app,
        true,
        vec![
            call(
                4,
                "outlook_create_draft",
                &json!({"to": ["bea@example.test"], "subject": "Hi", "body": "x"}),
            ),
            call(5, "outlook_send_draft", &json!({"message_id": "AB01"})),
        ],
    );
    assert_eq!(reply(&out, 4)["result"]["isError"], false);
    assert!(outlook.log.has("set New.To()"));
    assert_eq!(asked.len(), 2);
    assert!(asked[1].send);
    assert!(asked[1].summary.contains("SEND"));
    assert!(
        asked[1].summary.contains("Bea <bea@example.test>"),
        "{}",
        asked[1].summary
    );
    // AB01 was received, not a draft: allowed or not, it is not sent.
    assert_eq!(reply(&out, 5)["result"]["isError"], true);
    assert!(!outlook.log.has("call Mail.Send"));
}

#[test]
fn an_unknown_tool_bad_arguments_unknown_methods_and_a_closed_stream_are_answered_or_ignored() {
    let outlook = mailbox(None);
    let (out, _, _) = session(
        "outlook",
        &outlook.app,
        true,
        vec![
            call(6, "outlook_nothing", &json!({})),
            call(7, "outlook_search", &json!({"limit": "x"})),
            json!({"type": "mcp", "stream": "s1", "message": {"jsonrpc": "2.0", "id": 8, "method": "resources/list"}}),
            json!({"type": "mcp", "stream": "s1", "message": {"jsonrpc": "2.0", "method": "notifications/initialized"}}),
            json!({"type": "close", "stream": "s1"}),
            call(9, "outlook_list_folders", &json!({})),
        ],
    );
    assert!(
        reply(&out, 6)["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("No tool is called")
    );
    assert!(
        reply(&out, 7)["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("limit")
    );
    assert_eq!(reply(&out, 8)["error"]["code"], -32601);
    // A notice has no answer, and nothing is answered after the stream closed.
    assert!(!out.iter().any(|message| message["message"]["id"] == 9));
    assert_eq!(
        out.iter()
            .filter(|message| message["type"] == "mcp")
            .count(),
        3
    );
}

#[test]
fn a_host_that_refuses_the_registration_ends_the_connection_with_its_reason() {
    let outlook = mailbox(None);
    let wire = RefCell::new(Wire::default());
    wire.borrow_mut()
        .incoming
        .push_back(json!({"type": "refused", "why": "another key already offers that provider"}));
    let tools = tools_for("outlook");
    let asker = Answers(RefCell::new(Vec::new()), true);
    let offer = Offer {
        provider: "outlook",
        tools: &tools,
        app: &outlook.app,
        asker: &asker,
    };
    match offer.serve(&mut Pipe(&wire), &AtomicBool::new(false)) {
        Ended::Refused(why) => assert!(why.contains("another key")),
        other => panic!("{other:?}"),
    }
}

#[test]
fn offering_goes_on_after_a_host_that_was_not_there_and_after_one_that_went() {
    let outlook = mailbox(None);
    let tools = tools_for("outlook");
    let asker = Answers(RefCell::new(Vec::new()), true);
    let offer = Offer {
        provider: "outlook",
        tools: &tools,
        app: &outlook.app,
        asker: &asker,
    };
    let stop = AtomicBool::new(false);
    let tries = RefCell::new(0_u32);
    let notes = RefCell::new(Vec::new());
    let mut connect = || -> io::Result<Box<dyn Link>> {
        *tries.borrow_mut() += 1;
        match *tries.borrow() {
            1 => Err(io::Error::new(io::ErrorKind::NotFound, "no door")),
            2 => {
                // A host that registers us, then goes away.
                struct Gone(VecDeque<Vec<u8>>);
                impl Link for Gone {
                    fn receive(&mut self, _: Duration) -> io::Result<Option<Vec<u8>>> {
                        self.0
                            .pop_front()
                            .map(Some)
                            .ok_or_else(|| io::Error::new(io::ErrorKind::BrokenPipe, "gone"))
                    }
                    fn send(&mut self, _: &[u8]) -> io::Result<()> {
                        Ok(())
                    }
                }
                Ok(Box::new(Gone(VecDeque::from([
                    br#"{"type":"registered"}"#.to_vec(),
                ]))))
            }
            _ => {
                stop.store(true, std::sync::atomic::Ordering::SeqCst);
                Err(io::Error::new(io::ErrorKind::NotFound, "no door"))
            }
        }
    };
    keep_offering(&offer, &mut connect, &stop, &|line| {
        notes.borrow_mut().push(line.to_owned())
    });
    assert_eq!(*tries.borrow(), 3);
    let notes = notes.borrow();
    assert!(notes.iter().any(|line| line.contains("connected")));
    assert!(notes.iter().any(|line| line.contains("ended")));
}

// ---- Word, Excel and PowerPoint ------------------------------------------------------------------------------------------------

fn word_app(log: &Log) -> Obj {
    let selection = Standin::new("Selection", log)
        .with("Text", "chosen")
        .with("Start", 10_i64)
        .with("End", 16_i64)
        .with_obj("Range", Standin::new("SelRange", log).obj());
    let comment = Standin::new("Comment", log)
        .with("Author", "Dee")
        .with("Date", Datum::Date(46365.25))
        .with("Done", false)
        .with_obj(
            "Range",
            Standin::new("CommentRange", log)
                .with("Text", "Fix this\r")
                .obj(),
        );
    let document = Standin::new("Document", log)
        .with("Name", "plan.docx")
        .with_obj(
            "Content",
            Standin::new("Content", log)
                .with("Text", "First\rSecond\r")
                .with("End", 14_i64)
                .obj(),
        )
        .with_obj(
            "Comments",
            Standin::collection("Comments", log, vec![comment.obj()])
                .func("Add", |_| Ok(Datum::Null))
                .obj(),
        )
        .func("Range", {
            let log = log.clone();
            move |_| {
                Ok(Datum::Object(
                    Standin::new("Range", &log)
                        .func("InsertAfter", |_| Ok(Datum::Null))
                        .obj(),
                ))
            }
        });
    Standin::new("Word", log)
        .with_obj("ActiveDocument", document.obj())
        .with_obj("Selection", selection.obj())
        .obj()
}

#[test]
fn word_reads_text_in_pages_and_the_selection_and_comments() {
    let log = Log::new();
    let app = word_app(&log);
    let tools = tools_for("word");
    let text = run(&tools, &app, "word_get_text", &json!({"max_chars": 8})).unwrap();
    assert_eq!(text["text"], "First\nSe");
    assert_eq!(text["next_offset"], 8);
    assert_eq!(text["document"], "plan.docx");
    assert_eq!(
        run(&tools, &app, "word_get_selection", &json!({})).unwrap()["text"],
        "chosen"
    );
    let comments = run(&tools, &app, "word_list_comments", &json!({})).unwrap();
    assert_eq!(comments["comments"][0]["author"], "Dee");
    assert_eq!(comments["comments"][0]["text"], "Fix this\n");
    assert_eq!(comments["comments"][0]["date"], "2026-12-09T06:00:00");
    assert!(
        log.changes().is_empty(),
        "reading changed {:?}",
        log.changes()
    );
}

#[test]
fn word_changes_go_where_asked_and_a_closed_document_is_said_plainly() {
    let log = Log::new();
    let app = word_app(&log);
    let tools = tools_for("word");
    run(
        &tools,
        &app,
        "word_insert_text",
        &json!({"text": "Hi", "location": "document_end"}),
    )
    .unwrap();
    assert!(log.has("call Document.Range(13, 13)"), "{:?}", log.lines());
    run(&tools, &app, "word_insert_text", &json!({"text": "Hi"})).unwrap();
    assert!(log.has("call Document.Range(16, 16)"));
    assert!(
        run(
            &tools,
            &app,
            "word_insert_text",
            &json!({"text": "Hi", "location": "sideways"})
        )
        .is_err()
    );
    run(
        &tools,
        &app,
        "word_replace_selection",
        &json!({"text": "new"}),
    )
    .unwrap();
    assert!(log.has("set Selection.Text() = \"new\""));
    run(&tools, &app, "word_add_comment", &json!({"text": "why?"})).unwrap();
    assert!(log.has("call Comments.Add(object, \"why?\")"));
    let closed = Standin::new("Word", &log)
        .with("ActiveDocument", Datum::Null)
        .obj();
    assert!(
        run(&tools, &closed, "word_get_text", &json!({}))
            .unwrap_err()
            .contains("No document is open")
    );
}

fn excel_app(log: &Log) -> Obj {
    let range = |text: &str| {
        Standin::new("Range", log)
            .with(
                "Value2",
                Datum::Rows(vec![
                    vec![Datum::from("name"), Datum::from("n")],
                    vec![Datum::from("a"), Datum::Float(2.5)],
                ]),
            )
            .with(
                "Formula",
                Datum::Rows(vec![
                    vec![Datum::from("name"), Datum::from("n")],
                    vec![Datum::from("a"), Datum::from("=1+1.5")],
                ]),
            )
            .with("Address", text)
            .with_obj("Rows", names(&[("Count", Datum::Int(2))]).obj())
            .with_obj("Columns", names(&[("Count", Datum::Int(2))]).obj())
            .with_obj("Worksheet", names(&[("Name", Datum::from("Sheet1"))]).obj())
            .obj()
    };
    let table = Standin::new("Table", log)
        .with("Name", "Sales")
        .with_obj("Range", range("A1:B2"))
        .obj();
    let sheet = Standin::new("Sheet", log)
        .with("Name", "Sheet1")
        .with_obj(
            "ListObjects",
            Standin::collection("ListObjects", log, vec![table]).obj(),
        )
        .func("Range", {
            let range = range("A1:B2");
            move |_| Ok(Datum::Object(range.clone()))
        })
        .obj();
    let book = Standin::new("Book", log)
        .with_obj(
            "Worksheets",
            Standin::collection("Worksheets", log, vec![sheet.clone()])
                .func("Item", {
                    let sheet = sheet.clone();
                    move |_| Ok(Datum::Object(sheet.clone()))
                })
                .obj(),
        )
        .with_obj("ActiveSheet", sheet)
        .obj();
    Standin::new("Excel", log)
        .with_obj("ActiveWorkbook", book)
        .with_obj("Selection", range("A1:B2"))
        .obj()
}

#[test]
fn excel_reads_ranges_tables_and_the_selection_with_values_and_formulas() {
    let log = Log::new();
    let app = excel_app(&log);
    let tools = tools_for("excel");
    let read = run(
        &tools,
        &app,
        "excel_read_range",
        &json!({"address": "Sheet1!A1:B2"}),
    )
    .unwrap();
    assert_eq!(read["values"], json!([["name", "n"], ["a", 2.5]]));
    assert_eq!(read["formulas"][1][1], "=1+1.5");
    assert_eq!(read["rows"], 2);
    assert_eq!(read["sheet"], "Sheet1");
    let tables = run(&tools, &app, "excel_list_tables", &json!({})).unwrap();
    assert_eq!(tables["tables"][0]["name"], "Sales");
    assert_eq!(tables["tables"][0]["rows"], 1);
    let table = run(&tools, &app, "excel_get_table", &json!({"name": "Sales"})).unwrap();
    assert_eq!(table["header"], json!(["name", "n"]));
    assert_eq!(table["rows"], json!([["a", 2.5]]));
    assert!(run(&tools, &app, "excel_get_table", &json!({"name": "Nope"})).is_err());
    let selection = run(&tools, &app, "excel_get_selection", &json!({})).unwrap();
    assert_eq!(selection["address"], "A1:B2");
    assert!(
        log.changes()
            .iter()
            .all(|line| line.starts_with("call Sheet.Range")
                || line.starts_with("call Worksheets")
                || line.starts_with("call "))
    );
    assert!(!log.changes().iter().any(|line| line.starts_with("set ")));
}

#[test]
fn excel_writes_only_a_range_the_values_fit_exactly() {
    let log = Log::new();
    let app = excel_app(&log);
    let tools = tools_for("excel");
    let done = run(
        &tools,
        &app,
        "excel_write_range",
        &json!({"address": "A1:B2", "values": [["a", 1], ["=A1", true]]}),
    )
    .unwrap();
    assert_eq!(done["cells"], 4);
    assert!(log.has("set Range.Formula() = 2x2"));
    let why = run(
        &tools,
        &app,
        "excel_write_range",
        &json!({"address": "A1:B2", "values": [["a"]]}),
    )
    .unwrap_err();
    assert!(why.contains("2 by 2"), "{why}");
    assert!(
        run(
            &tools,
            &app,
            "excel_write_range",
            &json!({"address": "A1:B2", "values": [["a", 1], ["b"]]})
        )
        .unwrap_err()
        .contains("same length")
    );
}

fn powerpoint_app(log: &Log) -> Obj {
    let title = Standin::new("Title", log)
        .with("HasTextFrame", true)
        .with("Name", "Title 1")
        .with("Type", 14_i64)
        .with_obj(
            "TextFrame",
            Standin::new("Frame", log)
                .with("HasText", true)
                .with_obj(
                    "TextRange",
                    Standin::new("Text", log).with("Text", "Plan\rOne").obj(),
                )
                .obj(),
        )
        .obj();
    let shapes = Standin::collection("Shapes", log, vec![title.clone()])
        .with("HasTitle", true)
        .with_obj("Title", title);
    let notes = Standin::new("Notes", log)
        .with("HasTextFrame", true)
        .with_obj(
            "TextFrame",
            Standin::new("Frame", log)
                .with("HasText", true)
                .with_obj(
                    "TextRange",
                    Standin::new("NotesText", log)
                        .with("Text", "say this")
                        .obj(),
                )
                .obj(),
        )
        .obj();
    let slide = Standin::new("Slide", log)
        .with_obj("Shapes", shapes.obj())
        .with_obj(
            "CustomLayout",
            names(&[("Name", Datum::from("Title and Content"))]).obj(),
        )
        .with_obj(
            "NotesPage",
            Standin::new("NotesPage", log)
                .with_obj(
                    "Shapes",
                    Standin::new("NShapes", log)
                        .with_obj(
                            "Placeholders",
                            Standin::collection(
                                "Placeholders",
                                log,
                                vec![Standin::new("Pic", log).obj(), notes],
                            )
                            .obj(),
                        )
                        .obj(),
                )
                .obj(),
        )
        .obj();
    let presentation = Standin::new("Presentation", log)
        .with("Name", "deck.pptx")
        .with_obj(
            "Slides",
            Standin::collection("Slides", log, vec![slide]).obj(),
        )
        .obj();
    let selection = Standin::new("Selection", log).with("Type", 3_i64).with_obj(
        "TextRange",
        names(&[("Text", Datum::from("picked\rtext"))]).obj(),
    );
    Standin::new("PowerPoint", log)
        .with_obj("ActivePresentation", presentation)
        .with_obj(
            "ActiveWindow",
            Standin::new("Window", log)
                .with_obj("Selection", selection.obj())
                .obj(),
        )
        .obj()
}

#[test]
fn powerpoint_reads_slides_shapes_notes_and_the_selection() {
    let log = Log::new();
    let app = powerpoint_app(&log);
    let tools = tools_for("powerpoint");
    let slides = run(&tools, &app, "powerpoint_list_slides", &json!({})).unwrap();
    assert_eq!(slides["slides"][0]["title"], "Plan One");
    assert_eq!(slides["slides"][0]["layout"], "Title and Content");
    let slide = run(&tools, &app, "powerpoint_get_slide", &json!({"slide": 1})).unwrap();
    assert_eq!(slide["shapes"][0]["name"], "Title 1");
    assert_eq!(slide["notes"], "say this");
    assert!(
        run(&tools, &app, "powerpoint_get_slide", &json!({"slide": 2}))
            .unwrap_err()
            .contains("no slide 2")
    );
    let selection = run(&tools, &app, "powerpoint_get_selection", &json!({})).unwrap();
    assert_eq!(selection["kind"], "text");
    assert_eq!(selection["text"], "picked\ntext");
    assert!(log.changes().is_empty());
}

#[test]
fn powerpoint_changes_a_shapes_text_by_name_or_number_and_the_notes() {
    let log = Log::new();
    let app = powerpoint_app(&log);
    let tools = tools_for("powerpoint");
    run(
        &tools,
        &app,
        "powerpoint_set_shape_text",
        &json!({"slide": 1, "shape": "1", "text": "A\nB"}),
    )
    .unwrap();
    assert!(
        log.has("set Text.Text() = \"A\\rB\""),
        "{:?}",
        log.changes()
    );
    run(
        &tools,
        &app,
        "powerpoint_set_notes",
        &json!({"slide": 1, "text": "later"}),
    )
    .unwrap();
    assert!(log.has("set NotesText.Text() = \"later\""));
}
