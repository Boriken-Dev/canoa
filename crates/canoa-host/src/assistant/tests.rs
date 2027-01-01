#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

use std::path::{Path, PathBuf};

use alloc::sync::Arc;

use super::{Assistant, Failure, Info, Record, folder_in, kept_session};
use crate::config::{AssistantSource, Config};
use crate::host_db::HostDb;

const AGENTS: &str = "[host.agents.a]\nprogram = \"x\"\nshared = true\n[host.agents.plain]\nprogram = \"x\"\n[profiles.calm]\nmodel = \"small\"\n[host.roles.r]\nmembers = [{ agent = \"a\" }]\n[host.roles.mixed]\nmembers = [{ agent = \"a\" }, { agent = \"plain\" }]\n";

fn parse(assistant: &str) -> Result<Config, String> {
    Config::from_str_in(&format!("{AGENTS}{assistant}"), Path::new(""))
        .map_err(|error| error.to_string())
}

fn refused(assistant: &str) -> String {
    parse(assistant).expect_err("refused")
}

#[test]
fn a_shared_entry_or_a_role_is_the_source_and_the_folder_defaults() {
    let config = parse("[host.assistant]\nentry = \"a\"\n").expect("parses");
    let held = config.assistant.expect("held");
    assert_eq!(held.source, AssistantSource::Entry("a".to_owned()));
    assert_eq!(held.preset, None);
    assert_eq!(held.folder, PathBuf::from("assistant"));

    let config =
        parse("[host.assistant]\nrole = \"r\"\npreset = \"calm\"\nfolder = \"/somewhere/else\"\n")
            .expect("parses");
    let held = config.assistant.expect("held");
    assert_eq!(held.source, AssistantSource::Role("r".to_owned()));
    assert_eq!(held.preset.as_deref(), Some("calm"));
    assert_eq!(held.folder, PathBuf::from("/somewhere/else"));

    assert!(parse("").expect("parses").assistant.is_none());
}

#[test]
fn what_the_table_cannot_name_is_refused_by_name() {
    let both = refused("[host.assistant]\nrole = \"r\"\nentry = \"a\"\n");
    assert!(
        both.contains("host.assistant") && both.contains("both"),
        "{both}"
    );
    let neither = refused("[host.assistant]\npreset = \"calm\"\n");
    assert!(
        neither.contains("host.assistant") && neither.contains("name a role"),
        "{neither}"
    );
    let unshared = refused("[host.assistant]\nentry = \"plain\"\n");
    assert!(
        unshared.contains("plain") && unshared.contains("shared = true"),
        "{unshared}"
    );
    let member = refused("[host.assistant]\nrole = \"mixed\"\n");
    assert!(
        member.contains("plain") && member.contains("shared = true"),
        "{member}"
    );
    let missing = refused("[host.assistant]\nentry = \"nobody\"\n");
    assert!(missing.contains("nobody"), "{missing}");
    let no_role = refused("[host.assistant]\nrole = \"nobody\"\n");
    assert!(no_role.contains("nobody"), "{no_role}");
    let preset = refused("[host.assistant]\nentry = \"a\"\npreset = \"nope\"\n");
    assert!(
        preset.contains("nope") && preset.contains("profiles"),
        "{preset}"
    );
    let key = refused("[host.assistant]\nentry = \"a\"\ncheckins = \"3h\"\n");
    assert!(
        key.contains("host.assistant") && key.contains("does not know"),
        "an unknown key is refused as the rest of [host] does, naming the table: {key}"
    );
    let blank = refused("[host.assistant]\nentry = \"a\"\nfolder = \" \"\n");
    assert!(blank.contains("folder"), "{blank}");
}

#[test]
fn a_relative_folder_is_under_the_documents_folder_and_an_absolute_one_is_kept() {
    let scratch =
        crate::test_isolation::temp_dir().join(format!("canoa-assistant-{}", std::process::id()));
    let documents = scratch.join("Documents");
    let made = folder_in(Path::new("assistant"), Some(documents.clone())).expect("made");
    assert_eq!(made, documents.join(canoa::brand::FOLDER).join("assistant"));
    assert!(made.is_dir());
    let absolute = scratch.join("elsewhere");
    assert_eq!(
        folder_in(&absolute, None).expect("made"),
        absolute,
        "an absolute folder needs no Documents folder"
    );
    assert!(absolute.is_dir());
    let Err(Failure::Refused(why)) = folder_in(Path::new("assistant"), None) else {
        panic!("a relative folder with no Documents folder is refused");
    };
    assert!(why.contains("Documents"), "{why}");
    let _ = std::fs::remove_dir_all(&scratch);
}

#[test]
fn the_kept_session_is_read_back_by_the_next_host_on_the_same_home() {
    let home = crate::test_isolation::temp_dir()
        .join(format!("canoa-assistant-home-{}", std::process::id()));
    drop(std::fs::remove_dir_all(&home));
    std::fs::create_dir_all(&home).expect("home");
    let record = Record {
        session: "s-1".to_owned(),
        entry: "a".to_owned(),
        source: "r".to_owned(),
    };
    let first = HostDb::open(Some(&home)).expect("opened");
    assert_eq!(kept_session(&first), None);
    Assistant::new(Arc::clone(&first)).keep(record.clone());
    assert_eq!(
        kept_session(&first),
        Some(("a".to_owned(), "s-1".to_owned()))
    );
    // A host started again over the same file finds it, and so does one that holds the file beside it.
    for db in [first, HostDb::open(Some(&home)).expect("opened again")] {
        assert_eq!(
            Assistant::new(db).inner.lock().expect("lock").record,
            Some(record.clone())
        );
    }
    drop(std::fs::remove_dir_all(&home));
}

#[test]
fn a_session_kept_in_memory_is_the_one_assistants_alone() {
    let db = HostDb::open(None).expect("a database");
    let assistant = Assistant::new(Arc::clone(&db));
    assistant.keep(Record {
        session: "s-2".to_owned(),
        entry: "a".to_owned(),
        source: "r".to_owned(),
    });
    assert_eq!(kept_session(&db), Some(("a".to_owned(), "s-2".to_owned())));
    assert_eq!(kept_session(&HostDb::open(None).expect("another")), None);
}

#[test]
fn info_says_what_the_table_names() {
    assert_eq!(
        Info::of(None),
        Info {
            configured: false,
            source: None,
            preset: None
        }
    );
    let config = parse("[host.assistant]\nentry = \"a\"\npreset = \"calm\"\n").expect("parses");
    assert_eq!(
        Info::of(config.assistant.as_ref()),
        Info {
            configured: true,
            source: Some("a".to_owned()),
            preset: Some("calm".to_owned())
        }
    );
}
