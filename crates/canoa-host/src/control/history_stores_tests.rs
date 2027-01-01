//! The places sessions are kept: listing them, trying a draft, copying between them and deleting, in temporary folders.
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use canoa::history_store::Cell;
use coqui_acp_history::{Document, Header, Line, Origin, Stop, StopReason};

use super::moves::Moves;
use super::*;
use crate::config::{HistoryConfig, HistoryStoreEntry};
use crate::history::Store;

const ONE: &str = "0f8fad5b-d9cb-469f-a165-70867728950e";
const TWO: &str = "1f8fad5b-d9cb-469f-a165-70867728950e";

struct Tree(PathBuf);

impl Tree {
    fn new(name: &str) -> Self {
        let root = crate::test_isolation::temp_dir()
            .join(format!("canoa-places-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("a folder");
        Self(root)
    }

    fn at(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn entry(provider: &str, settings: &Value) -> HistoryStoreEntry {
    HistoryStoreEntry {
        origin: None,
        provider: Some(provider.to_owned()),
        settings: <guatiao::Map as guatiao::FromValue>::from_value(
            &guatiao_serde::from_serde(settings.clone()).expect("a value"),
        )
        .expect("a table"),
        enabled: true,
    }
}

fn said(id: &str, word: &str) -> Document {
    let mut doc = Document::new(Header::new(id, Origin::new("claude")));
    doc.lines
        .push(Line::prompt(vec![json!({"type": "text", "text": word})]));
    doc.lines.push(Line::update(
        json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": format!("re {word}")}}),
    ));
    doc.lines
        .push(Line::turn_end(Stop::Acp(StopReason::EndTurn)));
    doc
}

/// A control over a primary store of its own with two sessions, and a second sqlite file and a folder of session files as places
/// the configuration names.
fn control(tree: &Tree) -> (Control, Arc<Store>) {
    let config = HistoryConfig {
        store: Some("local".to_owned()),
        stores: BTreeMap::from([
            (
                "local".to_owned(),
                entry("sqlite", &json!({"path": tree.at("local.sqlite3")})),
            ),
            (
                "backup".to_owned(),
                entry("sqlite", &json!({"path": tree.at("backup.sqlite3")})),
            ),
            (
                "folder".to_owned(),
                entry("history_files", &json!({"path": tree.at("files")})),
            ),
        ]),
        ..HistoryConfig::default()
    };
    let store = Arc::new(Store::open(Some(tree.at("home")), config));
    store
        .seed("Claude", "one", &said(ONE, "alpha"))
        .expect("seeded");
    store
        .seed("Claude", "two", &said(TWO, "beta"))
        .expect("seeded");
    let control = Control::open(
        None,
        DEFAULT_MAX_RECORDS,
        DEFAULT_MAX_RECORD_BYTES,
        Vec::new(),
    )
    .expect("opens")
    .with_history(Moves {
        store: Arc::clone(&store),
        targets: BTreeMap::new(),
        homes: super::import::Homes::default(),
    });
    (control, store)
}

fn ask(control: &Control, method: &str, params: Value) -> Value {
    let line =
        serde_json::to_vec(&json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}))
            .expect("encodes");
    serde_json::from_slice(&control.handle(&Caller::Owner, &line).expect("answered")).expect("JSON")
}

fn named<'a>(answer: &'a Value, name: &str) -> &'a Value {
    answer["result"]["stores"]
        .as_array()
        .expect("a list")
        .iter()
        .find(|store| store["name"] == name)
        .unwrap_or_else(|| panic!("no store {name}: {answer}"))
}

fn files_in(folder: &Path) -> usize {
    fs::read_dir(folder).map_or(0, |entries| {
        entries
            .flatten()
            .filter(|each| each.path().extension().is_some_and(|ext| ext == "jsonl"))
            .count()
    })
}

#[test]
fn the_stores_are_listed_with_the_primary_first_and_the_providers_that_could_be_one() {
    let tree = Tree::new("list");
    let (control, _store) = control(&tree);
    let answer = ask(&control, "history/stores", json!({}));
    assert_eq!(answer["result"]["primary"], "local", "{answer}");
    let local = named(&answer, "local");
    assert_eq!(
        (local["primary"].clone(), local["status"].clone()),
        (json!(true), json!("open"))
    );
    assert_eq!(local["sessions"], 2, "{answer}");
    assert_eq!(local["access"], "read_write");
    assert!(
        local["location"]
            .as_str()
            .is_some_and(|text| !text.is_empty())
    );
    // A place that was never written to has nothing to open yet, and says so rather than creating itself.
    let backup = named(&answer, "backup");
    assert_eq!(backup["status"], "unavailable", "{answer}");
    assert!(!tree.at("backup.sqlite3").exists());
    let providers: Vec<&str> = answer["result"]["providers"]
        .as_array()
        .expect("providers")
        .iter()
        .filter_map(|provider| provider["id"].as_str())
        .collect();
    assert!(
        providers.contains(&"sqlite") && providers.contains(&"history_files"),
        "{providers:?}"
    );
}

#[test]
fn a_draft_is_tried_with_a_sample_session_and_leaves_none_behind() {
    let tree = Tree::new("test");
    let (control, _store) = control(&tree);
    let draft = tree.at("draft.sqlite3");
    let tried = ask(
        &control,
        "history/test",
        json!({"provider": "sqlite", "settings": {"path": draft}}),
    );
    assert_eq!(tried["result"]["ok"], true, "{tried}");
    assert_eq!(tried["result"]["created_schema"], true);
    assert_eq!(
        tried["result"]["sessions"], 0,
        "the sample is taken out again: {tried}"
    );
    assert!(tried["result"]["millis"].is_u64());
    let again = ask(
        &control,
        "history/test",
        json!({"provider": "sqlite", "settings": {"path": draft}}),
    );
    assert_eq!(again["result"]["created_schema"], false, "{again}");
    // A configured store is tried by its name.
    let by_name = ask(&control, "history/test", json!({"name": "backup"}));
    assert_eq!(by_name["result"]["ok"], true, "{by_name}");
    // A provider nobody offers, and a path that cannot be a database, fail with a reason and change nothing.
    let none = ask(&control, "history/test", json!({"provider": "postgres"}));
    assert_eq!(none["result"]["ok"], false, "{none}");
    assert!(
        none["result"]["why"]
            .as_str()
            .is_some_and(|why| why.contains("postgres"))
    );
    let bad = ask(
        &control,
        "history/test",
        json!({"provider": "sqlite", "settings": {"path": tree.at("local.sqlite3").join("inside")}}),
    );
    assert_eq!(bad["result"]["ok"], false, "{bad}");
}

#[test]
fn sessions_are_copied_between_stores_whole_and_a_second_copy_skips_them() {
    let tree = Tree::new("copy");
    let (control, _store) = control(&tree);
    let dry = ask(
        &control,
        "history/copy",
        json!({"from": "local", "to": "backup", "dry_run": true}),
    );
    assert_eq!(
        dry["result"]["imported"].as_array().map(Vec::len),
        Some(2),
        "{dry}"
    );
    assert!(
        !tree.at("backup.sqlite3").exists(),
        "a dry run writes nothing"
    );

    let copied = ask(
        &control,
        "history/copy",
        json!({"from": "local", "to": "backup"}),
    );
    assert_eq!(
        copied["result"]["imported"].as_array().map(Vec::len),
        Some(2),
        "{copied}"
    );
    assert_eq!(copied["result"]["failed"], json!([]), "{copied}");
    let listed = ask(&control, "history/stores", json!({}));
    assert_eq!(named(&listed, "backup")["sessions"], 2, "{listed}");

    let again = ask(
        &control,
        "history/copy",
        json!({"from": "local", "to": "backup"}),
    );
    assert_eq!(again["result"]["imported"], json!([]), "{again}");
    assert_eq!(
        again["result"]["skipped"].as_array().map(Vec::len),
        Some(2),
        "{again}"
    );
    let replaced = ask(
        &control,
        "history/copy",
        json!({"from": "local", "to": "backup", "on_conflict": "replace", "sessions": [ONE]}),
    );
    assert_eq!(
        replaced["result"]["imported"].as_array().map(Vec::len),
        Some(1),
        "{replaced}"
    );
    let listed = ask(&control, "history/stores", json!({}));
    assert_eq!(
        named(&listed, "backup")["sessions"],
        2,
        "replacing does not add a row: {listed}"
    );
    let failing = ask(
        &control,
        "history/copy",
        json!({"from": "local", "to": "backup", "on_conflict": "fail"}),
    );
    assert_eq!(failing["error"]["code"], REFUSED, "{failing}");

    // The same sessions, written out as files in the standard format and read back from there into a third place.
    let files = ask(
        &control,
        "history/copy",
        json!({"from": "backup", "to": "folder"}),
    );
    assert_eq!(
        files["result"]["imported"].as_array().map(Vec::len),
        Some(2),
        "{files}"
    );
    assert_eq!(files_in(&tree.at("files")), 2);
    let text = fs::read_to_string(tree.at("files").join(format!("{ONE}.jsonl"))).expect("a file");
    assert!(text.contains("re alpha"), "{text}");
}

#[test]
fn copying_into_a_place_that_cannot_be_written_or_from_itself_is_refused() {
    let tree = Tree::new("refused");
    let (control, _store) = control(&tree);
    for params in [
        json!({"from": "local", "to": "local"}),
        json!({"from": "local", "to": "nowhere"}),
        json!({"from": "nowhere", "to": "backup"}),
    ] {
        let answer = ask(&control, "history/copy", params.clone());
        assert_eq!(answer["error"]["code"], REFUSED, "{params}: {answer}");
    }
    for params in [
        json!({"from": "local"}),
        json!({"from": "local", "to": "backup", "on_conflict": "overwrite"}),
        json!({"from": "local", "to": "backup", "sessions": "all"}),
        json!({"from": "local", "to": "backup", "dry_run": "yes"}),
    ] {
        let answer = ask(&control, "history/copy", params.clone());
        assert_eq!(answer["error"]["code"], BAD_PARAMS, "{params}: {answer}");
    }
    assert!(
        !tree.at("backup.sqlite3").exists(),
        "a refused copy makes nothing"
    );
}

#[test]
fn deleting_removes_a_session_and_what_hangs_off_it() {
    let tree = Tree::new("delete");
    let (control, store) = control(&tree);
    let done = ask(
        &control,
        "history/delete",
        json!({"sessions": [ONE, "no-such-session"]}),
    );
    assert_eq!(done["result"]["deleted"], json!([ONE]), "{done}");
    assert_eq!(done["result"]["missing"], json!(["no-such-session"]));
    assert!(store.load("Claude", "one").is_err());
    assert!(
        store.load("Claude", "two").is_ok(),
        "the other is untouched"
    );
    let listed = ask(&control, "history/stores", json!({}));
    assert_eq!(named(&listed, "local")["sessions"], 1, "{listed}");
    assert_eq!(
        named(&listed, "local")["rows"]["events"],
        3,
        "the lines of the other session stay: {listed}"
    );
    // The limits count what is left, so a new session fits where the deleted one was.
    store
        .seed("Claude", "one", &said(ONE, "alpha"))
        .expect("room again");
    let none = ask(&control, "history/delete", json!({}));
    assert_eq!(none["error"]["code"], BAD_PARAMS, "{none}");
}

#[test]
fn the_places_are_the_persons_alone() {
    let tree = Tree::new("owner");
    let (control, _store) = control(&tree);
    let key = Caller::Peer {
        id: "k".to_owned(),
        grants: [Grant::LedgerRead, Grant::LedgerWrite, Grant::Worktree]
            .into_iter()
            .collect(),
        own: false,
    };
    for method in [
        "history/stores",
        "history/test",
        "history/copy",
        "history/delete",
    ] {
        let line =
            serde_json::to_vec(&json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": {}}))
                .expect("encodes");
        let answer: Value =
            serde_json::from_slice(&control.handle(&key, &line).expect("answered")).expect("JSON");
        assert_eq!(answer["error"]["code"], DENIED, "{method}: {answer}");
    }
}

#[test]
fn the_sessions_of_a_store_are_listed_by_title_and_never_by_what_was_said() {
    let tree = Tree::new("sessions");
    let (control, _store) = control(&tree);
    let all = ask(&control, "history/sessions", json!({}));
    let listed = all["result"]["sessions"].as_array().expect("a list");
    assert_eq!(listed.len(), 2, "{all}");
    assert!(
        listed
            .iter()
            .any(|each| each["id"] == ONE && each["entry"] == "Claude" && each["session"] == "one")
    );
    assert!(
        !all.to_string().contains("re alpha"),
        "a listing is titles and counts: {all}"
    );
    let paged = ask(&control, "history/sessions", json!({"limit": 1}));
    assert_eq!(
        paged["result"]["sessions"].as_array().map(Vec::len),
        Some(1)
    );
    assert!(paged["result"]["next"].is_string(), "{paged}");
    let none = ask(
        &control,
        "history/sessions",
        json!({"text": "no such title"}),
    );
    assert_eq!(none["result"]["sessions"], json!([]), "{none}");
    for params in [
        json!({"limit": 0}),
        json!({"limit": 1000}),
        json!({"store": 3}),
    ] {
        let answer = ask(&control, "history/sessions", params.clone());
        assert_eq!(answer["error"]["code"], BAD_PARAMS, "{params}: {answer}");
    }
}

#[test]
fn a_draft_is_a_place_to_copy_into_before_it_is_chosen() {
    let tree = Tree::new("draft");
    let (control, _store) = control(&tree);
    let draft = json!({"provider": "sqlite", "settings": {"path": tree.at("elsewhere.sqlite3")}});
    let copied = ask(
        &control,
        "history/copy",
        json!({"from": "local", "to": draft}),
    );
    assert_eq!(
        copied["result"]["imported"].as_array().map(Vec::len),
        Some(2),
        "{copied}"
    );
    assert!(tree.at("elsewhere.sqlite3").exists());
    let listed = ask(
        &control,
        "history/sessions",
        json!({"store": {"provider": "sqlite", "settings": {"path": tree.at("elsewhere.sqlite3")}}}),
    );
    assert_eq!(
        listed["result"]["sessions"].as_array().map(Vec::len),
        Some(2),
        "{listed}"
    );
    // A draft is saved nowhere: the store listing does not know it. It holds the three entries of the configuration and the adapter
    // no entry names (the folder of tables), which every host carries.
    let stores = ask(&control, "history/stores", json!({}));
    let names: Vec<&str> = stores["result"]["stores"]
        .as_array()
        .expect("a list")
        .iter()
        .filter_map(|store| store["name"].as_str())
        .collect();
    assert_eq!(names, ["local", "backup", "folder", "jsonl"], "{stores}");
}

const THREE: &str = "2f8fad5b-d9cb-469f-a165-70867728950e";

/// A session with a prompt that embeds an image of `bytes`.
fn with_image(id: &str, bytes: &[u8]) -> Document {
    let mut doc = said(id, "look");
    doc.lines.insert(
        0,
        Line::prompt(vec![
            json!({"type": "text", "text": "what is this"}),
            json!({"type": "image", "mimeType": "image/png", "data": data_encoding::BASE64.encode(bytes)}),
        ]),
    );
    doc.lines
        .insert(1, Line::turn_end(Stop::Acp(StopReason::EndTurn)));
    doc
}

/// The attachments rows of the sqlite file `path`: digest, size and whether the bytes are held.
fn attachments_in(path: &Path) -> Vec<(String, i64, bool)> {
    use canoa::history_store::{HistoryDb as _, OpenRequest, Select};
    let mut request = OpenRequest::new(json!({"path": path}).to_string(), "unused");
    request.create = false;
    let options = canoa_sqlite::options(&request).expect("options");
    let db = canoa_sqlite::SqliteDb::open(&options).expect("opened");
    let rows = db.select(Select::new("attachments", 100)).expect("rows");
    (0..rows.rows.len())
        .map(|at| {
            (
                rows.get(at, "sha256")
                    .and_then(Cell::as_text)
                    .unwrap_or_default()
                    .to_owned(),
                rows.get(at, "bytes").and_then(Cell::as_int).unwrap_or(0),
                rows.get(at, "data").is_some_and(|cell| !cell.is_null()),
            )
        })
        .collect()
}

#[test]
fn a_large_block_is_kept_once_by_digest_and_copied_with_its_bytes_or_by_digest_alone() {
    let tree = Tree::new("attachments");
    let (control, store) = control(&tree);
    let bytes: Vec<u8> = (0..100_000_u32).map(|n| (n % 241) as u8).collect();
    store
        .seed("Claude", "three", &with_image(THREE, &bytes))
        .expect("seeded");
    let held = attachments_in(&tree.at("local.sqlite3"));
    assert_eq!(held.len(), 1, "{held:?}");
    assert_eq!((held[0].1, held[0].2), (100_000, true));

    // Read back, the session has its bytes again; asked for by digest it names them and carries none.
    let whole = ask(
        &control,
        "history/export",
        json!({"entry": "Claude", "session": "three", "max_bytes": 4_194_304}),
    );
    let text = whole["result"]["text"].as_str().expect("text");
    assert!(
        text.len() > 130_000,
        "the bytes are back in: {}",
        text.len()
    );
    let by_digest = ask(
        &control,
        "history/export",
        json!({"entry": "Claude", "session": "three", "attachments": "digest"}),
    );
    let text = by_digest["result"]["text"].as_str().expect("text");
    assert!(text.len() < 5_000, "{}", text.len());
    assert!(text.contains(&held[0].0), "the digest is named");
    let refused = ask(
        &control,
        "history/export",
        json!({"entry": "Claude", "session": "three", "attachments": "skip"}),
    );
    assert_eq!(refused["error"]["code"], BAD_PARAMS, "{refused}");

    // Copied with the bytes, the other store holds them; by digest alone it holds the row and not the bytes.
    let by_name = |to: &str, attachments: &str| {
        ask(
            &control,
            "history/copy",
            json!({"from": "local", "to": to, "sessions": [THREE], "attachments": attachments}),
        )
    };
    let copied = by_name("backup", "embed");
    assert_eq!(copied["result"]["failed"], json!([]), "{copied}");
    assert_eq!(copied["result"]["attachment_by_digest"], 0);
    assert_eq!(
        attachments_in(&tree.at("backup.sqlite3")),
        held,
        "the same digest, size and bytes"
    );
    // A store that keeps no bytes knows the attachment by digest and says so.
    let files = by_name("folder", "embed");
    assert_eq!(files["result"]["attachment_by_digest"], 1, "{files}");
    let digest = ask(
        &control,
        "history/copy",
        json!({"from": "local", "to": "backup", "sessions": [THREE], "attachments": "digest", "on_conflict": "replace"}),
    );
    assert_eq!(digest["result"]["failed"], json!([]), "{digest}");
    assert_eq!(
        attachments_in(&tree.at("backup.sqlite3")),
        held,
        "bytes the target already holds are not taken away"
    );
    let skipped = ask(
        &control,
        "history/copy",
        json!({"from": "local", "to": "backup", "sessions": [THREE], "attachments": "skip", "on_conflict": "replace"}),
    );
    assert_eq!(skipped["result"]["failed"], json!([]), "{skipped}");
    let bad = ask(
        &control,
        "history/copy",
        json!({"from": "local", "to": "backup", "attachments": "all"}),
    );
    assert_eq!(bad["error"]["code"], BAD_PARAMS, "{bad}");
}

#[test]
fn a_place_has_exactly_the_members_its_state_gives_it() {
    let tree = Tree::new("members");
    let (control, _store) = control(&tree);
    let answer = ask(&control, "history/stores", json!({}));
    let members = |place: &Value| -> Vec<String> {
        let mut found: Vec<String> = place
            .as_object()
            .expect("an object")
            .keys()
            .cloned()
            .collect();
        found.sort_unstable();
        found
    };
    assert_eq!(
        members(named(&answer, "local")),
        [
            "access",
            "bytes",
            "capabilities",
            "configured",
            "enabled",
            "foreign",
            "location",
            "name",
            "notice",
            "primary",
            "provider",
            "rows",
            "sessions",
            "status",
            "summary",
            "title",
            "writable",
        ]
        .iter()
        .filter(|member| **member != "notice" || named(&answer, "local").get("notice").is_some())
        .map(|member| (*member).to_owned())
        .collect::<Vec<_>>()
    );
    let backup = members(named(&answer, "backup"));
    assert!(backup.contains(&"why".to_owned()), "{backup:?}");
    assert!(!backup.contains(&"bytes".to_owned()), "{backup:?}");
    let mut top = members(&answer["result"]);
    top.sort_unstable();
    assert_eq!(
        top,
        [
            "notice",
            "primary",
            "providers",
            "recording",
            "settings",
            "stores",
            "writable"
        ]
    );
    let bad = ask(&control, "history/sessions", json!({"harness": 3}));
    assert_eq!(bad["error"]["code"], BAD_PARAMS, "{bad}");
}
