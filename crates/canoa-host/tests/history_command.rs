//! `canoa history`: the control channel's history methods run on a home no host holds.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use canoa::history_store::rows::{Source, to_rows};
use canoa::history_store::{HistoryDb as _, OpenRequest, Write, schema};
use canoa_host::cli::{self, Cli, Failed, Front, Program};
use canoa_host::home::Home;
use coqui_acp_history::{Document, Header, Line, Origin, Stop, StopReason};
use serde_json::{Value, json};

const ID: &str = "0f8fad5b-d9cb-469f-a165-70867728950e";

struct Printed {
    home: PathBuf,
    lines: Mutex<Vec<String>>,
}

impl Front for Printed {
    fn print(&self, line: &str) -> std::io::Result<()> {
        self.lines
            .lock()
            .expect("not poisoned")
            .push(line.to_owned());
        Ok(())
    }

    fn say(&self, _line: &str) {}

    fn when_input_closes(
        &self,
        _status: u8,
        _then: Box<dyn FnOnce() + Send>,
    ) -> std::io::Result<()> {
        Ok(())
    }

    fn program(&self) -> std::io::Result<Program> {
        Ok(Program::new(PathBuf::from("canoa"), Vec::new()))
    }

    fn home(&self) -> Option<PathBuf> {
        Some(self.home.clone())
    }

    fn holder(&self) -> &str {
        "a test"
    }

    fn ask(&self, _prompt: &str, _secret: bool) -> std::io::Result<Option<String>> {
        Ok(None)
    }
}

fn dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("canoa-history-cmd-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("directory");
    dir
}

/// A home with one recorded session in its default store.
fn home_with_a_session(name: &str) -> (PathBuf, String) {
    let home = dir(name);
    let mut document = Document::new(Header::new(ID, Origin::new("claude")));
    document.lines = vec![
        Line::prompt(vec![json!({"type": "text", "text": "fix it"})]),
        Line::turn_end(Stop::Acp(StopReason::EndTurn)),
    ];
    let source = Source {
        entry: "Claude".to_owned(),
        agent_session: "a".to_owned(),
        origin: "recorded".to_owned(),
        imported_from: None,
        now_ms: 1_000,
    };
    let rows = to_rows(&document, &source).expect("rows");
    let request = OpenRequest::new("{}", home.to_string_lossy());
    let options = canoa_sqlite::options(&request).expect("options");
    let db = canoa_sqlite::SqliteDb::open(&options).expect("opened");
    db.migrate(schema::v1()).expect("schema");
    db.write(Write {
        ops: rows.inserts(),
    })
    .expect("written");
    let config = home.join("canoa.cfg");
    std::fs::write(&config, "").expect("a config");
    (home, config.to_string_lossy().into_owned())
}

fn run(home: &Path, config: &str, args: &[&str]) -> Result<Value, Failed> {
    let front = Printed {
        home: home.to_owned(),
        lines: Mutex::new(Vec::new()),
    };
    let mut line = vec!["canoa", "history"];
    line.extend_from_slice(args);
    line.extend_from_slice(&["--config", config]);
    let cli = Cli::try_parse_from(line).expect("parses");
    cli::run(cli, &front)?;
    let lines = front.lines.lock().expect("not poisoned");
    Ok(serde_json::from_str(lines.last().expect("an answer")).expect("JSON"))
}

#[test]
fn the_stores_the_sessions_the_copy_the_sql_and_the_delete_run_on_a_home_with_no_host() {
    let (home, config) = home_with_a_session("run");

    let stores = run(&home, &config, &["stores"]).expect("stores");
    assert_eq!(stores["primary"], "sqlite", "{stores}");
    let primary = stores["stores"]
        .as_array()
        .and_then(|list| list.iter().find(|store| store["name"] == "sqlite"))
        .expect("the primary");
    assert_eq!(primary["sessions"], 1, "{stores}");

    let sessions = run(&home, &config, &["sessions", "--harness", "claude"]).expect("sessions");
    assert_eq!(sessions["sessions"][0]["id"], ID, "{sessions}");

    let counted = run(
        &home,
        &config,
        &[
            "sql",
            "SELECT COUNT(*) AS n FROM sessions WHERE harness = ?",
            "--param",
            "claude",
        ],
    )
    .expect("sql");
    assert_eq!(counted["columns"], json!(["n"]), "{counted}");
    assert_eq!(counted["rows"], json!([[1]]));
    assert_eq!(counted["dialect"], "sqlite");
    let refused = run(&home, &config, &["sql", "DELETE FROM sessions"]).expect_err("a write");
    assert_eq!(refused.status, 1);

    let dry = run(
        &home,
        &config,
        &["copy", "sqlite", "history_files", "--dry-run"],
    )
    .expect("a dry run");
    assert_eq!(dry["imported"][0]["id"], ID, "{dry}");
    assert!(!home.join("history").exists(), "a dry run writes nothing");
    let copied = run(&home, &config, &["copy", "sqlite", "history_files"]).expect("copied");
    assert_eq!(copied["failed"], json!([]), "{copied}");
    assert!(home.join("history").join(format!("{ID}.jsonl")).exists());
    let again = run(&home, &config, &["copy", "sqlite", "history_files"]).expect("again");
    assert_eq!(again["skipped"][0]["id"], ID, "{again}");

    let deleted = run(&home, &config, &["delete", ID]).expect("deleted");
    assert_eq!(deleted["deleted"], json!([ID]), "{deleted}");
    let after = run(&home, &config, &["sessions"]).expect("sessions");
    assert_eq!(after["sessions"], json!([]), "{after}");
}

#[test]
fn a_home_a_host_holds_is_left_to_that_host() {
    let (home, config) = home_with_a_session("held");
    let _held = Home::at(&home).lock("a running host").expect("taken");
    let failed = run(&home, &config, &["stores"]).expect_err("held");
    assert_eq!(failed.status, 1);
    assert!(failed.why.contains("control channel"), "{}", failed.why);
}

/// A person who has written no canoa.cfg has the defaults: the command names a file that is not there.
#[test]
fn a_home_with_no_canoa_cfg_has_the_default_store_and_no_sessions() {
    let home = dir("nocfg");
    let config = home.join("canoa.cfg");
    assert!(!config.exists());
    let config = config.to_string_lossy().into_owned();

    let stores = run(&home, &config, &["stores"]).expect("stores");
    assert_eq!(stores["primary"], "sqlite", "{stores}");
    let sessions = run(&home, &config, &["sessions"]).expect("sessions");
    assert_eq!(sessions["sessions"], json!([]), "{sessions}");
}

/// `options --entry` on the defaults: no canoa.cfg has no entries, which is not a missing file.
#[test]
fn options_of_an_entry_with_no_canoa_cfg_says_the_entry_is_not_there() {
    let home = dir("nocfg-options");
    let config = home.join("canoa.cfg");
    let front = Printed {
        home: home.clone(),
        lines: Mutex::new(Vec::new()),
    };
    let cli = Cli::try_parse_from([
        "canoa",
        "options",
        "Claude",
        "--entry",
        "--config",
        &config.to_string_lossy(),
    ])
    .expect("parses");
    let failed = cli::run(cli, &front).expect_err("no such entry");
    assert!(failed.why.contains("has no entry"), "{}", failed.why);
}
