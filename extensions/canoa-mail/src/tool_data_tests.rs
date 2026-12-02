//! The tools' schemas as the agent reads them, and what a wrong-typed argument is told.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

use canoa::session_service::{SessionService as _, ToolCall};
use serde_json::{Value, json};

use crate::service::MailService;
use crate::tool_data::{
    ArchiveArgs, DraftArgs, ListArgs, MoveArgs, ReadArgs, RelatedArgs, SearchArgs, UpdateArgs,
};

fn schema_of(tool: &str) -> Value {
    let info = MailService
        .describe()
        .expect("describes")
        .tools
        .into_iter()
        .find(|info| info.name == tool)
        .expect("a tool of that name");
    serde_json::from_str(&info.input_schema).expect("JSON")
}

/// The member names, sorted: whether a map keeps its order depends on what else is built with it.
fn keys(value: &Value) -> Vec<&str> {
    let mut keys: Vec<&str> = value
        .as_object()
        .expect("an object")
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    keys
}

/// The members and the required list each tool's hand-written schema had: the agent reads the same call.
#[test]
fn each_schema_names_the_members_the_hand_written_one_did() {
    let expected: [(&str, &[&str], &[&str]); 8] = [
        ("mail_list", &["account"], &[]),
        (
            "mail_search",
            &[
                "account",
                "after",
                "before",
                "flagged",
                "folder",
                "from",
                "has_attachment",
                "limit",
                "offset",
                "query",
                "subject",
                "to",
                "unread",
            ],
            &[],
        ),
        (
            "mail_read",
            &[
                "account",
                "id",
                "item_id",
                "max_chars",
                "message_id",
                "thread",
            ],
            &[],
        ),
        (
            "mail_related",
            &["account", "id", "item_id", "limit", "message_id"],
            &[],
        ),
        (
            "mail_draft",
            &[
                "account",
                "bcc",
                "body",
                "cc",
                "reply_all",
                "reply_to",
                "subject",
                "to",
            ],
            &["body"],
        ),
        ("mail_move", &["folder", "ids"], &["ids", "folder"]),
        ("mail_archive", &["ids"], &["ids"]),
        (
            "mail_update",
            &["add_categories", "flag", "ids", "read", "remove_categories"],
            &["ids"],
        ),
    ];
    for (tool, properties, required) in expected {
        let schema = schema_of(tool);
        assert_eq!(schema["type"], "object", "{tool}");
        assert_eq!(schema["additionalProperties"], false, "{tool}");
        assert_eq!(keys(&schema["properties"]), properties, "{tool}");
        let wanted: Vec<&str> = schema["required"]
            .as_array()
            .map(|list| list.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        assert_eq!(wanted, required, "{tool}");
    }
}

/// The bounds, the lists' sizes and the follow-up flag's three words, which the agent reads to make a valid call.
#[test]
fn the_bounds_and_choices_of_the_hand_written_schemas_are_kept() {
    let search = schema_of("mail_search");
    let limit = &search["properties"]["limit"];
    assert_eq!(
        (&limit["minimum"], &limit["maximum"]),
        (&json!(1), &json!(100))
    );
    assert_eq!(limit["description"], "Default 25.");
    assert_eq!(search["properties"]["offset"]["minimum"], 0);
    let read = schema_of("mail_read");
    let chars = &read["properties"]["max_chars"];
    assert_eq!(
        (&chars["minimum"], &chars["maximum"]),
        (&json!(100), &json!(200_000))
    );
    for tool in ["mail_move", "mail_archive", "mail_update"] {
        let ids = &schema_of(tool)["properties"]["ids"];
        assert_eq!(ids["type"], "array", "{tool}");
        assert_eq!(ids["items"]["type"], "string", "{tool}");
        assert_eq!(
            (&ids["minItems"], &ids["maxItems"]),
            (&json!(1), &json!(50)),
            "{tool}"
        );
    }
    let flag = &schema_of("mail_update")["properties"]["flag"];
    assert!(
        flag.to_string()
            .contains(r#""enum":["flagged","complete","none"]"#),
        "{flag}"
    );
    assert_eq!(
        schema_of("mail_list")["properties"]["account"]["description"],
        "The mail account's name from mail_list. Optional when there is only one."
    );
}

/// A call with `args` for `tool` is read as `A`: the refusal, or nothing.
fn refusal<A: coqui_acp_api::guatiao::FromValue>(tool: &str, args: &Value) -> Option<String> {
    ToolCall::new(tool, args.to_string()).arguments::<A>().err()
}

#[test]
fn a_wrong_typed_argument_is_refused_naming_the_field() {
    let cases: [(&str, Value, &str, Option<String>); 8] = [
        (
            "mail_list",
            json!({"account": 7}),
            "account",
            refusal::<ListArgs>("mail_list", &json!({"account": 7})),
        ),
        (
            "mail_search",
            json!({"limit": "many"}),
            "limit",
            refusal::<SearchArgs>("mail_search", &json!({"limit": "many"})),
        ),
        (
            "mail_read",
            json!({"id": "a:b", "thread": "yes"}),
            "thread",
            refusal::<ReadArgs>("mail_read", &json!({"id": "a:b", "thread": "yes"})),
        ),
        (
            "mail_related",
            json!({"id": "a:b", "limit": 500}),
            "limit",
            refusal::<RelatedArgs>("mail_related", &json!({"id": "a:b", "limit": 500})),
        ),
        (
            "mail_draft",
            json!({"body": 3}),
            "body",
            refusal::<DraftArgs>("mail_draft", &json!({"body": 3})),
        ),
        (
            "mail_move",
            json!({"ids": ["a:b"], "folder": ["inbox"]}),
            "folder",
            refusal::<MoveArgs>("mail_move", &json!({"ids": ["a:b"], "folder": ["inbox"]})),
        ),
        (
            "mail_archive",
            json!({"ids": [1, 2]}),
            "ids",
            refusal::<ArchiveArgs>("mail_archive", &json!({"ids": [1, 2]})),
        ),
        (
            "mail_update",
            json!({"ids": ["a:b"], "flag": "urgent"}),
            "flag",
            refusal::<UpdateArgs>("mail_update", &json!({"ids": ["a:b"], "flag": "urgent"})),
        ),
    ];
    for (tool, args, field, refused) in cases {
        let why = refused.unwrap_or_else(|| panic!("{tool} {args} was read"));
        assert!(why.contains(field), "{tool} {args}: {why}");
        assert!(why.contains(tool), "{tool} says which tool: {why}");
    }
}

#[test]
fn a_text_stands_for_a_list_of_one_and_blank_text_says_nothing() {
    let call = ToolCall::new("mail_archive", json!({"ids": "work:a"}).to_string());
    assert_eq!(
        call.arguments::<ArchiveArgs>().expect("read").ids.0,
        ["work:a"]
    );
    let draft = ToolCall::new(
        "mail_draft",
        json!({"to": "me@example.test", "body": "hi", "subject": null}).to_string(),
    )
    .arguments::<DraftArgs>()
    .expect("read");
    assert_eq!(draft.to.expect("a list").0, ["me@example.test"]);
    assert_eq!(draft.subject, None);
    let empty = ToolCall::new("mail_list", "")
        .arguments::<ListArgs>()
        .expect("blank is {}");
    assert_eq!(empty.account, None);
}
