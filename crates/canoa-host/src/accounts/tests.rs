//! Tests of the host's accounts: where the logins rest, the newer-wins rule, the lease and the endpoint check.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::SystemTime;

use coqui_acp_api::{AccountKindInfo, AccountLoss, AccountRenewal, Credentials};

use super::*;
use crate::config::AccountConfig;

/// A directory of its own that goes with the test.
struct Dir(PathBuf);

impl Dir {
    fn new() -> Self {
        let dir = Self::fresh_path();
        fs::create_dir_all(&dir).expect("a directory");
        Self(dir)
    }

    fn fresh_path() -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |since| since.as_nanos());
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        crate::test_isolation::temp_dir().join(format!(
            "canoa-accounts-{}-{stamp}-{number}",
            std::process::id()
        ))
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn accounts(dir: &Dir) -> Arc<Accounts> {
    Accounts::in_files(&dir.0.join("accounts"))
}

fn credentials(access: &str) -> Credentials {
    let mut credentials = Credentials::new();
    credentials.insert("credentials_file", format!("{{\"access\":\"{access}\"}}"));
    credentials
}

fn renewal(
    id: &str,
    from: u64,
    sequence: u64,
    access: &str,
    expires: Option<&str>,
) -> AccountRenewal {
    let mut renewal = AccountRenewal::new(id, from, sequence, credentials(access));
    renewal.expires_at = expires.map(str::to_owned);
    renewal
}

/// The one credential of `record` these tests keep.
fn held(record: &Record) -> &str {
    record.parts["credentials_file"].expose()
}

fn stored(accounts: &Accounts, id: &str) -> Record {
    accounts.load(id).expect("reads").expect("there")
}

#[test]
fn a_login_stored_or_forgotten_tells_the_setup_to_read_again() {
    let dir = Dir::new();
    let accounts = accounts(&dir);
    let before = crate::setup::generation();
    accounts
        .store_login("a", &credentials("1"), None)
        .expect("stored");
    let stored = crate::setup::generation();
    assert!(stored > before, "a sign-in");
    accounts.forget_credentials("a").expect("forgotten");
    assert!(crate::setup::generation() > stored, "a sign-out");
}

#[test]
fn a_lost_login_marks_the_account_and_keeps_the_stored_copy_for_the_next_start() {
    let dir = Dir::new();
    let accounts = accounts(&dir);
    accounts
        .store_login("a", &credentials("1"), None)
        .expect("stored");
    accounts.lost(
        1,
        "a",
        1,
        &AccountLoss::new("a", 1, "the harness deleted its login"),
    );
    let record = stored(&accounts, "a");
    assert!(record.needs_sign_in);
    assert_eq!(held(&record), "{\"access\":\"1\"}");

    // The next start is handed the stored copy.
    let config = config("a");
    let mut info = AccountKindInfo::new("claude-login", "Claude");
    info.state_dir = true;
    let held = accounts
        .begin("work", &config, &info, Runs::plain("claude"), "a test")
        .expect("held");
    assert_eq!(
        held.grant().credentials.expose().get("credentials_file"),
        Some("{\"access\":\"1\"}")
    );
    // A sign-in replaces the copy and clears the mark.
    accounts
        .store_login("a", &credentials("2"), None)
        .expect("stored");
    assert!(!stored(&accounts, "a").needs_sign_in);
}

#[test]
fn an_account_that_rotates_is_held_by_one_connection_at_a_time() {
    let dir = Dir::new();
    let accounts = accounts(&dir);
    accounts
        .store_login("a", &credentials("1"), None)
        .expect("stored");
    let config = config("a");
    let mut rotating = AccountKindInfo::new("claude-login", "Claude");
    rotating.rotates = true;
    rotating.state_dir = true;

    let first = accounts
        .begin(
            "work",
            &config,
            &rotating,
            Runs::plain("claude"),
            "the first",
        )
        .expect("held");
    match accounts.begin(
        "work",
        &config,
        &rotating,
        Runs::plain("claude"),
        "the second",
    ) {
        Err(Refusal::InUse(holder)) => {
            assert!(holder.starts_with("the first (Canoa on "), "{holder}")
        }
        other => panic!("a second holder: {other:?}"),
    }
    assert!(accounts.held("a"));
    // Neither signing in again nor removing it can take it from the first.
    assert!(accounts.exclusive("a").is_err());
    drop(first);
    assert!(!accounts.held("a"));
    let second = accounts
        .begin(
            "work",
            &config,
            &rotating,
            Runs::plain("claude"),
            "the second",
        )
        .expect("held after");
    drop(second);

    // A kind that does not rotate is shared.
    accounts
        .store_login("b", &credentials("1"), None)
        .expect("stored");
    let config = self::config("b");
    let mut shared = AccountKindInfo::new("claude-login", "Claude");
    shared.state_dir = true;
    let one = accounts
        .begin("work", &config, &shared, Runs::plain("claude"), "one")
        .expect("held");
    let two = accounts
        .begin("work", &config, &shared, Runs::plain("claude"), "two")
        .expect("held too");
    drop((one, two));
}

#[test]
fn the_files_a_provider_placed_go_with_the_last_connection() {
    let dir = Dir::new();
    let accounts = accounts(&dir);
    accounts
        .store_login("a", &credentials("1"), None)
        .expect("stored");
    let config = config("a");
    let mut shared = AccountKindInfo::new("claude-login", "Claude");
    shared.state_dir = true;
    let one = accounts
        .begin("work", &config, &shared, Runs::plain("claude"), "one")
        .expect("held");
    let two = accounts
        .begin("work", &config, &shared, Runs::plain("claude"), "two")
        .expect("held too");
    let state = accounts.state_dir("a");
    let place = |held: &Held| {
        held.spawner(|_| {})
            .write_file(
                ".credentials.json",
                coqui_acp_api::guatiao::Secret::new(coqui_acp_api::SecretBytes::new(b"x".to_vec())),
                true,
            )
            .expect("placed");
    };
    place(&one);
    assert!(state.join(".credentials.json").is_file());
    drop(one);
    assert!(
        state.join(".credentials.json").is_file(),
        "the second still uses it"
    );
    drop(two);
    assert!(
        !state.join(".credentials.json").exists(),
        "the last took it away"
    );
}

fn endpoint_kind() -> AccountKindInfo {
    use serde_json::json;
    let mut info = AccountKindInfo::new("gateway", "Gateway");
    info.settings = guatiao_serde::from_serde(json!({
        "type": "object",
        "properties": {"base_url": {"type": "string"}},
    }))
    .expect("a schema");
    info.endpoints =
        vec![coqui_acp_api::EndpointSlot::new(coqui_acp_api::MODEL_API).key("base_url")];
    info
}

fn settings_of_address(address: &str) -> crate::config::Settings {
    use serde_json::json;
    crate::config::Settings::literal(
        json!({"base_url": address})
            .as_object()
            .cloned()
            .expect("a table"),
    )
}

#[test]
fn a_setting_marked_write_only_is_a_credential_as_one_marked_sensitive_is() {
    use serde_json::json;
    for mark in ["writeOnly", "x-sensitive"] {
        let mut info = endpoint_kind();
        info.settings = guatiao_serde::from_serde(json!({
            "type": "object",
            "properties": {"token": {"type": "string", mark: true}},
        }))
        .expect("a schema");
        let table = json!({"token": "typed"});
        let settings =
            crate::config::Settings::literal(table.as_object().cloned().expect("a table"));
        let why = check_settings(&info, Some(&settings), &canoa::policy::Policy::shipped())
            .expect_err("a credential in canoa.cfg");
        assert!(why.contains("token is a credential"), "{mark}: {why}");
    }
}

#[test]
fn an_endpoint_is_any_http_or_https_address_and_plain_http_beyond_this_machine_is_told_of() {
    let info = endpoint_kind();
    for good in [
        "https://llm.example",
        "https://llm.example:8443/v1",
        "http://127.0.0.1:8080",
        "http://localhost/x",
        "http://[::1]:9",
        "http://192.0.2.11:4000",
        "http://llm.example",
    ] {
        let settings = settings_of_address(good);
        assert_eq!(
            check_settings(&info, Some(&settings), &canoa::policy::Policy::shipped()),
            Ok(()),
            "{good}"
        );
    }
    for bad in [
        "ftp://llm.example",
        "llm.example",
        "https://",
        "https://user@llm.example",
    ] {
        let settings = settings_of_address(bad);
        assert!(
            check_settings(&info, Some(&settings), &canoa::policy::Policy::shipped()).is_err(),
            "{bad}"
        );
    }
    for quiet in ["https://llm.example", "http://127.0.0.1:8080"] {
        let settings = settings_of_address(quiet);
        assert!(
            address_notes(
                "gw",
                &info,
                Some(&settings),
                &canoa::policy::Policy::shipped()
            )
            .is_empty(),
            "{quiet}"
        );
    }
    let settings = settings_of_address("http://192.0.2.11:4000");
    let notes = address_notes(
        "gw",
        &info,
        Some(&settings),
        &canoa::policy::Policy::shipped(),
    );
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(
        notes[0].starts_with("account gw: base_url is plain http to 192.0.2.11"),
        "{notes:?}"
    );
}

fn config(id: &str) -> AccountConfig {
    AccountConfig {
        owner: None,
        kind: "claude-login".to_owned(),
        id: id.to_owned(),
        settings: None,
        route: None,
        keeping: crate::config::AccountKeeping::default(),
    }
}

mod more;

/// The clock behind a directory's name ticks more slowly than tests start, so the name alone is not unique: two tests that
/// began together shared a directory, and one's cleanup removed the other's files.
#[test]
fn directories_made_at_the_same_moment_are_different() {
    const THREADS: usize = 8;
    const ROUNDS: usize = 500;
    let start = std::sync::Barrier::new(THREADS);
    let made = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..THREADS {
            scope.spawn(|| {
                for _ in 0..ROUNDS {
                    start.wait();
                    let path = Dir::fresh_path();
                    made.lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .push(path);
                }
            });
        }
    });
    let made = made.into_inner().unwrap_or_else(PoisonError::into_inner);
    let distinct: std::collections::HashSet<_> = made.iter().collect();
    assert_eq!(distinct.len(), made.len(), "two directories got one name");
}

fn a_record() -> Record {
    let mut record = Record::default();
    record.parts = parts_of(&credentials("3"));
    record
}

fn no_bus() -> Result<(), String> {
    Err("the operating system's credential store is not available (no session bus)".to_owned())
}

/// The configuration a host with `text` for canoa.cfg has.
fn config_of(text: &str) -> crate::config::Config {
    crate::config::Config::from_str_in(text, &crate::test_isolation::temp_dir())
        .expect("canoa.cfg parses")
}

#[test]
fn auto_keeps_accounts_in_a_sealed_file_and_says_why_when_the_store_does_not_answer() {
    let dir = Dir::new();
    let accounts = Accounts::open_probing(&config_of(""), &dir.0, &no_bus).expect("opens on files");
    let note = accounts.note().expect("a note");
    assert!(
        note.starts_with("non-default: [secrets] accounts is auto and "),
        "{note}"
    );
    assert!(note.contains("no session bus"), "{note}");
    assert!(accounts.save("one", &a_record()).is_ok());
    assert_eq!(held(&stored(&accounts, "one")), "{\"access\":\"3\"}");
    assert!(holds_a_vault(&dir.0));
    let sealed = fs::read(dir.0.join("secrets").join("vault.guacara")).expect("read");
    assert!(
        !sealed.windows(6).any(|part| part == b"access"),
        "in the clear"
    );
}

#[test]
fn naming_the_system_store_where_it_does_not_answer_is_refused_in_plain_words() {
    let dir = Dir::new();
    let error = Accounts::open_probing(
        &config_of(
            "[secrets]
accounts = \"system\"
",
        ),
        &dir.0,
        &no_bus,
    )
    .expect_err("there is no store to keep them in");
    let said = error.to_string();
    assert!(
        said.starts_with("[secrets] accounts is \"system\""),
        "{said}"
    );
    assert!(
        said.contains("\"auto\"") && said.contains("\"file\""),
        "{said}"
    );
    // `file` and `auto` still open on the same host.
    assert!(
        Accounts::open_probing(
            &config_of(
                "[secrets]
accounts = \"file\"
"
            ),
            &dir.0,
            &no_bus
        )
        .is_ok()
    );
}

#[test]
fn auto_uses_the_operating_systems_store_when_it_answers() {
    let dir = Dir::new();
    let accounts = Accounts::open_probing(&config_of(""), &dir.0, &|| Ok(())).expect("opens");
    assert!(accounts.note().is_none());
    // Nothing is written to the operating system's store: the choice is what is checked.
    assert_eq!(accounts.entry, "system");
}

#[test]
fn an_explicit_file_choice_is_noted_and_an_entry_the_person_made_is_not() {
    let dir = Dir::new();
    let files = Accounts::open_probing(
        &config_of("[secrets]\naccounts = \"file\"\n"),
        &dir.0,
        &no_bus,
    )
    .expect("opens");
    assert!(
        files
            .note()
            .expect("a note")
            .contains("[secrets] accounts is file")
    );
    let other = Dir::new();
    let folder = other.0.join("mine");
    let text = format!(
        "[secrets]\naccounts = \"mine\"\n[secrets.providers.mine]\nprovider = \"file\"\npath = {:?}\ncreate = true\n",
        folder.to_string_lossy().replace('\\', "/")
    );
    let chosen = Accounts::open_probing(&config_of(&text), &other.0, &no_bus).expect("opens");
    assert!(chosen.note().is_none());
    // It is opened with a password of the person's, which nobody gave here.
    let locked = chosen.save("one", &a_record()).expect_err("locked");
    assert!(!locked.to_string().is_empty());
    assert!(!holds_a_vault(&other.0));
}

#[test]
fn the_sealed_files_are_under_the_home_of_the_host_that_keeps_them() {
    let first = Dir::new();
    let second = Dir::new();
    let text = "[secrets]\naccounts = \"file\"\n";
    let a = Accounts::open_probing(&config_of(text), &first.0, &no_bus).expect("opens");
    let b = Accounts::open_probing(&config_of(text), &second.0, &no_bus).expect("opens");
    a.save("same", &a_record()).expect("saved");
    assert!(holds_a_vault(&first.0));
    assert!(!holds_a_vault(&second.0));
    assert!(b.load("same").expect("reads").is_none());
}

#[test]
fn an_entry_that_keeps_nothing_it_is_given_cannot_hold_the_accounts() {
    let dir = Dir::new();
    let refused = Accounts::open_probing(
        &config_of("[secrets]\naccounts = \"form\"\n"),
        &dir.0,
        &no_bus,
    )
    .and_then(|accounts| accounts.save("one", &a_record()));
    assert!(refused.is_err());
    let unknown = Accounts::open_probing(
        &config_of("[secrets]\naccounts = \"ghost\"\n"),
        &dir.0,
        &no_bus,
    );
    assert!(unknown.is_err());
}

/// Whether the home's own vault is there.
fn holds_a_vault(home: &std::path::Path) -> bool {
    home.join("secrets").join("vault.guacara").is_file()
}

#[test]
fn a_preview_names_the_directory_the_settings_and_the_standards_with_no_credential_and_makes_nothing()
 {
    let dir = Dir::new();
    let accounts = accounts(&dir);
    let mut info = AccountKindInfo::new("claude-login", "Claude");
    info.state_dir = true;
    let grant = accounts.preview(&config("id-p"), &info, Runs::plain("claude"));
    let expected = accounts.state_dir("id-p");
    assert_eq!(
        grant.state_dir.as_deref(),
        Some(expected.to_string_lossy().as_ref())
    );
    assert!(grant.credentials.expose().is_empty());
    assert!(!expected.exists(), "a preview makes no directory");
    // The login the program has where it runs has no directory of the host's.
    let mut login = config("id-p");
    login.kind = coqui_acp_api::HARNESS_LOGIN.to_owned();
    assert!(
        accounts
            .preview(&login, &info, Runs::plain("claude"))
            .state_dir
            .is_none()
    );
}

/// Every harness has an account called `local`, so usage is recorded under an id that names the harness too; any other account is
/// recorded under its own id.
#[test]
fn the_local_account_of_each_harness_is_recorded_under_an_id_of_its_own() {
    let dir = Dir::new();
    let accounts = accounts(&dir);
    let login = AccountKindInfo::new(coqui_acp_api::HARNESS_LOGIN, "The login it has");
    let held = |harness: &str| {
        let local = AccountConfig::local(harness);
        let held = accounts
            .begin("local", &local, &login, Runs::plain(harness), "a test")
            .expect("held");
        assert_eq!(held.usage_id(), local.usage_id());
        held.usage_id()
    };
    let (claude, codex) = (held("claude"), held("codex"));
    assert_eq!(claude, "local:claude");
    assert_eq!(codex, "local:codex");

    accounts
        .store_login("id-p", &credentials("1"), None)
        .expect("stored");
    let own = config("id-p");
    let key = AccountKindInfo::new("claude-login", "Claude");
    let held = accounts
        .begin("work", &own, &key, Runs::plain("claude"), "a test")
        .expect("held");
    assert_eq!(held.usage_id(), "id-p");
    assert_eq!(own.usage_id(), "id-p");
}

/// An account that names an address and the form of its key for each standard is given each harness the address and the key of the
/// standard that harness applies it as, and the account's maker is given what the account holds.
#[test]
fn a_harness_is_given_the_address_and_the_key_form_the_account_names_for_the_standard_it_applies() {
    use coqui_acp_api::{Accepted, AcceptedSlot, AccountCatalog, standard};
    use serde_json::{Value as Json, json};

    let dir = Dir::new();
    let accounts = accounts(&dir);
    accounts
        .store_login("gw", &Credentials::from_iter([("api_key", "k")]), None)
        .expect("stored");
    let mut info = AccountKindInfo::new("gateway", "Gateway")
        .provides([standard::OPENAI_API, standard::ANTHROPIC_API]);
    info.settings = guatiao_serde::from_serde(json!({
        "type": "object",
        "properties": {
            "base_url": {"type": "string"},
            "standards": {"type": "array", "items": {"type": "string"}, "x-provides": true},
            "by_standard": {"type": "object", "x-by-standard": true},
        },
    }))
    .expect("a schema");
    info.endpoints =
        vec![coqui_acp_api::EndpointSlot::new(coqui_acp_api::MODEL_API).key("base_url")];
    let account = AccountConfig {
        owner: None,
        kind: "gateway".to_owned(),
        id: "gw".to_owned(),
        settings: Some(crate::config::Settings::literal(
            json!({
                "base_url": "https://gw.example/default",
                "standards": ["openai-api", "anthropic-api"],
                "by_standard": {
                    "openai-api": {"base_url": "https://gw.example/v1"},
                    "anthropic-api": {"base_url": "https://gw.example", "credential": "auth_token"},
                },
            })
            .as_object()
            .cloned()
            .expect("a table"),
        )),
        route: None,
        keeping: crate::config::AccountKeeping::default(),
    };
    let catalog = |standard: &str, credential: &str| {
        let mut catalog = AccountCatalog::new();
        catalog.accepts = vec![
            Accepted::new(standard)
                .slot(AcceptedSlot::new(credential, "own-key").base_url("base_url", None)),
        ];
        catalog
    };
    let run = |harness: &str, catalog: &AccountCatalog| {
        let runs = Runs {
            harness,
            catalog: Some(catalog),
            makers: None,
            provider: None,
        };
        let held = accounts
            .begin("gw", &account, &info, runs, "holder")
            .expect("held");
        let grant = held.grant();
        let settings = guatiao_serde::adapt::from_value::<Json>(&grant.settings).expect("JSON");
        let keys: Vec<String> = grant.credentials.expose().keys().cloned().collect();
        let preview = accounts.preview(&account, &info, runs);
        let previewed = guatiao_serde::adapt::from_value::<Json>(&preview.settings).expect("JSON");
        assert_eq!(previewed, settings, "a profile is told what the harness is");
        // The maker is given what the account holds, whichever harness runs it.
        let maker = held.provider_grant();
        assert_eq!(
            maker
                .credentials
                .expose()
                .keys()
                .cloned()
                .collect::<Vec<_>>(),
            ["api_key"]
        );
        let made = guatiao_serde::adapt::from_value::<Json>(&maker.settings).expect("JSON");
        assert_eq!(made["base_url"], "https://gw.example/default");
        assert!(made.get("by_standard").is_some() && made.get("standards").is_none());
        (settings, keys)
    };
    let (settings, keys) = run("codex", &catalog("openai-api", "api_key"));
    assert_eq!(settings, json!({"base_url": "https://gw.example/v1"}));
    assert_eq!(keys, ["api_key"]);
    let (settings, keys) = run("claude", &catalog("anthropic-api", "api_key"));
    assert_eq!(settings, json!({"base_url": "https://gw.example"}));
    assert_eq!(keys, ["auth_token"], "the key as a bearer token");
}

#[test]
fn a_policy_decides_what_becomes_of_a_login_and_of_plain_http_in_an_account_address() {
    use canoa::policy::{Fact, Policy};
    let info = endpoint_kind();
    let login = settings_of_address("https://user:secret@llm.example");
    // The shipped policy refuses a login, and names itself, the rule and the setting.
    let why = check_settings(&info, Some(&login), &Policy::shipped()).expect_err("refused");
    for part in ["policy default", "address.login", "base_url"] {
        assert!(why.contains(part), "{why}");
    }
    assert!(!why.contains("secret"), "{why}");
    // A person's policy that expects nothing of it lets the account through.
    let lets = Policy::shipped().without(Fact::AddressLogin);
    assert_eq!(check_settings(&info, Some(&login), &lets), Ok(()));
    // Plain http beyond this computer is told of by the shipped policy and refused when a rule says refuse.
    let plain = settings_of_address("http://192.0.2.11:4000");
    let refusing = Policy::shipped().with(
        Fact::PlainHttp,
        coqui_builder::Rule::new(coqui_builder::Expect::Equal("false".into())).refusing(),
    );
    let why = check_settings(&info, Some(&plain), &refusing).expect_err("refused");
    assert!(
        why.contains("policy default") && why.contains("network.plain_http"),
        "{why}"
    );
    assert!(
        address_notes(
            "gw",
            &info,
            Some(&plain),
            &Policy::shipped().without(Fact::PlainHttp)
        )
        .is_empty()
    );
}
