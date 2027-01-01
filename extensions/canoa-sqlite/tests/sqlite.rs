//! The `sqlite` store against the kind's contract, and what only a file has: a second connection, a database that is not one, and what
//! a failed write leaves.
extern crate alloc;

use alloc::collections::BTreeMap;
use std::path::PathBuf;

use canoa::history_store::schema::{self, EVENTS, SESSIONS};
use canoa::history_store::{
    AggFn, Aggregate, Cell, Change, Cond, Figure, HistoryDb, HistoryStore, Migration, Op,
    OpenRequest, Select, Sql, StoreError, Write, all_of, contract,
};
use canoa_sqlite::{SqliteDb, SqliteStore, options};
use coqui_acp_api::guatiao::library::ProviderError;

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("canoa-sqlite-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&path).expect("a folder");
        Self(path)
    }

    fn request(&self, settings: &str) -> OpenRequest {
        OpenRequest::new(settings, self.0.to_str().expect("utf-8"))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn refused<T>(result: Result<T, ProviderError>) -> StoreError {
    match result {
        Ok(_) => panic!("the store was opened"),
        Err(error) => StoreError::from(error),
    }
}

fn open(folder: &Folder, settings: &str) -> Result<SqliteDb, StoreError> {
    let options = options(&folder.request(settings)).map_err(StoreError::from)?;
    SqliteDb::open(&options)
}

#[cfg(unix)]
#[test]
fn a_file_others_could_read_is_made_this_users_alone_when_it_is_opened_to_write() {
    use std::os::unix::fs::PermissionsExt as _;

    let folder = Folder::new("narrowed");
    let settings = r#"{"path": "wide.sqlite3"}"#;
    drop(open(&folder, settings).expect("made"));
    let file = folder.0.join("wide.sqlite3");
    let beside = folder.0.join("wide.sqlite3-journal");
    std::fs::write(&beside, b"").expect("a file beside it");
    let mode =
        |path: &PathBuf| std::fs::metadata(path).expect("there").permissions().mode() & 0o777;
    for path in [&file, &beside] {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o644)).expect("a mode");
    }
    let opened = open(&folder, settings).expect("opened");
    assert_eq!(mode(&file), 0o600);
    assert!(!beside.exists() || mode(&beside) == 0o600);
    drop(opened);
}

fn session(id: &str) -> BTreeMap<String, Cell> {
    [
        ("id", Cell::text(id)),
        ("entry", Cell::text("e")),
        ("agent_session", Cell::text(id)),
        ("origin", Cell::text("recorded")),
        ("created_at", Cell::int(1)),
        ("updated_at", Cell::int(1)),
        ("header", Cell::text("{}")),
        ("turns", Cell::int(0)),
        ("events", Cell::int(0)),
        ("bytes", Cell::int(0)),
        ("open_turn", Cell::bool(false)),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v))
    .collect()
}

fn insert(id: &str) -> Change {
    Change::Insert {
        table: SESSIONS.to_owned(),
        row: session(id),
    }
}

fn put(db: &dyn HistoryDb, id: &str) {
    db.write(Write {
        ops: vec![insert(id)],
    })
    .expect("written");
}

fn count(db: &dyn HistoryDb) -> u64 {
    db.count(Select::new(SESSIONS, 1)).expect("count")
}

#[test]
fn the_store_passes_the_contract_in_the_default_file() {
    let folder = Folder::new("contract");
    let provider = SqliteStore;
    let info = provider.describe().expect("described");
    assert_eq!(info.problem(), None);
    assert!(info.default && info.can("sql"));
    let db = provider
        .open(folder.request("{}"), &canoa::reach::NoReach)
        .expect("opened");
    contract::run(&*db);
    assert!(
        folder.0.join("history.sqlite3").exists(),
        "the default file"
    );
}

#[test]
fn the_store_passes_the_contract_with_a_rollback_journal() {
    let folder = Folder::new("delete");
    let db = open(
        &folder,
        r#"{"journal": "delete", "synchronous": "full", "path": "own.db"}"#,
    )
    .expect("opened");
    contract::run(&db);
    assert!(folder.0.join("own.db").exists());
}

#[test]
fn a_second_connection_sees_what_the_first_wrote_and_cannot_write_when_read_only() {
    let folder = Folder::new("two");
    let first = open(&folder, "{}").expect("opened");
    first.migrate(schema::v1()).expect("schema");
    put(&first, "a");
    let revision = first.revision().expect("revision");
    let reader = open(&folder, r#"{"read_only": true}"#).expect("opened read-only");
    assert_eq!(reader.schema().expect("schema").version, 1);
    assert_eq!(count(&reader), 1);
    let error = StoreError::from(
        reader
            .write(Write {
                ops: vec![insert("b")],
            })
            .expect_err("a read-only store refuses a write"),
    );
    assert!(matches!(error, StoreError::ReadOnly(_)), "{error:?}");
    let none = Migration {
        to_version: 2,
        steps: vec![],
    };
    let error = StoreError::from(reader.migrate(none).expect_err("refused"));
    assert!(matches!(error, StoreError::ReadOnly(_)), "{error:?}");
    put(&first, "c");
    assert_ne!(
        reader.revision().expect("revision"),
        revision,
        "another writer's change moves the revision"
    );
    assert_eq!(count(&reader), 2);
}

#[test]
fn a_store_opened_without_create_must_exist_and_hold_a_schema() {
    let folder = Folder::new("create");
    let mut request = folder.request("{}");
    request.create = false;
    let error = refused(SqliteStore.open(request, &canoa::reach::NoReach));
    assert!(matches!(error, StoreError::Gone(_)), "{error:?}");
    drop(open(&folder, "{}").expect("created"));
    let mut request = folder.request("{}");
    request.create = false;
    let error = refused(SqliteStore.open(request, &canoa::reach::NoReach));
    assert!(matches!(error, StoreError::Corrupt(_)), "{error:?}");
}

#[test]
fn a_file_that_is_not_a_database_is_corrupt() {
    let folder = Folder::new("junk");
    std::fs::write(folder.0.join("history.sqlite3"), vec![b'x'; 4096]).expect("a file");
    let error = open(&folder, "{}").expect_err("not a database");
    assert!(matches!(error, StoreError::Corrupt(_)), "{error:?}");
}

#[test]
fn a_write_that_fails_part_way_leaves_nothing_and_a_new_connection_agrees() {
    let folder = Folder::new("atomic");
    let db = open(&folder, "{}").expect("opened");
    db.migrate(schema::v1()).expect("schema");
    put(&db, "a");
    let error = StoreError::from(
        db.write(Write {
            ops: vec![insert("b"), insert("a")],
        })
        .expect_err("a duplicate key"),
    );
    assert!(matches!(error, StoreError::Conflict(_)), "{error:?}");
    drop(db);
    let again = open(&folder, "{}").expect("reopened");
    assert_eq!(count(&again), 1);
    let b = Select::new(SESSIONS, 1).filtered(all_of(vec![Cond::eq("id", Cell::text("b"))]));
    assert_eq!(again.count(b).expect("count"), 0);
}

#[test]
fn sql_runs_one_read_only_statement_with_bound_parameters() {
    let folder = Folder::new("sql");
    let db = open(&folder, "{}").expect("opened");
    db.migrate(schema::v1()).expect("schema");
    put(&db, "a");
    put(&db, "it's");
    let rows = db
        .sql(Sql {
            text: "SELECT id, created_at FROM sessions WHERE id = ?".to_owned(),
            params: vec![Cell::text("it's")],
        })
        .expect("a select");
    assert_eq!(rows.columns, ["id", "created_at"]);
    assert_eq!(rows.rows, vec![vec![Cell::text("it's"), Cell::int(1)]]);
    for text in [
        "DELETE FROM sessions",
        "SELECT 1; DELETE FROM sessions",
        "WITH x AS (SELECT 1) INSERT INTO meta VALUES ('a','b')",
        "PRAGMA user_version = 9",
    ] {
        let sql = Sql {
            text: text.to_owned(),
            params: vec![],
        };
        let error = StoreError::from(db.sql(sql).expect_err(text));
        assert!(matches!(error, StoreError::Bad(_)), "{text}: {error:?}");
    }
    assert_eq!(count(&db), 2, "nothing was changed");
}

#[test]
fn a_value_that_looks_like_sql_is_a_value() {
    let folder = Folder::new("inject");
    let db = open(&folder, "{}").expect("opened");
    db.migrate(schema::v1()).expect("schema");
    let nasty = "x'); DROP TABLE sessions; --";
    put(&db, nasty);
    let select = Select::new(SESSIONS, 1).filtered(all_of(vec![Cond::eq("id", Cell::text(nasty))]));
    assert_eq!(db.count(select).expect("count"), 1);
    assert_eq!(count(&db), 1);
}

#[test]
fn compact_and_stats_answer() {
    let folder = Folder::new("compact");
    let db = open(&folder, "{}").expect("opened");
    db.migrate(schema::v1()).expect("schema");
    put(&db, "a");
    let stats = db.stats().expect("stats");
    assert!(stats.bytes.is_some_and(|n| n > 0));
    assert_eq!(stats.rows.get(SESSIONS), Some(&1));
    let compacted = db.compact().expect("compacted");
    assert!(compacted.before > 0);
}

#[test]
fn unknown_settings_are_refused() {
    let folder = Folder::new("settings");
    for settings in [
        r#"{"nothing": 1}"#,
        r#"{"journal": "x"}"#,
        r#"{"busy_timeout_ms": "5"}"#,
        "[]",
    ] {
        assert!(options(&folder.request(settings)).is_err(), "{settings}");
    }
}

#[test]
fn a_setting_of_the_wrong_type_is_refused_naming_it() {
    let folder = Folder::new("typed");
    for (settings, word) in [
        (r#"{"busy_timeout_ms": "5"}"#, "busy_timeout_ms"),
        (r#"{"read_only": "yes"}"#, "read_only"),
        (r#"{"journal": "x"}"#, "journal"),
        (r#"{"path": 3}"#, "path"),
    ] {
        let why = options(&folder.request(settings)).unwrap_err().to_string();
        assert!(why.contains(word), "{settings}: {why}");
    }
    assert!(
        options(&folder.request("")).is_ok(),
        "blank settings are none"
    );
}

#[test]
fn a_writer_waits_for_another_and_then_answers_busy_with_when_to_retry() {
    let folder = Folder::new("busy");
    let db = open(&folder, r#"{"busy_timeout_ms": 120, "journal": "delete"}"#).expect("opened");
    db.migrate(schema::v1()).expect("schema");
    put(&db, "a");

    // A second writer, here another handle on the same file, holds the write lock while the first one tries to write.
    let other =
        coqui_db::Database::builder(coqui_db::Location::file(&folder.0.join("history.sqlite3")))
            .sqlite_pragma("journal_mode", "DELETE")
            .open()
            .expect("another connection");
    let (error, waited) = other
        .write(|_| {
            let started = std::time::Instant::now();
            let error = StoreError::from(
                db.write(Write {
                    ops: vec![insert("b")],
                })
                .expect_err("a write while another writer holds the database"),
            );
            Ok::<_, coqui_db::Error>((error, started.elapsed()))
        })
        .expect("the lock is taken and released");
    match error {
        StoreError::Busy { retry_ms, .. } => assert_eq!(retry_ms, 120),
        other => panic!("not Busy: {other:?}"),
    }
    assert!(
        waited >= core::time::Duration::from_millis(100),
        "it waited for the writer before answering"
    );

    put(&db, "b");
    assert_eq!(
        count(&db),
        2,
        "the store works again once the writer is done"
    );
}

#[test]
fn a_history_is_stored_as_rows_and_read_back_as_it_went_in() {
    let folder = Folder::new("documents");
    let db = open(&folder, "{}").expect("opened");
    db.migrate(schema::v1()).expect("schema");
    contract::run_documents(&db);
}

#[test]
fn a_full_text_search_over_the_text_of_events_follows_what_changes() {
    let folder = Folder::new("search");
    let db = open(&folder, "{}").expect("opened");
    db.migrate(schema::v1()).expect("schema");
    assert!(SqliteStore.describe().expect("described").can("search"));
    contract::run_search(&db);
}

fn event(session: &str, seq: i64, text: &str) -> Change {
    let row = [
        ("session_id", Cell::text(session)),
        ("seq", Cell::int(seq)),
        ("method", Cell::text("session/update")),
        ("bytes", Cell::int(1)),
        ("line", Cell::text("{}")),
        ("text", Cell::text(text)),
    ];
    Change::Insert {
        table: EVENTS.to_owned(),
        row: row.into_iter().map(|(k, v)| (k.to_owned(), v)).collect(),
    }
}

#[test]
fn a_search_folds_case_and_keeps_accents() {
    let folder = Folder::new("accents");
    let db = open(&folder, "{}").expect("opened");
    db.migrate(schema::v1()).expect("schema");
    db.write(Write {
        ops: vec![
            event("s", 1, "A Café, al fresco"),
            event("s", 2, "cafe au lait"),
        ],
    })
    .expect("written");
    let found = |words: &str| -> Vec<i64> {
        let filter = all_of(vec![
            Cond::eq("session_id", Cell::text("s")),
            Cond::new("text", Op::Matches, Cell::text(words)),
        ]);
        let rows = db
            .select(Select::new(EVENTS, 10).filtered(filter))
            .expect("selected");
        (0..rows.rows.len())
            .filter_map(|at| rows.get(at, "seq").and_then(Cell::as_int))
            .collect()
    };
    assert_eq!(found("CAFÉ"), [1], "case is folded");
    assert_eq!(found("café"), [1], "an accent is kept");
    assert_eq!(found("cafe"), [2], "an unaccented word is another word");
}

#[test]
fn a_figure_may_be_named_as_a_column_and_a_select_pages_past_one_read() {
    let folder = Folder::new("figures");
    let db = open(&folder, "{}").expect("opened");
    db.migrate(schema::v1()).expect("schema");
    let ids: Vec<String> = (0..70).map(|n| format!("s{n:02}")).collect();
    db.write(Write {
        ops: ids.iter().map(|id| insert(id)).collect(),
    })
    .expect("written");
    let rows = db
        .aggregate(Aggregate {
            table: SESSIONS.to_owned(),
            filter: vec![],
            group_by: vec![],
            figures: vec![
                Figure::of(AggFn::Count, None, "id"),
                Figure::of(AggFn::Count, Some("title"), "title"),
                Figure::of(AggFn::Max, Some("id"), "figure_0"),
            ],
        })
        .expect("aggregated");
    assert_eq!(rows.columns, ["id", "title", "figure_0"]);
    assert_eq!(
        rows.rows,
        vec![vec![Cell::int(70), Cell::int(0), Cell::text("s69")]]
    );

    let mut seen = Vec::new();
    let mut after = None;
    loop {
        let mut select =
            Select::new(SESSIONS, 40).ordered(vec![canoa::history_store::Order::desc("id")]);
        select.columns = vec!["id".to_owned()];
        select.after = after;
        let page = db.select(select).expect("a page");
        seen.extend(
            page.rows
                .iter()
                .filter_map(|row| row[0].as_text().map(str::to_owned)),
        );
        after = page.next;
        if after.is_none() {
            break;
        }
    }
    let mut want = ids;
    want.reverse();
    assert_eq!(seen, want, "every row once, in order, over pages of 40");
}

#[test]
fn a_file_an_earlier_build_made_is_refused_and_left_as_it_was() {
    let folder = Folder::new("earlier");
    let path = folder.0.join("earlier.sqlite3");
    {
        let database = coqui_db::Database::builder(coqui_db::Location::file(&path))
            .sqlite_pragma("journal_mode", "DELETE")
            .open()
            .expect("an earlier file");
        database
            .write(|tx| {
                tx.batch("CREATE TABLE canoa_tables (name TEXT PRIMARY KEY, info TEXT NOT NULL)")
            })
            .expect("its table");
    }
    let before = std::fs::read(&path).expect("read");
    let error = open(&folder, r#"{"path": "earlier.sqlite3"}"#).expect_err("an earlier file");
    let StoreError::Corrupt(why) = error else {
        panic!("{error:?}");
    };
    assert!(why.contains("earlier version"), "{why}");
    assert_eq!(std::fs::read(&path).expect("read again"), before);
    let mut request = folder.request(r#"{"path": "earlier.sqlite3"}"#);
    request.create = false;
    assert!(SqliteStore.open(request, &canoa::reach::NoReach).is_err());
}
