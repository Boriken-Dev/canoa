//! Guácara's vaults as entries of `[secrets.providers]`: offered with their own settings, checked as they are saved, and closed to
//! another program's in what an agent started. Nothing here is the person's own: no usual door is asked, and files are the test's.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "files are std's"
)]

use std::path::PathBuf;
use std::sync::Arc;

use serde_json::{Value, json};

use super::catalog::{BUILT_IN, Catalog};
use super::closed::WHY;
use super::vault::Vault;

struct Dir(PathBuf);

impl Dir {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("canoa-vaults-{tag}-{}", std::process::id()));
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
fn guacaras_providers_are_offered_beside_the_hosts_own() {
    let catalog = Catalog::carried_in(None);
    let listed = catalog.list();
    let ids: Vec<&str> = listed.iter().map(|each| each.id.as_str()).collect();
    for id in ["system", "file", "guacara-system", "guacara-file"] {
        assert!(ids.contains(&id), "{id} of {ids:?}");
    }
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
    let check = |entry: Value| vault.check_section(&json!({"providers": {"mine": entry}}));
    let path = dir.0.join("mine.sealed").to_string_lossy().into_owned();
    check(json!({"provider": "guacara-file", "path": path})).expect("good settings");
    let written =
        json!({"provider": "guacara-bitwarden", "email": "a@example.org", "password": "marker"});
    let why = check(written).expect_err("a secret");
    assert!(why.contains("password") && !why.contains("marker"), "{why}");
    let unknown = json!({"provider": "guacara-file", "path": path, "surprise": 1});
    assert!(check(unknown).expect_err("unknown").contains("surprise"));
    assert!(
        !dir.0.join("mine.sealed").exists(),
        "nothing is made by a check"
    );
}

#[test]
fn a_command_an_agent_started_asks_no_other_program_for_its_vaults() {
    let dir = Dir::new("closed");
    let nobody = format!("pipe://canoa-test-nobody-{}", std::process::id());
    let path = dir.0.join("mine.sealed").to_string_lossy().into_owned();
    let section = json!({"providers": {
        "far": {"provider": "guacara-remote", "address": nobody},
        "open": {"provider": "guacara-remote", "address": nobody, "ask_for_agents": true},
        "mine": {"provider": "guacara-file", "path": path},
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
