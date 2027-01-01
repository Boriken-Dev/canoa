//! Format-preserving `canoa.cfg` editing helpers for accounts, pools and offers.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "files and locks are std's"
)]

use canoa::brand::CONFIG_FILE;
use std::fs;
use std::path::Path;

use canoa::config_store::{Changes, ConfigStore, Key, Op};
use guatiao::library::ProviderError;
use guatiao::{List, Map, TryAsMut, TryAsRef, Value};
use guatiao_serde::{Bytes, Presentation, Walked};

use crate::format::{is_table, unset};

use crate::cli::Failed;
use crate::config::{AccountConfig, Config};

pub(crate) fn read_cfg(path: &Path) -> Result<String, Failed> {
    match crate::replace::unless_in_use(|| fs::read_to_string(path)) {
        Ok(text) => Ok(text),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(error) => Err(Failed::run(format!("{}: {error}", path.display()))),
    }
}

/// Whether `text` is a canoa.cfg this host reads, as the file at `path` would be.
pub(crate) fn check_cfg(path: &Path, text: &str) -> Result<(), Failed> {
    Config::from_str_named(
        text,
        file_name(path),
        path.parent().unwrap_or_else(|| Path::new("")),
    )
    .map(|_| ())
    .map_err(|error| {
        Failed::run(format!(
            "the edited {CONFIG_FILE} would not be read: {error}"
        ))
    })
}

/// Writes `text` as the whole of the file at `path`, and only if it is a canoa.cfg this host reads.
#[cfg(test)]
pub(crate) fn write_cfg(path: &Path, text: &str) -> Result<(), Failed> {
    check_cfg(path, text)?;
    crate::replace::write_file(path, text.as_bytes(), 0o600)
        .map_err(|error| Failed::run(format!("{}: {error}", path.display())))
}

pub(crate) fn file_name(path: &Path) -> &str {
    path.file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(CONFIG_FILE)
}

/// The registered name of the format `text` is in, by its file's name or first line.
pub(crate) fn format_of(path: &Path, text: &str) -> Result<String, Failed> {
    let options = anycfg::Options::new().name(file_name(path));
    crate::format::formats()
        .detect(text.as_bytes(), options)
        .map(|detected| detected.format.to_owned())
        .map_err(|error| Failed::run(format!("{}: {error}", path.display())))
}

/// A file in YAML or JSON, edited as a document and written back in its own format: its comments and layout are not kept.
pub(crate) fn edit_document(
    path: &Path,
    text: &str,
    format: &str,
    edit: impl FnOnce(&mut Map) -> Result<(), Failed>,
) -> Result<String, Failed> {
    let formats = crate::format::formats();
    let name = file_name(path);
    let refused = |error: anycfg::Error| Failed::run(format!("{}: {error}", path.display()));
    let read =
        crate::format::read(text.as_bytes(), anycfg::Options::new().name(name)).map_err(refused)?;
    let mut table = Map::try_from(read).map_err(|_| {
        Failed::run(format!(
            "{}: the top level is not a table of settings",
            path.display()
        ))
    })?;
    edit(&mut table)?;
    let value = Value::from(table);
    let extension = Path::new(name).extension().and_then(|ext| ext.to_str());
    let bytes = if extension.is_some_and(|ext| ext.eq_ignore_ascii_case("cfg")) {
        formats.to_auto_vec(&value, format, "cfg")
    } else {
        formats.to_vec(&value, format)
    }
    .map_err(refused)?;
    String::from_utf8(bytes).map_err(|error| Failed::run(error.to_string()))
}

/// Adds the account `name` as `[host.accounts.NAME]`.
pub(super) fn append_account(
    store: &dyn ConfigStore,
    name: &str,
    account: &AccountConfig,
) -> Result<(), Failed> {
    let mut block = Map::new();
    block.set("kind", account.kind.as_str());
    block.set("id", account.id.as_str());
    if let Some(settings) = &account.settings {
        let value = Value::from(settings.as_map().clone());
        // A setting the account does not have is left out, not written as a null.
        if let Some(value) = unset(&value) {
            block.set("settings", value);
        }
    }
    append_table(store, &["host", "accounts"], name, &block)
}

/// Adds the agent entry `[host.agents.NAME]` that runs `harness` on the login it keeps in `folder`.
pub(super) fn append_login_dir(
    store: &dyn ConfigStore,
    name: &str,
    harness: &str,
    folder: &Path,
) -> Result<(), Failed> {
    let mut table = Map::new();
    table.set("harness", harness);
    table.set("login_dir", &*folder.to_string_lossy());
    append_table(store, &["host", "agents"], name, &table)
}

/// One change to canoa.cfg, made in whatever format the file is in.
pub(crate) enum Change<'a> {
    /// The value at the path is this one, a table holding exactly its keys; the tables on the way are made.
    Set(&'a [&'a str], &'a Value),
    /// The key or the table at the path is gone.
    Remove(&'a [&'a str]),
}

/// `text` with `change` made, in its own format. A file in TOML is edited in place: its comments, its order and the way its
/// person spelled each name stay. A file in YAML or JSON, which has no layout of its own to keep, is read as a document and
/// written whole.
pub(crate) fn edit_cfg(path: &Path, text: &str, change: &Change<'_>) -> Result<String, Failed> {
    let format = format_of(path, text)?;
    if format != "toml" {
        return edit_document(path, text, &format, |table| change_tree(table, change));
    }
    let refused = |error: anycfg::Error| Failed::run(format!("{}: {error}", path.display()));
    let mut document = anycfg::Document::parse(text).map_err(refused)?;
    match change {
        Change::Set(at, value) => {
            let (at, value) = from_first_missing(&held(path, text)?, at, value);
            // Bytes have no place in a file a person writes by hand.
            document.set(
                at,
                &Walked::new(&value, Presentation::new().bytes(Bytes::Refuse)),
            )
        }
        Change::Remove(at) => document.remove(at).map(|_| ()),
    }
    .map_err(refused)?;
    document.to_text().map_err(refused)
}

/// The settings `text` holds.
fn held(path: &Path, text: &str) -> Result<Map, Failed> {
    if text.trim().is_empty() {
        return Ok(Map::new());
    }
    let options = anycfg::Options::new().name(file_name(path));
    let read = crate::format::read(text.as_bytes(), options)
        .map_err(|error| Failed::run(format!("{}: {error}", path.display())))?;
    Map::try_from(read).map_err(|_| {
        Failed::run(format!(
            "{}: the top level is not a table of settings",
            path.display()
        ))
    })
}

/// `value` at `at`, given as the first table on the way that `held` lacks, holding the rest. The editor puts a table after
/// the file's others, and below a comment that is all the file has, only when the table is what it is given.
// typed-boundary: free-form a setting of canoa.cfg has whatever shape the change gives it
fn from_first_missing<'a>(held: &Map, at: &'a [&'a str], value: &Value) -> (&'a [&'a str], Value) {
    let mut value = value.clone();
    let mut table = Some(held);
    for (depth, key) in at.iter().enumerate().take(at.len().saturating_sub(1)) {
        let Some(next) = table.and_then(|table| table.get(key)) else {
            for key in at[depth + 1..].iter().rev() {
                let mut outer = Map::new();
                outer.set(key, value);
                value = Value::from(outer);
            }
            return (&at[..=depth], value);
        };
        table = TryAsRef::<Map>::try_as_ref(next);
    }
    (at, value)
}

/// The table at `path` in a document, made when `make` is set.
fn tree_at<'a>(
    root: &'a mut Map,
    path: &[&str],
    make: bool,
) -> Result<Option<&'a mut Map>, Failed> {
    let mut at = root;
    for key in path {
        if !at.contains_key(key) {
            if !make {
                return Ok(None);
            }
            at.set(key, Map::new());
        }
        at = at
            .get_mut(key)
            .and_then(TryAsMut::<Map>::try_as_mut)
            .ok_or_else(|| Failed::run(format!("{key} is not a table")))?;
    }
    Ok(Some(at))
}

/// `change` made in a document read as a value.
fn change_tree(root: &mut Map, change: &Change<'_>) -> Result<(), Failed> {
    let (Change::Set(path, _) | Change::Remove(path)) = change;
    let (last, parents) = path
        .split_last()
        .ok_or_else(|| Failed::run("no key is named".to_owned()))?;
    match change {
        Change::Set(_, value) => {
            if let Some(at) = tree_at(root, parents, true)? {
                at.set(last, (*value).clone());
            }
        }
        Change::Remove(_) => {
            if let Some(at) = tree_at(root, parents, false)? {
                at.discard(last);
            }
        }
    }
    Ok(())
}

/// Adds the table `[section.NAME]` to the configuration.
///
/// # Errors
///
/// The configuration already has a table of that name, or the store refuses it.
pub(crate) fn append_table(
    store: &dyn ConfigStore,
    section: &[&str],
    name: &str,
    table: &Map,
) -> Result<(), Failed> {
    let mut at = section.to_vec();
    at.push(name);
    if holds(store, &at)? {
        return Err(Failed::usage(format!(
            "{CONFIG_FILE} has a table [{}] already",
            at.join(".")
        )));
    }
    apply(store, vec![set_op(&at, table)])
}

/// Whether the store holds a table at `at`.
fn holds(store: &dyn ConfigStore, at: &[&str]) -> Result<bool, Failed> {
    let held = store
        .get(Key::new(at.iter().copied()), &crate::reach::host())
        .map_err(|error| Failed::run(said(&error)))?;
    Ok(held.value.as_ref().is_some_and(is_table))
}

/// An op that makes the table at `at` hold `table`.
fn set_op(at: &[&str], table: &Map) -> Op {
    Op::set(at.iter().copied(), Value::from(table.clone()))
}

/// Makes `ops` in the store, all or none.
fn apply(store: &dyn ConfigStore, ops: Vec<Op>) -> Result<(), Failed> {
    store
        .change(Changes::of(ops), &crate::reach::host())
        .map(|_| ())
        .map_err(|error| Failed::usage(said(&error)))
}

/// What the store said, without the name of its status, which tells a person nothing.
fn said(error: &ProviderError) -> String {
    match error.message() {
        "" => error.to_string(),
        message => message.to_owned(),
    }
}

pub(crate) fn set_offered(
    store: &dyn ConfigStore,
    entry: &str,
    harness: &str,
    accounts: &[String],
    made: &[(&str, Value)],
) -> Result<(), Failed> {
    let at = ["host", "agents", entry];
    let fresh = !holds(store, &at)?;
    if fresh && accounts.is_empty() {
        return Ok(());
    }
    let list: List = accounts.iter().map(String::as_str).collect();
    let key = ["host", "agents", entry, "accounts"];
    let ops = if accounts.is_empty() {
        vec![Op::remove(key)]
    } else if fresh {
        let mut table = Map::new();
        table.set("harness", harness);
        for (name, value) in made {
            table.set(name, value.clone());
        }
        table.set("accounts", list);
        vec![set_op(&at, &table)]
    } else {
        vec![Op::set(key, Value::from(list))]
    };
    apply(store, ops)
}

pub(crate) fn set_pool(
    store: &dyn ConfigStore,
    name: &str,
    pool: &crate::config::PoolConfig,
) -> Result<(), Failed> {
    let mut table = Map::new();
    table.set("standard", pool.standard.as_str());
    table.set(
        "accounts",
        pool.accounts.iter().map(String::as_str).collect::<List>(),
    );
    match pool.strategies.as_slice() {
        [coqui_acp_pool::Strategy::RoundRobin] | [] => {}
        [one] => table.set("strategy", one.name()),
        many => table.set(
            "strategy",
            many.iter().map(|each| each.name()).collect::<List>(),
        ),
    }
    let at = ["host", "pools", name];
    apply(store, vec![set_op(&at, &table)])
}

pub(crate) fn set_table(
    store: &dyn ConfigStore,
    at: &[&str],
    table: Option<&Map>,
) -> Result<(), Failed> {
    match table {
        Some(table) => apply(store, vec![set_op(at, table)]),
        None => {
            if !holds(store, at)? {
                return Err(Failed::usage(format!(
                    "{CONFIG_FILE} does not hold [{}] as a table of its own: change it by hand",
                    at.join(".")
                )));
            }
            apply(store, vec![Op::remove(at.iter().copied())])
        }
    }
}

pub(super) fn remove_account(store: &dyn ConfigStore, name: &str) -> Result<(), Failed> {
    remove_table(store, &["host", "accounts"], name, "canoa accounts add")
}

pub(crate) fn remove_table(
    store: &dyn ConfigStore,
    section: &[&str],
    name: &str,
    writer: &str,
) -> Result<(), Failed> {
    let mut at = section.to_vec();
    at.push(name);
    if !holds(store, &at)? {
        return Err(Failed::usage(format!(
            "{CONFIG_FILE} does not hold [{}] as `{writer}` writes it: remove it from the file by hand",
            at.join(".")
        )));
    }
    apply(store, vec![Op::remove(at.iter().copied())])
}

#[cfg(test)]
pub(crate) fn remove_entry(store: &dyn ConfigStore, name: &str) -> Result<(), Failed> {
    let at = ["host", "agents", name];
    let held = store
        .get(Key::new(at), &crate::reach::host())
        .map_err(|error| Failed::run(error.to_string()))?;
    match held
        .value
        .as_ref()
        .and_then(guatiao::TryAsRef::<Map>::try_as_ref)
    {
        Some(entry) => {
            if entry.values().any(is_table) {
                return Err(Failed::usage(format!(
                    "[host.agents.{name}] has tables of its own: change {CONFIG_FILE} by hand"
                )));
            }
        }
        None => {
            return Err(Failed::usage(format!(
                "{CONFIG_FILE} has no [host.agents.{name}] as a table of its own: change it by hand"
            )));
        }
    }
    apply(store, vec![Op::remove(at)])
}

#[cfg(test)]
mod edit_tests;

#[cfg(all(feature = "yaml", feature = "json"))]
#[cfg(test)]
mod format_tests {
    use super::*;
    use crate::config::EntryKind;

    /// A rewrite of canoa.cfg leaves its mode as the person set it, a file only this user reads included.
    #[cfg(unix)]
    #[test]
    fn a_rewrite_of_canoa_cfg_keeps_its_mode() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = crate::test_isolation::temp_dir()
            .join(format!("canoa-accounts-mode-{}", std::process::id()));
        fs::create_dir_all(&dir).expect("directory");
        for mode in [0o600, 0o644] {
            let path = dir.join(format!("{mode:o}.cfg"));
            fs::write(&path, "[desktop]\nstart_hidden = true\n").expect("write");
            fs::set_permissions(&path, fs::Permissions::from_mode(mode)).expect("mode");
            write_cfg(&path, "[desktop]\nstart_hidden = false\n").expect("rewritten");
            let now = fs::metadata(&path).expect("metadata").permissions().mode() & 0o777;
            assert_eq!(now, mode, "{mode:o} became {now:o}");
            assert!(fs::read_to_string(&path).expect("read").contains("false"));
        }
        let _ = fs::remove_dir_all(&dir);
    }

    fn account() -> AccountConfig {
        AccountConfig {
            owner: None,
            kind: "api".to_owned(),
            id: "id-1".to_owned(),
            settings: None,
            route: None,
            keeping: crate::config::AccountKeeping::default(),
        }
    }

    /// `accounts add` and `remove` keep a YAML or JSON file in its format, with its marker or its extension.
    #[test]
    fn an_account_is_added_and_removed_in_the_files_own_format() {
        let dir = crate::test_isolation::temp_dir()
            .join(format!("canoa-accounts-format-{}", std::process::id()));
        fs::create_dir_all(&dir).expect("directory");
        for (name, text) in [
            ("a.cfg", "#!yaml\ndesktop:\n  start_hidden: true\n"),
            ("b.cfg", "#!json\n{\"desktop\": {\"start_hidden\": true}}\n"),
            ("c.yaml", "desktop:\n  start_hidden: true\n"),
            ("d.json", "{\"desktop\": {\"start_hidden\": true}}\n"),
            ("e.cfg", "[desktop]\nstart_hidden = true\n"),
        ] {
            let path = dir.join(name);
            fs::write(&path, text).expect("write");
            append_account(
                &crate::config_store::FileStore::at(&path),
                "work",
                &account(),
            )
            .expect(name);
            let written = fs::read_to_string(&path).expect("read");
            let marker = text.lines().next().filter(|line| line.starts_with("#!"));
            if let Some(marker) = marker {
                assert!(written.starts_with(marker), "{name}: {written}");
            } else {
                assert!(!written.starts_with("#!"), "{name}: {written}");
            }
            let config = Config::from_str_named(&written, name, Path::new(".")).expect(name);
            assert_eq!(config.accounts["work"].id, "id-1", "{name}");
            assert!(
                written.contains("start_hidden"),
                "{name}: the other tables stay"
            );
            remove_account(&crate::config_store::FileStore::at(&path), "work").expect(name);
            let after = fs::read_to_string(&path).expect("read");
            assert!(!after.contains("work"), "{name}: {after}");
            assert!(after.contains("start_hidden"), "{name}: {after}");
        }
        fs::remove_dir_all(dir).expect("cleanup");
    }

    /// An entry's offered accounts are set in a TOML, YAML or JSON file in that file's own format, whether the entry is there or not.
    #[test]
    fn the_accounts_an_entry_offers_are_set_in_the_files_own_format() {
        let dir = crate::test_isolation::temp_dir()
            .join(format!("canoa-offer-format-{}", std::process::id()));
        fs::create_dir_all(&dir).expect("directory");
        let offered = |text: &str, name: &str| {
            let config = Config::from_str_named(text, name, Path::new(".")).expect(name);
            let entry = config.entries.iter().find(|each| each.name == "Claude");
            match entry.map(|each| &each.kind) {
                Some(EntryKind::Harness {
                    harness, accounts, ..
                }) => Some((harness.clone(), accounts.clone())),
                _ => None,
            }
        };
        for (name, text) in [
            ("a.cfg", "#!yaml\ndesktop:\n  start_hidden: true\n"),
            ("b.cfg", "#!json\n{\"desktop\": {\"start_hidden\": true}}\n"),
            ("c.yaml", "desktop:\n  start_hidden: true\n"),
            ("e.cfg", "[desktop]\nstart_hidden = true\n"),
            (
                "f.cfg",
                "[host.agents.Claude]\n# the person's own\nharness = \"claude\"\ntitle = \"Mine\"\n\n[desktop]\nstart_hidden = true\n",
            ),
            (
                "g.cfg",
                "[host.agents.Claude]\nharness = \"claude\"\naccounts = [\"work\"]\n\n[desktop]\nstart_hidden = true\n",
            ),
        ] {
            let path = dir.join(name);
            fs::write(&path, text).expect("write");
            for who in ["work", "other"] {
                let mut made = account();
                made.id = format!("id-{who}");
                append_account(&crate::config_store::FileStore::at(&path), who, &made).expect(name);
            }
            let both = vec!["other".to_owned(), "work".to_owned()];
            set_offered(
                &crate::config_store::FileStore::at(&path),
                "Claude",
                "claude",
                &both,
                &[],
            )
            .expect(name);
            let written = fs::read_to_string(&path).expect("read");
            assert_eq!(
                offered(&written, name),
                Some(("claude".to_owned(), both.clone())),
                "{name}: {written}"
            );
            assert!(
                written.contains("start_hidden"),
                "{name}: other tables stay"
            );
            if name == "f.cfg" {
                assert!(written.contains("# the person's own") && written.contains("Mine"));
            }
            set_offered(
                &crate::config_store::FileStore::at(&path),
                "Claude",
                "claude",
                &["work".to_owned()],
                &[],
            )
            .expect(name);
            let written = fs::read_to_string(&path).expect("read");
            assert_eq!(
                offered(&written, name).map(|each| each.1),
                Some(vec!["work".to_owned()]),
                "{name}: {written}"
            );
            set_offered(
                &crate::config_store::FileStore::at(&path),
                "Claude",
                "claude",
                &[],
                &[],
            )
            .expect(name);
            let written = fs::read_to_string(&path).expect("read");
            assert_eq!(
                offered(&written, name).map(|each| each.1),
                Some(Vec::new()),
                "{name}: {written}"
            );
        }
        fs::remove_dir_all(dir).expect("cleanup");
    }

    /// Accounts added and offers made at the same moment all reach canoa.cfg: each reads the file the one before it wrote.
    #[test]
    fn changes_made_at_the_same_moment_do_not_undo_one_another() {
        let dir =
            crate::test_isolation::temp_dir().join(format!("canoa-writes-{}", std::process::id()));
        fs::create_dir_all(&dir).expect("directory");
        let path = dir.join("canoa.cfg");
        fs::write(&path, "[desktop]\nstart_hidden = true\n").expect("write");
        // Few enough that the last is well within the time a change waits for the others, on a busy machine too.
        std::thread::scope(|scope| {
            for index in 0..4 {
                let store = crate::config_store::FileStore::at(&path);
                scope.spawn(move || {
                    let mut made = account();
                    made.id = format!("id-{index}");
                    append_account(&store, &format!("a{index}"), &made).expect("added");
                    set_offered(
                        &store,
                        &format!("E{index}"),
                        "claude",
                        &[format!("a{index}")],
                        &[],
                    )
                    .expect("offered");
                });
            }
        });
        let written = fs::read_to_string(&path).expect("read");
        let config = Config::from_str_named(&written, "canoa.cfg", Path::new(".")).expect("reads");
        assert_eq!(config.accounts.len(), 4, "{written}");
        assert_eq!(config.entries.len(), 4, "{written}");
        assert!(written.contains("start_hidden"));
        fs::remove_dir_all(dir).expect("cleanup");
    }
}
