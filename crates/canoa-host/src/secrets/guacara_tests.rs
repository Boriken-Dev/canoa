//! Guácara's vaults as entries of `[secrets.providers]`: offered with their own settings, checked as they are saved, and closed to
//! another program's in what an agent started. Nothing here is the person's own: no usual door is asked, and files are the test's.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "files are std's"
)]

use std::path::PathBuf;
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use canoa::connection_layer::NearbyVault;
use canoa::secret_provider::LockState;
use canoa_guacara::Nearby;
use serde_json::{Value, json};

use super::catalog::{BUILT_IN, Catalog};
use super::closed::WHY;
use super::vault::{Kept, Opened, Vault};

struct Dir(PathBuf);

impl Dir {
    fn new(tag: &str) -> Self {
        let dir = crate::test_isolation::temp_dir()
            .join(format!("canoa-vaults-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a directory");
        Self(dir)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn vault(dir: &Dir, section: &Value, for_agent: bool) -> Arc<Vault> {
    let catalog = Catalog::carried_in(None);
    Vault::standalone_in(catalog, Some(section.clone()), &dir.0, for_agent)
}

#[test]
fn guacaras_providers_are_offered_and_the_two_every_host_has_are_its_own() {
    let catalog = Catalog::carried_in(None);
    let listed = catalog.list();
    let ids: Vec<&str> = listed.iter().map(|each| each.id.as_str()).collect();
    for id in ["system", "file", "guacara-remote"] {
        assert!(ids.contains(&id), "{id} of {ids:?}");
    }
    assert_eq!(ids.iter().filter(|id| id.contains("file")).count(), 1);
    let bitwarden = listed.iter().find(|each| each.id == "guacara-bitwarden");
    let bitwarden = bitwarden.expect("offered");
    assert_eq!(bitwarden.origin, BUILT_IN);
    let members = bitwarden.schema.as_ref().expect("a schema").members();
    assert!(members.contains("email") && members.contains("password"));
    let given = catalog.secret_sourced_settings("guacara-bitwarden");
    assert!(given.contains(&"password".to_owned()), "{given:?}");
}

#[test]
fn an_entry_is_refused_with_a_secret_written_in_it_or_a_setting_the_provider_lacks() {
    let dir = Dir::new("checked");
    let vault = vault(&dir, &json!({}), false);
    let check = |entry: Value| {
        let section = json!({"providers": {"mine": entry}});
        vault.check_section(&section, &section)
    };
    let path = dir.0.join("mine.guacara").to_string_lossy().into_owned();
    check(json!({"provider": "file", "path": path})).expect("good settings");
    let written =
        json!({"provider": "guacara-bitwarden", "email": "a@example.org", "password": "marker"});
    let why = check(written).expect_err("a secret");
    assert!(why.contains("password") && !why.contains("marker"), "{why}");
    let unknown = json!({"provider": "file", "path": path, "surprise": 1});
    assert!(check(unknown).expect_err("unknown").contains("surprise"));
    assert!(
        !dir.0.join("mine.guacara").exists(),
        "nothing is made by a check"
    );
}

#[test]
fn a_command_an_agent_started_asks_no_other_program_for_its_vaults() {
    let dir = Dir::new("closed");
    let nobody = format!("pipe://canoa-test-nobody-{}", std::process::id());
    let path = dir.0.join("mine.guacara").to_string_lossy().into_owned();
    let section = json!({"providers": {
        "far": {"provider": "guacara-remote", "address": nobody},
        "open": {"provider": "guacara-remote", "address": nobody, "ask_for_agents": true},
        "mine": {"provider": "file", "path": path},
    }});
    let read = |for_agent, entry: &str| {
        let read = vault(&dir, &section, for_agent).get_in(entry, "mail");
        read.map(|value| value.is_some())
    };
    assert_eq!(read(true, "far"), Err(WHY.to_owned()));
    let made = std::fs::read_dir(&dir.0).unwrap().next();
    assert!(made.is_none(), "no key is made");
    assert_ne!(read(false, "far").expect_err("nobody is there"), WHY);
    assert_ne!(read(true, "open").expect_err("nobody is there"), WHY);
    // A vault of this program's own is no other program's.
    assert_ne!(read(true, "mine"), Err(WHY.to_owned()));
}

#[test]
fn what_a_machine_knows_this_program_by_is_shown_and_no_key_is_made_for_an_agent() {
    let dir = Dir::new("known");
    let peer = format!("sha256:{}", "0".repeat(64));
    let section = json!({"providers": {
        "far": {"provider": "guacara-remote", "address": "tcp://127.0.0.1:1", "peer": peer},
        "near": {"provider": "guacara-remote"},
        "words": {"provider": "file"},
    }});
    assert!(vault(&dir, &section, true).known_as().is_empty());
    assert!(!dir.0.join("guacara-identity.pem").exists());
    let known = vault(&dir, &section, false).known_as();
    assert_eq!(known.keys().collect::<Vec<_>>(), ["far"]);
    assert!(known["far"].starts_with("sha256:") && known["far"] != peer);
}

#[test]
fn why_a_vault_is_not_read_is_said_in_spanish_too() {
    let texts = crate::words::all();
    let table = texts.get("es").expect("Spanish");
    assert!(table.contains_key(WHY));
    for why in [
        "it did not answer within 10 seconds",
        "it did not answer within 10 seconds: it may be waiting for your answer there",
        "announcements on the local network cannot be used (UDP port 5353; a firewall may be in the way): no route",
        "the setting email is not one that is taken from another secret",
        "the setting password names a secret through too many vaults",
        "the setting password is the secret master of keys, which is not held",
    ] {
        let said = canoa::texts::said(table, why);
        assert!(said.is_some_and(|said| !said.contains('{')), "{why}");
    }
}

fn near(name: &str, at: &str) -> Nearby {
    Nearby::new(name, vec![at.parse().expect("an address")])
}

#[test]
fn a_machine_that_shares_vaults_is_suggested_until_an_entry_names_it() {
    let dir = Dir::new("nearby");
    let peer = format!("sha256:{}", "0".repeat(64));
    let far = |at: &str| json!({"provider": "guacara-remote", "address": at, "peer": peer});
    let section = json!({"providers": {"far": far("tcp://192.0.2.7:7722")}});
    let vault = vault(&dir, &section, false);
    assert!(vault.finds_nearby("guacara-remote"));
    assert!(!vault.finds_nearby("file") && !vault.finds_nearby("system"));
    let waited = Arc::new(Mutex::new(Vec::new()));
    let waits = Arc::clone(&waited);
    vault.hears(move |wait| {
        waits.lock().expect("lock").push(wait.as_secs());
        Ok(vec![
            near("desk", "192.0.2.7:7722"),
            near("a\nlaptop", "192.0.2.8:7722"),
        ])
    });
    let found = vault.nearby(None).expect("heard");
    let laptop = NearbyVault {
        provider: "guacara-remote".to_owned(),
        name: "a laptop".to_owned(),
        settings: [("address".to_owned(), "tcp://192.0.2.8:7722".to_owned())].into(),
    };
    assert_eq!(found, [laptop]);
    vault
        .nearby(Some(Duration::from_secs(3600)))
        .expect("heard");
    assert_eq!(*waited.lock().expect("lock"), [3, 10], "it ends");
    let made = std::fs::read_dir(&dir.0).unwrap().next();
    assert!(made.is_none(), "nobody is asked, so no key is made");
}

#[test]
fn whoever_asks_while_the_network_is_looked_at_is_answered_what_that_look_hears() {
    let dir = Dir::new("nearby-once");
    let vault = vault(&dir, &json!({}), false);
    let looks = Arc::new(Mutex::new(0));
    let (began, begun) = channel();
    let (end, ends) = channel::<()>();
    let (counted, ends) = (Arc::clone(&looks), Mutex::new(ends));
    vault.hears(move |_| {
        *counted.lock().expect("lock") += 1;
        began.send(()).expect("the test waits");
        ends.lock().expect("lock").recv().expect("told to end");
        Ok(vec![near("desk", "192.0.2.7:7722")])
    });
    std::thread::scope(|scope| {
        let first = scope.spawn(|| vault.nearby(None));
        begun.recv().expect("it looks");
        let second = scope.spawn(|| vault.nearby(None));
        // The second has asked by the time the look ends.
        std::thread::sleep(Duration::from_millis(300));
        end.send(()).expect("it looks");
        let first = first.join().expect("ends").expect("heard");
        assert_eq!(first.len(), 1);
        assert_eq!(second.join().expect("ends").expect("heard"), first);
    });
    assert_eq!(*looks.lock().expect("lock"), 1);
}

#[test]
fn a_network_that_cannot_be_looked_at_says_why_and_no_look_is_made_unasked() {
    let dir = Dir::new("nearby-none");
    let off = vault(&dir, &json!({}), false);
    assert!(!off.looks_nearby(), "it is the person's to turn on");
    off.hears(|_| Err("no route".to_owned()));
    assert_eq!(off.nearby(None), Err("no route".to_owned()));
    assert!(vault(&dir, &json!({"look_nearby": true}), false).looks_nearby());
    off.hears(|_| panic!("the network is looked at"));
    off.listing();
    off.locks();
    off.providers();
}

#[test]
fn a_vault_of_another_machine_that_does_not_answer_may_be_waiting_for_the_person_there() {
    let dir = Dir::new("waiting");
    let vault = vault(&dir, &json!({}), false);
    let far = vault.no_answer("guacara-remote");
    assert!(
        far.ends_with("seconds: it may be waiting for your answer there"),
        "{far}"
    );
    assert!(vault.no_answer("guacara-bitwarden").ends_with("seconds"));
}

/// A vault over settings the test can change, with its home in `dir`.
fn changing(dir: &Dir, section: Value) -> (Arc<Vault>, Arc<Mutex<Value>>) {
    let section = Arc::new(Mutex::new(section));
    let read = Arc::clone(&section);
    let source = move || {
        let section = read.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(Some(section.clone()))
    };
    let catalog = Catalog::carried_in(None);
    let vault = Vault::with_clock(catalog, Arc::new(source), Arc::new(|| 1_000));
    vault.set_home(&dir.0);
    (vault, section)
}

fn kept_in(dir: &Dir, more: &Value) -> Value {
    let path = dir.0.join("mine.guacara").to_string_lossy().into_owned();
    let mut entry = json!({"provider": "file", "path": path, "create": true});
    for (key, value) in more.as_object().cloned().unwrap_or_default() {
        entry[key] = value;
    }
    entry
}

fn stored(vault: &Arc<Vault>) -> Vec<(String, String)> {
    let rows = vault.rows().into_iter();
    let rows = rows.filter(|row| row.kept == Kept::Stored);
    rows.map(|row| (row.provider, row.name)).collect()
}

const PASSWORD: &str = "zq9-not-a-real-password";

#[test]
fn a_vault_that_cannot_be_reached_or_is_not_made_says_why_in_the_list() {
    let dir = Dir::new("unread");
    let nobody = format!("pipe://canoa-test-nobody-{}", std::process::id());
    let far = json!({"provider": "guacara-remote", "address": nobody});
    let section = json!({"providers": {"far": far, "mine": kept_in(&dir, &json!({}))}});
    let listing = vault(&dir, &section, false).listing();
    let unread: Vec<(&str, &str)> = listing
        .unread
        .iter()
        // The computer's own store, which the tests keep closed.
        .filter(|each| each.provider != "system")
        .map(|each| (each.provider.as_str(), each.why.as_str()))
        .collect();
    let [("far", why), ("mine", new)] = unread[..] else {
        panic!("{unread:?}");
    };
    assert!(!why.is_empty() && why != WHY, "{why}");
    assert!(new.contains("no vault here yet"), "{new}");
}

#[test]
fn a_vault_in_a_file_is_made_opened_read_and_written_with_nothing_but_the_host() {
    let dir = Dir::new("whole");
    let file = dir.0.join("mine.guacara");
    let section = |entry: Value| json!({"providers": {"mine": entry}});
    let (vault, settings) = changing(&dir, section(kept_in(&dir, &json!({}))));
    let lock = vault.lock_of("mine").expect("it can be locked");
    assert!(lock.state == LockState::Locked && lock.takes_secret && lock.makes_store);
    assert_eq!(vault.open_quietly("mine"), Ok(Opened::NeedsSecret));
    vault.get_in("mine", "api").expect_err("there is none yet");
    assert!(!file.exists());

    vault.unlock_typed("mine", PASSWORD, "once").unwrap();
    vault.put_in("mine", "api", "marker").unwrap();
    let read = |name: &str| vault.get_in("mine", name).unwrap();
    assert_eq!(read("api").as_deref().map(String::as_str), Some("marker"));
    assert_eq!(stored(&vault), [("mine".to_owned(), "api".to_owned())]);

    // An entry that is taken away closes its vault, and one that comes back is locked.
    let set = |value: Value| *settings.lock().unwrap_or_else(PoisonError::into_inner) = value;
    set(json!({}));
    assert!(vault.rows().is_empty());
    set(section(kept_in(&dir, &json!({}))));
    let lock = vault.lock_of("mine").expect("it can be locked");
    assert!(lock.state == LockState::Locked && !lock.makes_store);
}

#[test]
fn a_secret_of_another_entry_makes_a_vault_only_when_the_person_unlocks_it() {
    let dir = Dir::new("makes");
    let entry = kept_in(&dir, &json!({"unlock_with": "file:vault-password"}));
    let (vault, _) = changing(&dir, json!({"providers": {"mine": entry}}));
    vault
        .put_in("file", "vault-password", PASSWORD)
        .expect("kept");
    vault.get_in("mine", "api").expect_err("there is none yet");
    assert!(!dir.0.join("mine.guacara").exists(), "a read makes nothing");
    assert_eq!(vault.open_quietly("mine"), Ok(Opened::Yes));
    assert!(dir.0.join("mine.guacara").exists());
}

#[test]
fn an_item_two_entries_reach_is_listed_once() {
    let dir = Dir::new("twice");
    let both = json!({"providers": {
        "one": kept_in(&dir, &json!({})), "two": kept_in(&dir, &json!({})),
    }});
    let (vault, _) = changing(&dir, both);
    vault.unlock_typed("one", PASSWORD, "once").unwrap();
    vault.put_in("one", "api", "marker").unwrap();
    vault.unlock_typed("two", PASSWORD, "once").unwrap();
    assert_eq!(stored(&vault), [("one".to_owned(), "api".to_owned())]);
    // Through either it is read, whichever shows it.
    assert!(vault.get_in("two", "api").unwrap().is_some());
}

/// The mark is the environment's, so the program is this test's own, started again with it. The folder is the first program's:
/// making one here would take the mark off ([`crate::test_isolation::ensure`]).
#[test]
fn what_a_command_holds_looks_at_the_mark_of_an_agent() {
    if !crate::agent_mark::carried() {
        let name = std::thread::current().name().expect("a name").to_owned();
        let dir = Dir::new("marked");
        let again = std::process::Command::new(std::env::current_exe().expect("a program"))
            .args(["--exact", &name])
            .current_dir(&dir.0)
            .env(crate::agent_mark::NAME, crate::agent_mark::VALUE)
            .output()
            .expect("runs");
        let said = String::from_utf8_lossy(&again.stdout);
        assert!(again.status.success(), "{said}");
        assert!(said.contains("1 passed"), "{said}");
        return;
    }
    let dir = std::env::current_dir().expect("a folder");
    let nobody = format!("pipe://canoa-test-nobody-{}", std::process::id());
    let far = json!({"provider": "guacara-remote", "address": nobody});
    let section = json!({"providers": {"far": far}});
    let vault = Vault::standalone(Catalog::carried_in(None), Some(section), &dir);
    let read = vault.get_in("far", "mail").map(|value| value.is_some());
    assert_eq!(read, Err(WHY.to_owned()));
}
