//! The `jsonl` store: a folder of `.jsonl` files, each one a table.
#![cfg(feature = "history-store")]
#![allow(
    clippy::std_instead_of_alloc,
    clippy::std_instead_of_core,
    reason = "a test names what it uses from std"
)]

use std::collections::BTreeMap;
use std::path::PathBuf;

use canoa::history_store::jsonl::{JsonlDb, JsonlStore, LINE};
use canoa::history_store::{
    Cell, Change, ColumnType, Cond, HistoryDb, HistoryStore, Migration, OpenRequest, Select,
    StoreError, Write, all_of, contract,
};

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("canoa-jsonl-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("a folder");
        Self(path)
    }

    fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn open(folder: &Folder) -> JsonlDb {
    JsonlDb::open(folder.0.clone(), false, false, 200, BTreeMap::new()).expect("opened")
}

#[test]
fn the_columns_of_a_file_are_the_keys_of_its_lines_with_the_type_they_hold() {
    let folder = Folder::new("sniff");
    std::fs::write(
        folder.file("log.jsonl"),
        "{\"n\":1,\"ok\":true,\"who\":\"ann\",\"extra\":{\"a\":1}}\n\n{\"n\":2.5,\"who\":null,\"mixed\":1}\n{\"mixed\":\"x\"}\n",
    )
    .expect("a file");
    std::fs::write(folder.file("README.md"), "not a table").expect("a file");
    std::fs::write(folder.file("Bad-Name.jsonl"), "{}").expect("a file");
    let db = open(&folder);
    let schema = db.schema().expect("schema");
    assert_eq!(
        schema.tables.len(),
        1,
        "a file that is not a table is left out"
    );
    let table = &schema.tables[0];
    assert_eq!(table.name, "log");
    assert_eq!(table.key, [LINE]);
    let kind = |name: &str| table.column(name).map(|c| c.kind);
    assert_eq!(
        kind("n"),
        Some(ColumnType::Real),
        "an integer and a real are a real"
    );
    assert_eq!(kind("ok"), Some(ColumnType::Bool));
    assert_eq!(kind("who"), Some(ColumnType::Text));
    assert_eq!(kind("extra"), Some(ColumnType::Json));
    assert_eq!(
        kind("mixed"),
        Some(ColumnType::Json),
        "lines that disagree are json"
    );
    let rows = db.select(Select::new("log", 10)).expect("rows");
    assert_eq!(rows.rows.len(), 3);
    assert_eq!(rows.get(0, LINE), Some(&Cell::int(1)));
    assert_eq!(rows.get(0, "who"), Some(&Cell::text("ann")));
    assert_eq!(rows.get(0, "extra"), Some(&Cell::json("{\"a\":1}")));
    assert!(rows.get(1, "who").is_some_and(Cell::is_null));
    assert_eq!(rows.get(2, "mixed"), Some(&Cell::json("\"x\"")));
}

#[test]
fn a_declared_table_passes_the_table_contract_and_the_file_holds_what_is_left() {
    let folder = Folder::new("contract");
    let declared = BTreeMap::from([(
        "items".to_owned(),
        BTreeMap::from([
            ("n".to_owned(), ColumnType::Int),
            ("label".to_owned(), ColumnType::Text),
            ("note".to_owned(), ColumnType::Text),
        ]),
    )]);
    let db = JsonlDb::open(folder.0.clone(), false, false, 200, declared).expect("opened");
    contract::run_table(&db, "items");
    let text = std::fs::read_to_string(folder.file("items.jsonl")).expect("the file");
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 3);
    assert!(lines[1].contains("\"note\":\"two\""));
    assert!(
        !lines[0].contains(LINE),
        "a line carries no place of its own"
    );
    // A reader of the same folder sees the same rows.
    let again = open(&folder);
    assert_eq!(again.count(Select::new("items", 1)).expect("count"), 3);
}

#[test]
fn an_insert_appends_and_a_rewrite_of_a_file_it_would_damage_is_refused() {
    let folder = Folder::new("damage");
    std::fs::write(folder.file("log.jsonl"), "{\"n\":1}\nnot json\n{\"n\":2}").expect("a file");
    let db = open(&folder);
    let row = BTreeMap::from([("n".to_owned(), Cell::int(3))]);
    db.write(Write {
        ops: vec![Change::Insert {
            table: "log".to_owned(),
            row,
        }],
    })
    .expect("an insert");
    let text = std::fs::read_to_string(folder.file("log.jsonl")).expect("the file");
    assert_eq!(text, "{\"n\":1}\nnot json\n{\"n\":2}\n{\"n\":3}\n");
    let error = db
        .write(Write {
            ops: vec![Change::Delete {
                table: "log".to_owned(),
                filter: all_of(vec![Cond::eq("n", Cell::int(1))]),
            }],
        })
        .expect_err("a rewrite");
    assert!(matches!(StoreError::from(error), StoreError::Bad(_)));
    assert_eq!(
        std::fs::read_to_string(folder.file("log.jsonl")).expect("the file"),
        text,
        "the file is as it was"
    );
}

#[test]
fn a_folder_opened_read_only_refuses_every_write_and_the_provider_describes_itself() {
    let folder = Folder::new("provider");
    std::fs::write(folder.file("log.jsonl"), "{\"n\":1}\n").expect("a file");
    let info = JsonlStore.describe().expect("described");
    assert_eq!(info.problem(), None);
    assert!(info.foreign);
    let db = JsonlStore
        .open(
            OpenRequest::new(
                serde_json::json!({"path": folder.0, "read_only": true}).to_string(),
                "unused",
            ),
            &canoa::reach::NoReach,
        )
        .expect("opened");
    assert_eq!(db.count(Select::new("log", 1)).expect("count"), 1);
    let error = db
        .write(Write {
            ops: vec![Change::Insert {
                table: "log".to_owned(),
                row: BTreeMap::new(),
            }],
        })
        .expect_err("a write");
    assert!(matches!(StoreError::from(error), StoreError::ReadOnly(_)));
    assert!(matches!(
        StoreError::from(
            db.migrate(Migration {
                to_version: 1,
                steps: Vec::new()
            })
            .expect_err("migrate")
        ),
        StoreError::Unsupported(_)
    ));
    let bad = JsonlStore
        .open(
            OpenRequest::new("{\"sniff_lines\":0}", "unused"),
            &canoa::reach::NoReach,
        )
        .map(|_| ())
        .expect_err("a setting");
    assert!(matches!(StoreError::from(bad), StoreError::Bad(_)));
}

#[test]
fn a_setting_of_the_wrong_type_is_refused_naming_it() {
    for (settings, word) in [
        (r#"{"read_only":"yes"}"#, "read_only"),
        (r#"{"sniff_lines":"many"}"#, "sniff_lines"),
        (r#"{"columns":{"log":{"n":3}}}"#, "n"),
        (r#"{"columns":{"log":{"n":"decimal"}}}"#, "type"),
        (r#"{"nothing":1}"#, "nothing"),
    ] {
        let error = JsonlStore
            .open(OpenRequest::new(settings, "unused"), &canoa::reach::NoReach)
            .map(|_| ())
            .expect_err(settings);
        let StoreError::Bad(why) = StoreError::from(error) else {
            panic!("{settings}: not a bad setting");
        };
        assert!(why.contains(word), "{settings}: {why}");
    }
}
