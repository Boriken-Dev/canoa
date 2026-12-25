//! The portal's settings are `[portal]` of canoa.cfg: read from the system's file (or the files `--config` names) and never from the
//! account's own, and `canoa portal config` reads and writes them.
#![cfg(all(unix, feature = "portal"))]
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("canoa-portal-config-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// `canoa portal ARGS` with `--config` the files named, and the account's own configuration folder in `home`.
fn run(config: &str, home: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_canoa"))
        .args(["portal", "--config", config])
        .args(args)
        .env("XDG_CONFIG_HOME", home)
        .env("HOME", home)
        .env_remove("CANOA_CONFIG")
        .output()
        .expect("canoa runs")
}

fn json(output: &Output) -> serde_json::Value {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("a JSON object")
}

#[test]
fn the_files_named_are_merged_and_the_higher_one_wins_key_by_key() {
    let dir = Folder::new("merge");
    let (low, high) = (dir.0.join("low.cfg"), dir.0.join("high.cfg"));
    std::fs::write(
        &low,
        "[portal]\nidle_seconds = 5\nhosts = [\"a.example\"]\n[host.web]\nlisten = \"127.0.0.1:1\"\n",
    )
    .unwrap();
    std::fs::write(&high, "[portal]\nidle_seconds = 9\n").unwrap();
    let both = format!("{}:{}", low.display(), high.display());
    let said = json(&run(&both, &dir.0, &["config", "get"]));
    assert_eq!(
        said,
        serde_json::json!({"idle_seconds": 9, "hosts": ["a.example"]})
    );
    let one = json(&run(&both, &dir.0, &["config", "get", "idle_seconds"]));
    assert_eq!(one, 9);
}

#[test]
fn set_checks_the_whole_table_first_and_writes_the_last_file_only() {
    let dir = Folder::new("set");
    let (low, high) = (dir.0.join("low.cfg"), dir.0.join("high.cfg"));
    std::fs::write(&low, "[portal]\nidle_seconds = 5\n").unwrap();
    std::fs::write(
        &high,
        "# the administrator's\n[desktop]\nstart_hidden = true\n",
    )
    .unwrap();
    let both = format!("{}:{}", low.display(), high.display());
    let done = run(&both, &dir.0, &["config", "set", "max_hosts", "7"]);
    assert!(
        done.status.success(),
        "{}",
        String::from_utf8_lossy(&done.stderr)
    );
    let written = std::fs::read_to_string(&high).unwrap();
    assert!(written.starts_with("# the administrator's\n"), "{written}");
    assert!(written.contains("max_hosts = 7"), "{written}");
    assert_eq!(
        std::fs::read_to_string(&low).unwrap(),
        "[portal]\nidle_seconds = 5\n"
    );

    // A value the portal would refuse is not written.
    let refused = run(&both, &dir.0, &["config", "set", "max_hosts", "0"]);
    assert!(!refused.status.success());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("max_hosts"));
    // A secret written out in a provider's config is refused, and the value is not printed.
    let secret = run(
        &both,
        &dir.0,
        &[
            "config",
            "set",
            "authenticators",
            "[{\"provider\":\"p\",\"config\":{\"bind_password\":\"hunter2\"}}]",
        ],
    );
    assert!(!secret.status.success());
    assert!(!String::from_utf8_lossy(&secret.stderr).contains("hunter2"));
    assert!(!std::fs::read_to_string(&high).unwrap().contains("hunter2"));

    let gone = run(&both, &dir.0, &["config", "unset", "max_hosts"]);
    assert!(gone.status.success());
    assert!(
        !std::fs::read_to_string(&high)
            .unwrap()
            .contains("max_hosts")
    );
}

#[test]
fn a_portal_table_in_the_accounts_own_file_is_ignored_with_a_word() {
    let dir = Folder::new("own");
    let own = dir.0.join("Canoa");
    std::fs::create_dir_all(&own).unwrap();
    std::fs::write(own.join("canoa.cfg"), "[portal]\nmin_uid = 1\n").unwrap();
    // No --config: the installed and the system's files, never the account's own.
    let said = Command::new(env!("CARGO_BIN_EXE_canoa"))
        .args(["portal", "config", "get"])
        .env("XDG_CONFIG_HOME", &dir.0)
        .env("HOME", &dir.0)
        .env_remove("CANOA_CONFIG")
        .output()
        .expect("canoa runs");
    let table = json(&said);
    assert!(table.get("min_uid").is_none(), "{table}");
    assert!(
        String::from_utf8_lossy(&said.stderr).contains("ignoring [portal]"),
        "{}",
        String::from_utf8_lossy(&said.stderr)
    );
}

#[test]
fn get_refuses_a_table_the_portal_would_not_start_with() {
    let dir = Folder::new("get-refused");
    let file = dir.0.join("canoa.cfg");
    std::fs::write(
        &file,
        "[portal]
idle_seconds = 5
[portal.instances]
x = 1
",
    )
    .unwrap();
    let said = run(file.to_str().unwrap(), &dir.0, &["config", "get"]);
    assert!(!said.status.success());
    let stderr = String::from_utf8_lossy(&said.stderr);
    assert!(
        stderr.contains("instances: a setting the portal does not know") && !stderr.contains(" x"),
        "{stderr}"
    );
    assert!(stderr.contains("would refuse to start"), "{stderr}");
    // The key can still be removed.
    let gone = run(
        file.to_str().unwrap(),
        &dir.0,
        &["config", "unset", "instances"],
    );
    assert!(gone.status.success());
    assert_eq!(
        json(&run(file.to_str().unwrap(), &dir.0, &["config", "get"])),
        serde_json::json!({"idle_seconds": 5})
    );
}

/// A canoa.cfg whose portal keeps its database in `dir`, with a range of its own and a `list` that names no instance.
fn people_config(dir: &Folder) -> (PathBuf, String) {
    let file = dir.0.join("canoa.cfg");
    std::fs::write(
        &file,
        format!(
            "[portal]\ndatabase = \"{}\"\n[portal.instances.settings]\nlist = \"/bin/true\"\n[portal.instances.identity]\nouter_base = 3000000000\nmap_size = 1000\npeople = 100\n",
            dir.0.join("portal.sqlite3").display()
        ),
    )
    .unwrap();
    let config = file.display().to_string();
    (file, config)
}

fn lines(output: &Output) -> Vec<serde_json::Value> {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

const OLD_PEOPLE: &str = "{\"key\":\"uid:7\",\"name\":\"ana\",\"slot\":0}\n{\"key\":\"uid:8\",\"name\":\"person\",\"slot\":3}\n{\"next\":4}\n";

#[test]
fn the_people_are_imported_listed_and_released_by_the_command_and_its_range_is_checked() {
    let dir = Folder::new("people");
    let old = dir.0.join("people.jsonl");
    std::fs::write(&old, OLD_PEOPLE).unwrap();
    let (_, config) = people_config(&dir);
    // Before an import the database is not there, and nobody is listed.
    assert!(lines(&run(&config, &dir.0, &["people", "list"])).is_empty());
    assert!(
        !dir.0.join("portal.sqlite3").exists(),
        "a list makes nothing"
    );
    let imported = lines(&run(
        &config,
        &dir.0,
        &["people", "import", old.to_str().unwrap()],
    ));
    assert_eq!(imported[0]["imported"], 2);
    let listed = lines(&run(&config, &dir.0, &["people", "list"]));
    assert_eq!(listed.len(), 2, "{listed:?}");
    assert_eq!(listed[0]["key"], "uid:7");
    assert_eq!(listed[0]["outer_start"], 3_000_000_000_u64);
    assert_eq!(listed[1]["outer_start"], 3_000_003_000_u64);
    assert_eq!(listed[1]["size"], 1000);
    // Nothing of this machine's own lies in a range this far up.
    assert!(lines(&run(&config, &dir.0, &["people", "check"])).is_empty());
    let released = lines(&run(&config, &dir.0, &["people", "release", "uid:7"]));
    assert_eq!(released[0]["found"], true);
    let after = lines(&run(&config, &dir.0, &["people", "list"]));
    assert_eq!(after.len(), 1);
    assert_eq!(after[0]["key"], "uid:8");
    let again = lines(&run(&config, &dir.0, &["people", "release", "uid:7"]));
    assert_eq!(again[0]["found"], false);
    // The old file is read and left where it was.
    assert_eq!(std::fs::read_to_string(&old).unwrap(), OLD_PEOPLE);
}

#[test]
fn an_import_that_cannot_be_made_whole_changes_nothing_and_says_why() {
    let dir = Folder::new("import-refused");
    let (_, config) = people_config(&dir);
    let import = |text: &str| {
        let old = dir.0.join("old.jsonl");
        std::fs::write(&old, text).unwrap();
        run(
            &config,
            &dir.0,
            &["people", "import", old.to_str().unwrap()],
        )
    };
    let refused = |output: &Output, word: &str| {
        assert!(!output.status.success(), "{output:?}");
        let said = String::from_utf8_lossy(&output.stderr).into_owned();
        assert!(said.contains(word), "{word}: {said}");
    };
    refused(
        &import("{\"key\":\"uid:7\",\"name\":\"ana\",\"slot\":0}\nnot json\n"),
        "line 2",
    );
    refused(
        &import(
            "{\"key\":\"uid:7\",\"name\":\"ana\",\"slot\":0}\n{\"key\":\"uid:7\",\"name\":\"ana\",\"slot\":1}\n",
        ),
        "uid:7",
    );
    refused(
        &import(
            "{\"key\":\"uid:7\",\"name\":\"ana\",\"slot\":2}\n{\"key\":\"uid:8\",\"name\":\"person\",\"slot\":2}\n",
        ),
        "slot 2",
    );
    let missing = run(&config, &dir.0, &["people", "import", "/no/such/file"]);
    refused(&missing, "/no/such/file");
    assert!(lines(&run(&config, &dir.0, &["people", "list"])).is_empty());
    // Into a table that holds people, nothing more comes in.
    assert!(import(OLD_PEOPLE).status.success());
    let again = import("{\"key\":\"uid:9\",\"name\":\"other\",\"slot\":0}\n");
    refused(&again, "already holds 2 people");
    assert_eq!(lines(&run(&config, &dir.0, &["people", "list"])).len(), 2);
}

#[test]
fn the_people_commands_are_refused_with_status_2_for_a_database_another_account_owns() {
    use std::os::unix::fs::MetadataExt as _;
    let dir = Folder::new("people-owner");
    let mine = dir.0.join("mine");
    std::fs::write(&mine, "").unwrap();
    // A file the system owns: only a user who is not root can be refused it.
    let theirs = Path::new("/etc/passwd");
    if std::fs::metadata(theirs).unwrap().uid() == std::fs::metadata(&mine).unwrap().uid() {
        eprintln!("skipped: this user owns /etc/passwd");
        return;
    }
    let file = dir.0.join("canoa.cfg");
    std::fs::write(
        &file,
        "[portal]\ndatabase = \"/etc/passwd\"\n[portal.instances.settings]\nlist = \"/bin/true\"\n",
    )
    .unwrap();
    let config = file.display().to_string();
    let old = dir.0.join("old.jsonl");
    std::fs::write(&old, OLD_PEOPLE).unwrap();
    for args in [
        vec!["people", "list"],
        vec!["people", "release", "uid:7"],
        vec!["people", "import", old.to_str().unwrap()],
    ] {
        let refused = run(&config, &dir.0, &args);
        assert_eq!(refused.status.code(), Some(2), "{args:?}: {refused:?}");
        assert!(
            String::from_utf8_lossy(&refused.stderr).contains("belongs to another account"),
            "{}",
            String::from_utf8_lossy(&refused.stderr)
        );
    }
    assert!(
        std::fs::read(theirs).unwrap().starts_with(b"root:"),
        "the file is as it was"
    );
}

#[test]
fn the_identity_keys_of_the_instances_are_read_and_a_range_that_cannot_be_used_is_refused() {
    let dir = Folder::new("identity");
    let file = dir.0.join("canoa.cfg");
    std::fs::write(&file, "[portal]\nidle_seconds = 5\n").unwrap();
    let config = file.display().to_string();
    let set = |key: &str, value: &str| run(&config, &dir.0, &["config", "set", key, value]);
    for (key, value) in [
        ("instances.identity.people", "50"),
        ("instances.identity.source", "generated"),
        ("instances.map", "when_possible"),
        ("instances.rights", "sudo"),
        ("instances.storage", "instance"),
        ("instances.pids", "64"),
    ] {
        let done = set(key, value);
        assert!(
            done.status.success(),
            "{key}: {}",
            String::from_utf8_lossy(&done.stderr)
        );
    }
    let said = json(&run(&config, &dir.0, &["config", "get", "instances"]));
    assert_eq!(said["identity"]["people"], 50);
    assert_eq!(said["rights"], "sudo");
    for (key, value, word) in [
        ("instances.identity.people", "0", "range"),
        ("instances.identity.outer_base", "4294967000", "4294967295"),
        ("instances.identity.map_size", "0", "range"),
        (
            "instances.identity.ledger",
            "/var/lib/canoa-portal/people.jsonl",
            "ledger",
        ),
        ("instances.identity.source", "invented", "source"),
        ("instances.identity.extra", "1", "extra"),
        ("instances.map", "sometimes", "map"),
        ("instances.rights", "wizard", "rights"),
        ("instances.storage", "cloud", "storage"),
    ] {
        let refused = set(key, value);
        assert!(!refused.status.success(), "{key} = {value}");
        assert!(
            String::from_utf8_lossy(&refused.stderr).contains(word),
            "{key}: {}",
            String::from_utf8_lossy(&refused.stderr)
        );
    }
}
