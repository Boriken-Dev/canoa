//! The providers over a vault in memory with settings of the test's own: never the person's.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "files are std's"
)]

use std::path::Path;
use std::sync::{Arc, LazyLock};

use canoa::reach::NoReach;
use canoa::secret_provider::{Keeping, LockState, Named, SecretProvider, Unlocking};
use canoa_guacara::{GuacaraSecrets, Offered, SWITCHES, built_in, offered};
use coqui_acp_api::ProcessSpawner;
use coqui_acp_api::guatiao::library::{Object, ProviderError, Registry};
use coqui_acp_api::guatiao::{Alloc, Status, Value};
use coqui_acp_harness::LocalSpawner;
use serde_json::json;

const MARKER: &str = "s3cret-marker";

static BUILT_IN: LazyLock<Arc<Registry>> = LazyLock::new(|| built_in().expect("registered"));

fn provider(id: &str) -> Offered {
    let found = offered(&BUILT_IN).into_iter().find(|each| each.id() == id);
    found.expect("offered")
}

fn settings(text: &serde_json::Value) -> Value {
    guatiao_serde::adapt::to_value_in(text, Alloc::rust()).expect("a value")
}

/// A vault in memory as the host makes one: anew for each call. `name` keeps the vaults of the tests apart.
fn open(name: &str, password: Option<&str>) -> GuacaraSecrets {
    open_with(name, password, &[])
}

/// The same with these switches on.
fn open_with(name: &str, password: Option<&str>, on: &[&str]) -> GuacaraSecrets {
    let field = |name: &str, value: &str| json!({"name": name, "value": value});
    let user = json!({"name": "username", "value": "ana", "kind": "text", "public": true});
    let mut table = json!({"items": [
        {"id": "mail", "title": "Work mail", "kind": "login",
         "fields": [user, field("password", MARKER), field("pin", "4711")]},
        {"id": "half#50%", "kind": "token", "fields": [field("token", "odd-name")]},
        {"id": "logon", "kind": "session", "fields": [field("token", MARKER)]},
        {"id": name, "kind": "session", "fields": []},
    ]});
    if let Some(password) = password {
        table["password"] = password.into();
    }
    for switch in on {
        table[*switch] = true.into();
    }
    let vault = provider("guacara-guacara_secrets_memory").open(name, &settings(&table));
    vault.expect("opens")
}

fn spawner() -> Object<dyn ProcessSpawner> {
    LocalSpawner::new().into_object()
}

fn get(vault: &GuacaraSecrets, name: &str) -> Result<Option<String>, ProviderError> {
    let held = vault.get(Named::new(name), spawner(), &NoReach)?;
    Ok(held.value.map(|value| value.expose().clone()))
}

fn put(vault: &GuacaraSecrets, name: &str, value: &str) -> Result<(), ProviderError> {
    vault.put(Keeping::new(name, value), spawner(), &NoReach)
}

fn forget(vault: &GuacaraSecrets, name: &str) -> Result<(), ProviderError> {
    vault.forget(Named::new(name), spawner(), &NoReach)
}

fn state(vault: &GuacaraSecrets) -> LockState {
    vault.lock(spawner(), &NoReach).expect("an answer").state
}

fn status<T: core::fmt::Debug>(answer: Result<T, ProviderError>) -> Status {
    let error = answer.expect_err("refused");
    assert!(
        !format!("{error:?}").contains(MARKER),
        "an error with a value"
    );
    error.status
}

#[test]
fn every_provider_of_the_kind_is_offered_with_its_own_settings() {
    let mut ids: Vec<String> = offered(&BUILT_IN).iter().map(Offered::id).collect();
    ids.sort();
    let own = [
        "bitwarden",
        "file",
        "guacara_secrets_memory",
        "remote",
        "system",
    ];
    assert_eq!(ids, own.map(|id| format!("guacara-{id}")));
    for each in offered(&BUILT_IN) {
        assert_eq!(each.info().problem(), None, "{}", each.id());
        assert!(!each.info().needs_person);
        assert!(each.schema().is_some(), "{}", each.id());
    }
    assert!(!provider("guacara-bitwarden").info().can_store);
    assert!(provider("guacara-file").info().can_store);
}

#[test]
fn a_secret_setting_comes_from_another_entry_and_the_identity_from_the_host() {
    let home = Path::new("home");
    for each in offered(&BUILT_IN) {
        let schema = serde_json::to_value(guatiao_serde::Serializable::from(
            each.schema().expect("a schema"),
        ))
        .expect("text");
        let properties = schema["properties"].as_object().expect("settings");
        for (name, field) in properties {
            assert_eq!(
                field["x-sensitive"] == true,
                field["x-from-secret"] == true,
                "{} {name}",
                each.id()
            );
        }
        let settled = each.settled(home);
        assert_eq!(settled.is_some(), each.reaches_out(), "{}", each.id());
        if let Some((setting, file)) = settled {
            assert!(!properties.contains_key(setting), "it is not asked for");
            assert!(Path::new(&file).starts_with(home));
        }
    }
    assert!(provider("guacara-remote").reaches_out());
    assert!(!provider("guacara-file").reaches_out());
}

#[test]
fn settings_that_are_refused_say_so_without_their_value() {
    let far = provider("guacara-remote");
    let refused = far.check(&settings(&json!({"address": "127.0.0.1:1"})));
    assert!(refused.expect_err("no id").contains("peer"));
    let refused = far.check(&settings(&json!({"adress": MARKER})));
    let why = refused.expect_err("no such setting");
    assert!(why.contains("adress") && !why.contains(MARKER), "{why}");
}

#[test]
fn an_item_is_read_by_its_name_and_a_field_after_it() {
    let vault = open("read", None);
    assert_eq!(get(&vault, "mail").unwrap().as_deref(), Some(MARKER));
    assert_eq!(get(&vault, "mail#pin").unwrap().as_deref(), Some("4711"));
    let odd = get(&vault, "half%2350%").unwrap();
    assert_eq!(odd.as_deref(), Some("odd-name"));
}

#[test]
fn an_item_that_is_absent_a_field_that_is_absent_and_a_locked_vault_stay_apart() {
    let vault = open("apart", None);
    assert_eq!(get(&vault, "nothing").unwrap(), None);
    // Never an empty value.
    let field = status(get(&vault, "mail#nothing"));
    assert_eq!(field, Status::GUATIAO_ERR_BAD_VALUE);
    let locked = open("apart", Some("open-sesame"));
    assert_eq!(status(get(&locked, "mail")), Status::GUATIAO_ERR_GONE);
    assert_eq!(status(get(&locked, "nothing")), Status::GUATIAO_ERR_GONE);
}

#[test]
fn a_session_of_a_computer_is_not_given_and_not_listed() {
    let vault = open("session", None);
    assert_eq!(status(get(&vault, "logon")), Status::GUATIAO_ERR_BAD_VALUE);
    let names = vault.names(spawner(), &NoReach).unwrap();
    assert!(
        names.names.is_empty(),
        "nothing is the host's yet: {names:?}"
    );
    let others: Vec<(&str, Option<&str>)> = names
        .others
        .iter()
        .map(|other| (other.name.as_str(), other.summary.as_deref()))
        .collect();
    assert_eq!(
        others,
        [("half%2350%", None), ("mail", Some("Work mail, ana"))]
    );
    assert!(!format!("{names:?}").contains(MARKER));
    for (name, _) in others {
        assert!(
            get(&vault, name).unwrap().is_some(),
            "{name} is read by the name it is listed by"
        );
    }
}

#[test]
fn what_the_host_keeps_is_listed_as_its_own_replaced_and_forgotten() {
    put(&open("keeps", None), "github token", "one").unwrap();
    put(&open("keeps", None), "github token", "two").unwrap();
    let vault = open("keeps", None);
    assert_eq!(get(&vault, "github token").unwrap().as_deref(), Some("two"));
    let names = vault.names(spawner(), &NoReach).unwrap();
    assert_eq!(names.names, ["github token"]);
    assert_eq!(names.others.len(), 2);
    forget(&vault, "github token").unwrap();
    assert_eq!(get(&vault, "github token").unwrap(), None);
    forget(&vault, "github token").unwrap();
}

#[test]
fn an_item_of_the_persons_is_neither_replaced_nor_forgotten() {
    let vault = open("persons", None);
    for refused in [
        put(&vault, "mail", "other"),
        put(&vault, "mail#pin", "1"),
        forget(&vault, "mail"),
    ] {
        assert_eq!(status(refused), Status::GUATIAO_ERR_BAD_VALUE);
    }
    assert_eq!(get(&vault, "mail").unwrap().as_deref(), Some(MARKER));
}

#[test]
fn a_session_is_used_and_listed_where_the_entry_says_so() {
    let vault = open_with("sessions on", None, &["use_sessions"]);
    assert_eq!(get(&vault, "logon").unwrap().as_deref(), Some(MARKER));
    let names = vault.names(spawner(), &NoReach).unwrap();
    assert!(names.others.iter().any(|other| other.name == "logon"));
    assert_eq!(
        status(put(&vault, "logon", "other")),
        Status::GUATIAO_ERR_BAD_VALUE,
        "that is the other switch"
    );
}

#[test]
fn an_item_of_the_persons_is_replaced_and_forgotten_where_the_entry_says_so() {
    let vault = open_with("others on", None, &["change_others"]);
    put(&vault, "mail", "other").unwrap();
    put(&vault, "mail#pin", "1").unwrap();
    assert_eq!(get(&vault, "mail").unwrap().as_deref(), Some("other"));
    assert_eq!(get(&vault, "mail#pin").unwrap().as_deref(), Some("1"));
    let names = vault.names(spawner(), &NoReach).unwrap();
    assert!(names.names.is_empty(), "it is still not the host's");
    assert_eq!(
        status(put(&vault, "nothing#pin", "1")),
        Status::GUATIAO_ERR_BAD_VALUE
    );
    assert_eq!(
        status(forget(&vault, "logon")),
        Status::GUATIAO_ERR_BAD_VALUE,
        "a session is the other switch's"
    );
    forget(&vault, "mail").unwrap();
    assert_eq!(get(&vault, "mail").unwrap(), None);
}

#[test]
fn what_is_held_back_says_which_setting_lets_it_and_the_form_has_it() {
    let vault = open("held back", None);
    let why =
        |answer: Result<(), ProviderError>| answer.expect_err("held back").message().to_owned();
    assert!(why(put(&vault, "mail", "x")).contains("change_others"));
    assert!(why(get(&vault, "logon").map(drop)).contains("use_sessions"));
    for each in offered(&BUILT_IN) {
        let schema = guatiao_serde::Serializable::from(each.schema().expect("a schema"));
        let schema = serde_json::to_value(schema).expect("text");
        for switch in SWITCHES {
            let field = &schema["properties"][switch.name];
            let has = each.reaches_out() || switch.name != "ask_for_agents";
            assert_eq!(
                field["default"] == false,
                has,
                "{} {}",
                each.id(),
                switch.name
            );
        }
    }
    let far = provider("guacara-remote");
    assert!(!far.asks_for_agents(&settings(&json!({}))));
    assert!(far.asks_for_agents(&settings(&json!({"ask_for_agents": true}))));
    let wrong = provider("guacara-file").check(&settings(&json!({"use_sessions": "yes"})));
    assert!(wrong.expect_err("not a word").contains("use_sessions"));
}

#[test]
fn a_vault_unlocked_for_one_call_is_open_for_the_next_and_not_for_other_settings() {
    let vault = || open("unlocked", Some("open-sesame"));
    let lock = vault().lock(spawner(), &NoReach).unwrap();
    assert_eq!(lock.state, LockState::Locked);
    assert!(lock.takes_secret);
    let wrong = vault().unlock(Unlocking::with("guess"), spawner(), &NoReach);
    assert_eq!(status(wrong), Status::GUATIAO_ERR_BAD_VALUE);
    assert_eq!(state(&vault()), LockState::Locked);
    let right = Unlocking::with("open-sesame");
    vault().unlock(right, spawner(), &NoReach).unwrap();
    assert_eq!(state(&vault()), LockState::Unlocked);
    assert_eq!(get(&vault(), "mail").unwrap().as_deref(), Some(MARKER));
    let other = open("unlocked too", Some("open-sesame"));
    assert_eq!(state(&other), LockState::Locked);
}

/// A file of the test's own, removed with its folder.
struct Dir(std::path::PathBuf);

impl Dir {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("canoa-guacara-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a directory");
        Self(dir)
    }

    fn vault(&self, place: &str, file: &str) -> GuacaraSecrets {
        let path = self.0.join(file).to_string_lossy().into_owned();
        let vault =
            provider("guacara-file").open(place, &settings(&json!({"path": path, "create": true})));
        vault.expect("opens")
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_sealed_file_is_made_by_the_password_it_is_first_unlocked_with() {
    let dir = Dir::new("made");
    let vault = || dir.vault("made", "mine.sealed");
    let lock = vault().lock(spawner(), &NoReach).unwrap();
    assert!(lock.state == LockState::Locked && lock.takes_secret && lock.makes_store);
    assert!(!dir.0.join("mine.sealed").exists(), "asking makes nothing");
    let empty = vault().unlock(Unlocking::with(""), spawner(), &NoReach);
    empty.expect_err("no password");
    assert!(!dir.0.join("mine.sealed").exists());
    vault()
        .unlock(Unlocking::with("open-sesame"), spawner(), &NoReach)
        .unwrap();
    assert_eq!(state(&vault()), LockState::Unlocked);
    put(&vault(), "api", MARKER).unwrap();
    assert_eq!(get(&vault(), "api").unwrap().as_deref(), Some(MARKER));

    // Closed, it is a vault like any other: the password opens it and makes nothing.
    canoa_guacara::close("made");
    let lock = vault().lock(spawner(), &NoReach).unwrap();
    assert!(lock.state == LockState::Locked && lock.takes_secret && !lock.makes_store);
    let wrong = vault().unlock(Unlocking::with("guess"), spawner(), &NoReach);
    assert_eq!(status(wrong), Status::GUATIAO_ERR_BAD_VALUE);
    vault()
        .unlock(Unlocking::with("open-sesame"), spawner(), &NoReach)
        .unwrap();
    assert_eq!(get(&vault(), "api").unwrap().as_deref(), Some(MARKER));
}

#[test]
fn an_entry_whose_settings_change_lets_go_of_the_vault_it_had_open() {
    let dir = Dir::new("changed");
    let open = |place: &str, file: &str| dir.vault(place, file);
    open("mine", "one.sealed")
        .unlock(Unlocking::with("open-sesame"), spawner(), &NoReach)
        .unwrap();
    assert_eq!(state(&open("mine", "one.sealed")), LockState::Unlocked);
    assert_eq!(
        state(&open("another", "one.sealed")),
        LockState::Locked,
        "what one entry has open is not open for another"
    );
    assert_eq!(state(&open("mine", "two.sealed")), LockState::Locked);
    assert_eq!(state(&open("mine", "one.sealed")), LockState::Locked);
}
