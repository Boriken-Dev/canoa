//! The Secret Service side of the lock: how the password reaches the program that takes one, and the collection's state read from a
//! real session bus (which needs a daemon, so that test runs only when a harness names the state it set up).
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a test names what it uses from std"
)]

use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};

use canoa::secret_provider::LockState;
use coqui_acp_harness::LocalSpawner;

use crate::accounts::store::SecretStore as _;

use super::platform::{program_in, with_password};
use super::*;

/// A folder of this test's own, removed when it drops.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("canoa-lock-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a folder");
        Self(dir)
    }

    fn script(&self, name: &str, body: &str) -> String {
        let path = self.0.join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).expect("a script");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
            .expect("executable");
        path.to_string_lossy().into_owned()
    }

    fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.0.join(name)).unwrap_or_default()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A made-up password no real one looks like, so a leak is found by its text.
const PASSWORD: &str = "kx4-not-a-real-password-91cd";

#[test]
fn the_keyring_program_is_found_on_the_path_and_nowhere_else() {
    let scratch = Scratch::new("program");
    let empty = Scratch::new("program-empty");
    scratch.script("gnome-keyring-daemon", "exit 0");
    assert_eq!(
        program_in(scratch.0.as_os_str()),
        Some("gnome-keyring-daemon")
    );
    let path = std::env::join_paths([empty.0.as_path(), scratch.0.as_path()]).expect("a path");
    assert_eq!(program_in(&path), Some("gnome-keyring-daemon"));
    assert_eq!(program_in(empty.0.as_os_str()), None);
    assert_eq!(
        program_in(Path::new("/nonexistent-folder").as_os_str()),
        None
    );
}

#[test]
fn the_password_goes_to_the_programs_input_with_the_unlock_flag_and_no_end_of_line() {
    let scratch = Scratch::new("input");
    let out = scratch.0.display();
    let program = scratch.script(
        "gnome-keyring-daemon",
        &format!(
            "printf '%s' \"$*\" > {out}/args\ncat > {out}/stdin\necho 'GNOME_KEYRING_CONTROL=/x'"
        ),
    );
    with_password(&program, PASSWORD, &LocalSpawner::new()).expect("the program ran");
    assert_eq!(scratch.read("args"), "--unlock");
    assert_eq!(
        scratch.read("stdin"),
        PASSWORD,
        "the password and nothing after it"
    );
}

#[test]
fn a_program_that_is_missing_or_will_not_take_the_password_fails_in_words_that_hold_none() {
    let missing = with_password(
        "/nonexistent-folder/gnome-keyring-daemon",
        PASSWORD,
        &LocalSpawner::new(),
    )
    .expect_err("not there");
    let UnlockError::Failed(why) = missing else {
        panic!("{missing:?}");
    };
    assert!(
        why.contains("could not start") && !why.contains(PASSWORD),
        "{why}"
    );
    let scratch = Scratch::new("closed");
    // A program that closes its input at once and ends: the write may fail or succeed, and the password is in no message either way.
    let program = scratch.script("gnome-keyring-daemon", "exec 0<&-\nexit 3");
    if let Err(UnlockError::Failed(why)) = with_password(&program, PASSWORD, &LocalSpawner::new()) {
        assert!(!why.contains(PASSWORD), "{why}");
    }
}

/// What a harness set up for the test below: a Secret Service on the session bus whose default collection is `locked`, `unlocked`
/// or `none`, or no service at all (`unavailable`).
#[test]
#[ignore = "needs a Secret Service on a session bus: CANOA_TEST_SECRET_SERVICE names its state (locked, unlocked, none, unavailable)"]
fn the_collections_state_is_read_from_the_session_bus() {
    let state = std::env::var("CANOA_TEST_SECRET_SERVICE").expect("the state the harness set up");
    let real = crate::accounts::store::real_store::RealStore::new();
    let lock = real.store().lock_state();
    match state.as_str() {
        "locked" | "none" => {
            assert_eq!(lock.state, LockState::Locked, "{lock:?}");
            assert!(real.store().ensure_unlocked().is_err());
        }
        "unlocked" => assert_eq!(lock.state, LockState::Unlocked, "{lock:?}"),
        "unavailable" => assert_eq!(lock.state, LockState::Unavailable, "{lock:?}"),
        other => panic!("{other} is not a state"),
    }
    if state == "locked" || state == "none" {
        // A read of a locked collection waits for a prompt nobody answers: it is refused instead, at once.
        let refused = real.store().get("anything").expect_err("locked");
        assert_eq!(refused.0, LOCKED);
    }
}

/// With the stand-in service locked and a stand-in `gnome-keyring-daemon` first on the `PATH` (`CANOA_TEST_PASSWORD` is the password
/// the stand-in accepts): the password reaches the service through the program, a wrong one leaves the collection locked and is
/// reported as wrong, and the right one opens it.
#[test]
#[ignore = "needs a locked Secret Service on a session bus and a gnome-keyring-daemon first on the PATH: CANOA_TEST_PASSWORD names the password"]
fn a_password_unlocks_the_collection_through_the_program_and_a_wrong_one_leaves_it_locked() {
    let right = std::env::var("CANOA_TEST_PASSWORD").expect("the password the stand-in accepts");
    let wrong = format!("{right}-not");
    let real = crate::accounts::store::real_store::RealStore::new();
    let store = real.store();
    let before = store.lock_state();
    assert_eq!(before.state, LockState::Locked, "{before:?}");
    assert!(before.takes_secret, "the program is on the PATH");
    assert_eq!(
        store.unlock_store(Some(&wrong), &LocalSpawner::new()),
        Err(UnlockError::Wrong)
    );
    assert_eq!(store.lock_state().state, LockState::Locked);
    store
        .unlock_store(Some(&right), &LocalSpawner::new())
        .expect("the right password opens it");
    assert_eq!(store.lock_state().state, LockState::Unlocked);
    assert!(store.ensure_unlocked().is_ok());
}
