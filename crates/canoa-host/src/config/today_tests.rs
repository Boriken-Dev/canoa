//! A canoa.cfg written by hand, in each format, read as the host reads it and changed as the host changes it. The files under
//! `tests/vectors/config_today` are the input: they are never edited to suit a change of the reader.

#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

use super::*;
use canoa::config_store::{Changes, ConfigStore as _, Op, value_of};

fn vector(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/vectors/config_today")
        .join(name)
}

/// A folder of the test's own with a copy of the vector `name` as `canoa.cfg`, so that a change leaves the vector alone.
fn copy_of(name: &str, folder: &str) -> PathBuf {
    let dir = crate::test_isolation::temp_dir()
        .join(format!("canoa-today-{folder}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("directory");
    let file = dir.join("canoa.cfg");
    std::fs::copy(vector(name), &file).expect("copy");
    file
}

fn change_shell(file: &Path) {
    crate::config_store::FileStore::at(file)
        .change(
            Changes::of(vec![Op::set(
                ["host", "shell"],
                value_of(&serde_json::json!("bash")),
            )]),
            &crate::reach::host(),
        )
        .expect("the change is written");
}

/// What every table of the vectors says, read from the one configuration.
fn assert_what_the_files_say(config: &Config) {
    assert_eq!(
        config.origins,
        ["https://app.example", "https://canoa.example:8443"]
    );
    assert_eq!(config.shell.as_deref(), Some("pwsh"));
    assert_eq!(config.max_message_bytes, 8_388_608);
    assert_eq!(config.daemon_wait_seconds, 5);

    // Entries: the agents in the file's order, then the providers, then the tools.
    let names: Vec<&str> = config
        .entries
        .iter()
        .map(|entry| entry.name.as_str())
        .collect();
    assert_eq!(names, ["scripted", "claude", "echo", "pi"]);
    let scripted = config.entry("scripted").expect("an agent");
    assert_eq!(scripted.max_peers, 2);
    assert_eq!(scripted.title.as_deref(), Some("Scripted agent"));
    assert!(
        config.entry("claude").expect("a harness").title.is_none(),
        "a null is no title"
    );
    let EntryKind::Harness { accounts, .. } = &config.entry("claude").expect("a harness").kind
    else {
        panic!("a harness entry");
    };
    assert_eq!(accounts, &["work", "keys"]);
    assert!(matches!(
        config.entry("pi").expect("a tool").kind,
        EntryKind::Tool { .. }
    ));
    assert!(matches!(
        config.entry("echo").expect("a provider").kind,
        EntryKind::Provider { .. }
    ));
    assert!(matches!(
        config.entry("scripted").expect("an agent").kind,
        EntryKind::Agent { .. }
    ));

    // Accounts, pools, roles and profiles.
    let accounts: Vec<&str> = config.accounts.keys().map(String::as_str).collect();
    assert_eq!(accounts, ["work", "one", "two"]);
    assert_eq!(config.accounts["work"].kind, "claude-login");
    assert_eq!(config.accounts["work"].id, "id-work");
    assert_eq!(
        config.accounts["work"]
            .settings
            .as_ref()
            .expect("settings")
            .text("region"),
        Some("us")
    );
    assert!(config.accounts["one"].settings.is_none());
    assert_eq!(config.pools["keys"].standard, "anthropic-api");
    assert_eq!(config.pools["keys"].accounts, ["two", "one"]);
    assert!(config.profiles.contains_key("plan"));
    let role = &config.roles["planner"];
    assert_eq!(role.title.as_deref(), Some("Planner"));
    assert_eq!(
        role.strategies.as_slice(),
        [coqui_acp_pool::Strategy::Headroom]
    );
    assert_eq!(role.needs, ["chat"]);
    assert!(!role.stick && role.retry_task);
    assert_eq!(role.handover, Handover::Ask);
    assert_eq!(role.members.len(), 2);
    assert_eq!(role.members[0].id(), "claude/work/opus/high/plan");
    assert_eq!(role.members[0].stop_permille, Some(900));
    assert_eq!(role.members[1].account.as_deref(), Some("keys"));

    // The environment's own keys are the provider's settings.
    let environment = &config.environments["box"];
    assert_eq!(environment.kind, "ssh");
    assert_eq!(environment.exec_seconds, Some(30));
    assert_eq!(environment.settings.text("host"), Some("box.example"));
    assert_eq!(environment.settings.get::<u64>("port"), Some(2222));
    assert_eq!(environment.settings.text("user"), Some("builder"));

    // The web table, the mail service's table (kept in the file's order) and the usage and permission tables.
    let web = config.web.as_ref().expect("a web table");
    assert_eq!(web.listen, "127.0.0.1:7800".parse().expect("an address"));
    assert_eq!(web.hosts, ["canoa.example"]);
    assert!(web.office);
    assert_eq!(
        config.services["mail"],
        r#"{"tools":true,"accounts":{"work":{"backend":"ews"}}}"#
    );
    assert_eq!(
        config.limit_phrases.as_deref(),
        Some(&["rate limit".to_owned(), "quota".to_owned()][..])
    );
    assert_eq!(
        config.protected_paths.as_deref(),
        Some(&["secrets/".to_owned(), "*.pem".to_owned()][..])
    );
    assert!(config.keep_awake);

    // Notifications, with a notifier whose settings are its own.
    assert_eq!(
        config.notifications.routes["permission"],
        ["desktop", "phone"]
    );
    assert_eq!(config.notifications.routes["finished"], ["phone"]);
    let phone = &config.notifications.notifiers["phone"];
    assert_eq!(phone.provider, "ntfy");
    assert_eq!(phone.settings.text("topic"), Some("canoa-demo"));

    // Schedules, overlays, the pins and the policy in force.
    let nightly = &config.schedules["nightly"];
    assert_eq!(nightly.entry, "claude");
    assert_eq!(nightly.prompt, "Summarise the day.");
    assert_eq!(nightly.repeat, Repeat::Weekly);
    assert_eq!(nightly.weekdays, [1, 5]);
    assert_eq!(nightly.timeout_minutes, 30);
    assert_eq!(
        config.skill_pins["review"],
        "sha256:abababababababababababababababababababababababababababababababab"
    );
    assert_eq!(config.policy.name(), "mine");
    assert!(
        !config
            .policy
            .judge(canoa::policy::Fact::PlainHttp, true, "x")
            .is_refused(),
        "the rule reports and does not refuse"
    );

    // An extension's table, as JSON.
    assert_eq!(config.ext["proxy"]["endpoint"], "127.0.0.1:8899");
    assert_eq!(config.ext["proxy"]["route"], "localproxy");
}

#[test]
fn a_canoa_cfg_written_today_reads_the_same() {
    let toml = Config::load(&vector("canoa.cfg")).expect("the TOML file");
    assert_what_the_files_say(&toml);
    #[cfg(all(feature = "yaml", feature = "json"))]
    {
        let yaml = Config::load(&vector("canoa-yaml.cfg")).expect("the YAML file");
        let json = Config::load(&vector("canoa-json.cfg")).expect("the JSON file");
        assert_eq!(yaml, toml);
        assert_eq!(json, toml);
        assert_what_the_files_say(&yaml);
        assert_what_the_files_say(&json);
    }
    #[cfg(all(unix, feature = "portal", feature = "yaml", feature = "json"))]
    the_portal_reads_the_same_in_each_format();
}

/// The `[portal]` table of each file, read by the portal's own settings.
#[cfg(all(unix, feature = "portal", feature = "yaml", feature = "json"))]
fn the_portal_reads_the_same_in_each_format() {
    use crate::portal::Settings;
    use core::time::Duration;

    let read = |name: &str| {
        let table = crate::portal::admin::table_of(&vector(name))
            .expect("the file reads")
            .expect("a portal table");
        Settings::from_value(&guatiao::Value::from(table)).expect("the portal's settings")
    };
    let toml = read("canoa.cfg");
    assert_eq!(toml.idle, Duration::from_secs(600));
    assert_eq!(toml.session, Duration::from_secs(7200));
    assert_eq!(toml.max_hosts, 12);
    assert_eq!(toml.site.as_deref(), Some(Path::new("/srv/canoa/site")));
    assert_eq!(toml.authenticators.len(), 1);
    assert_eq!(toml.authenticators[0].provider, "coqui_access_system");
    assert_eq!(
        <&str>::try_from(&toml.authenticators[0].config["bind_password_env"]).ok(),
        Some("LDAP_PASSWORD")
    );
    assert_eq!(read("canoa-yaml.cfg"), toml);
    assert_eq!(read("canoa-json.cfg"), toml);
}

#[test]
fn a_change_keeps_every_other_byte_of_a_canoa_cfg_written_today() {
    let file = copy_of("canoa.cfg", "bytes");
    let before = std::fs::read_to_string(&file).expect("read");
    assert!(
        before.contains("shell = \"pwsh\"\n") && before.starts_with("# A canoa.cfg as a person"),
        "the copy is the vector"
    );
    change_shell(&file);
    let after = std::fs::read_to_string(&file).expect("read");
    assert_eq!(
        after,
        before.replace("shell = \"pwsh\"\n", "shell = \"bash\"\n"),
        "one line changed and every other byte, comments included, is as it was"
    );
    let config = Config::load(&file).expect("the changed file reads");
    assert_eq!(config.shell.as_deref(), Some("bash"));
    let _ = std::fs::remove_dir_all(file.parent().expect("a folder"));
}

#[cfg(all(feature = "yaml", feature = "json"))]
#[test]
fn the_yaml_and_json_written_today_stay_in_their_format() {
    for (name, first, folder) in [
        ("canoa-yaml.cfg", "#!yaml", "yaml"),
        ("canoa-json.cfg", "#!json", "json"),
    ] {
        let file = copy_of(name, folder);
        let was = Config::load(&file).expect("the file reads");
        change_shell(&file);
        let text = std::fs::read_to_string(&file).expect("read");
        assert_eq!(text.lines().next(), Some(first), "{name}: {text}");
        let mut expected = was.clone();
        expected.shell = Some("bash".to_owned());
        assert_eq!(
            Config::load(&file).expect("the changed file reads"),
            expected,
            "{name}: the change is the only difference"
        );
        let _ = std::fs::remove_dir_all(file.parent().expect("a folder"));
    }
}
