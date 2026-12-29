//! A route that asks for an unlock: nothing but the connection that answered can open it, and what the connection holds ends with it.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a test names what it uses from std"
)]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use canoa::network_route::{
    Checked, LeaseStatus, NetworkRoute, OpenRequest, Reach, RouteInfo, RouteLease, Unlock,
};
use coqui_acp_api::guatiao::Provider;
use coqui_acp_api::guatiao::library::{Object, ProviderError, Registry};

use super::*;
use crate::network::routes::direct::DirectSettings;
use crate::network::routes::held;
use crate::network::routes::shared::Lease;
use crate::network::tests::Dir;

/// The passphrase the stand-in identity opens with.
pub(super) const RIGHT: &str = "correct horse";
/// A wrong one, which no report may repeat.
const WRONG: &str = "not-the-passphrase-7c1e";

/// How many leases of the stand-in are open, and the one test that reads it at a time.
pub(super) static LIVE: AtomicUsize = AtomicUsize::new(0);
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

/// What the lease holds: it counts itself while it lasts.
struct Guard;

impl Guard {
    fn new() -> Self {
        LIVE.fetch_add(1, Ordering::SeqCst);
        Self
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        LIVE.fetch_sub(1, Ordering::SeqCst);
    }
}

#[derive(Provider)]
#[provider(NetworkRoute, id = "sealed-test", config = DirectSettings, crate = ::coqui_acp_api::guatiao)]
struct Sealed {
    _settings: DirectSettings,
}

impl From<DirectSettings> for Sealed {
    fn from(_settings: DirectSettings) -> Self {
        Self { _settings }
    }
}

impl NetworkRoute for Sealed {
    fn describe(&self) -> Result<RouteInfo, ProviderError> {
        let mut info = RouteInfo::new("Office identity");
        info.unlock = Some(Unlock::new("Passphrase of the office identity"));
        Ok(info)
    }

    fn check(&self, request: OpenRequest) -> Result<Checked, ProviderError> {
        Ok(match request.unlock_answer() {
            Some(answer) if answer != RIGHT => {
                Checked::of(vec!["the passphrase does not open the identity".to_owned()])
            }
            _ => Checked::ok(),
        })
    }

    fn open(&self, request: OpenRequest) -> Result<Object<dyn RouteLease>, ProviderError> {
        if request.unlock_answer() != Some(RIGHT) {
            return Err(canoa::status::bad_value("the identity is locked"));
        }
        Ok(Lease::new(Reach::direct, LeaseStatus::new("unlocked"), Guard::new()).into_object())
    }
}

coqui_acp_api::guatiao::local_providers!(
    id = "canoa-standin-sealed",
    version = "0",
    providers = [Sealed]
);

/// The built-in routes and the stand-in that asks for an unlock.
pub(crate) fn catalog() -> RouteCatalog {
    let mut registry = Registry::new("canoa", "0");
    let loading = registry
        .register_local("sealed", library)
        .expect("registers");
    assert!(loading.loaded().is_some());
    RouteCatalog::from_arcs(&[("test".to_owned(), Arc::new(registry))])
}

fn config(dir: &Dir) -> Config {
    Config::from_str_in(
        "[network.routes.office]\nprovider = \"sealed-test\"\n",
        &dir.0,
    )
    .expect("parses")
}

pub(super) fn state(dir: &Dir) -> State {
    State::over(&config(dir), catalog())
}

fn unlocked(dir: &Dir, owner: &Owner, name: &str) -> bool {
    is_unlocked(&config(dir), &catalog(), owner, name)
}

fn network_at(dir: &Dir, owner: &Owner, name: &str) -> Option<Arc<Network>> {
    network_of(&config(dir), &catalog(), owner, name)
}

pub(super) fn answer(text: &str) -> Zeroizing<String> {
    Zeroizing::new(text.to_owned())
}

pub(super) fn serial() -> std::sync::MutexGuard<'static, ()> {
    ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner)
}

#[test]
fn a_route_that_asks_to_be_unlocked_opens_for_no_one_who_has_not_unlocked_it() {
    let _only = serial();
    let dir = Dir::new("unlock-refused");
    let state = state(&dir);
    let before = LIVE.load(Ordering::SeqCst);
    for scope in ["host", "account:work", "session:3", "connection:peer/1"] {
        let refused = held(&state, "office", scope)
            .map(|_| ())
            .expect_err("locked");
        assert!(refused.why.contains("unlocked"), "{scope}: {refused}");
    }
    assert_eq!(LIVE.load(Ordering::SeqCst), before, "nothing was opened");
    assert!(
        state.pinned.lock().expect("lock").is_empty(),
        "the host's own use holds nothing"
    );
}

#[test]
fn an_unlock_belongs_to_the_peer_and_the_connection_that_answered() {
    let _only = serial();
    let dir = Dir::new("unlock-bound");
    let state = state(&dir);
    let before = LIVE.load(Ordering::SeqCst);
    let mine = Owner::new("sha256:aa", 9001);
    unlock_in(&state, "office", &mine, answer(RIGHT)).expect("unlocks");
    assert!(unlocked(&dir, &mine, "office"));
    assert!(network_at(&dir, &mine, "office").is_some());
    assert_eq!(LIVE.load(Ordering::SeqCst), before + 1, "one lease opened");
    // Another peer on a link of its own, the same peer on another link, and the same link under another peer hold nothing.
    for other in [
        Owner::new("sha256:bb", 9002),
        Owner::new("sha256:aa", 9003),
        Owner::new("sha256:bb", 9001),
        Owner::new("owner", 9001),
    ] {
        assert!(!unlocked(&dir, &other, "office"), "{other:?}");
        assert!(network_at(&dir, &other, "office").is_none(), "{other:?}");
    }
    // The host's own use is still refused while a connection holds the lease.
    assert!(held(&state, "office", "host").is_err());
    assert!(lock(&mine, "office"));
    assert!(!unlocked(&dir, &mine, "office"));
    assert_eq!(LIVE.load(Ordering::SeqCst), before, "the lease ended");
    assert!(!lock(&mine, "office"), "nothing left to lock");
}

#[test]
fn a_wrong_answer_is_refused_in_words_that_hold_no_value_and_keeps_what_the_connection_had() {
    let _only = serial();
    let dir = Dir::new("unlock-wrong");
    let state = state(&dir);
    let before = LIVE.load(Ordering::SeqCst);
    let mine = Owner::new("sha256:aa", 9011);
    let refused = unlock_in(&state, "office", &mine, answer(WRONG)).expect_err("wrong");
    assert!(refused.contains("does not open"), "{refused}");
    assert!(!refused.contains(WRONG), "{refused}");
    assert!(!unlocked(&dir, &mine, "office"));
    assert_eq!(LIVE.load(Ordering::SeqCst), before, "nothing was started");
    unlock_in(&state, "office", &mine, answer(RIGHT)).expect("unlocks");
    let again = unlock_in(&state, "office", &mine, answer(WRONG)).expect_err("wrong");
    assert!(!again.contains(WRONG), "{again}");
    assert!(
        unlocked(&dir, &mine, "office"),
        "a refused answer leaves the unlock it has"
    );
    assert_eq!(LIVE.load(Ordering::SeqCst), before + 1);
    lock(&mine, "office");
}

#[test]
fn the_end_of_a_connection_revokes_what_it_unlocked_and_no_other_connection_loses_its_own() {
    let _only = serial();
    let dir = Dir::new("unlock-end");
    let state = state(&dir);
    let before = LIVE.load(Ordering::SeqCst);
    let first = Owner::new("sha256:aa", 9021);
    let second = Owner::new("sha256:aa", 9022);
    unlock_in(&state, "office", &first, answer(RIGHT)).expect("unlocks");
    unlock_in(&state, "office", &second, answer(RIGHT)).expect("unlocks");
    assert_eq!(LIVE.load(Ordering::SeqCst), before + 2, "a lease each");
    end_link(9021);
    assert!(!unlocked(&dir, &first, "office"));
    assert!(network_at(&dir, &first, "office").is_none());
    assert!(unlocked(&dir, &second, "office"));
    assert_eq!(LIVE.load(Ordering::SeqCst), before + 1, "its lease ended");
    end_link(9022);
    assert_eq!(LIVE.load(Ordering::SeqCst), before);
}

#[test]
fn a_route_that_asks_for_no_unlock_and_a_route_nothing_defines_are_refused() {
    let _only = serial();
    let dir = Dir::new("unlock-none");
    let state = state(&dir);
    let mine = Owner::new("sha256:aa", 9031);
    let plain = unlock_in(&state, "direct", &mine, answer(RIGHT)).expect_err("asks for none");
    assert!(plain.contains("asks for no unlock"), "{plain}");
    let ghost = unlock_in(&state, "ghost", &mine, answer(RIGHT)).expect_err("none");
    assert!(ghost.contains("ghost"), "{ghost}");
    assert!(!unlocked(&dir, &mine, "direct"));
}

#[test]
fn an_unlock_is_for_the_route_as_it_was_when_it_was_given() {
    let _only = serial();
    let dir = Dir::new("unlock-edited");
    let state = state(&dir);
    let mine = Owner::new("sha256:aa", 9041);
    unlock_in(&state, "office", &mine, answer(RIGHT)).expect("unlocks");
    assert!(unlocked(&dir, &mine, "office"));
    assert!(resolve_for(&state, &mine, "office").is_ok());
    // The same name, given other settings since.
    let edited = Config::from_str_in(
        "[network.routes.office]\nprovider = \"sealed-test\"\nsettings = { client_certificate = \"none\" }\n",
        &dir.0,
    )
    .expect("parses");
    assert!(!is_unlocked(&edited, &catalog(), &mine, "office"));
    assert!(network_of(&edited, &catalog(), &mine, "office").is_none());
    let refused = resolve_for(&State::over(&edited, catalog()), &mine, "office")
        .map(|_| ())
        .expect_err("the edited route was not unlocked");
    assert!(refused.contains("changed since"), "{refused}");
    // The route as it was given is still held for the sessions under way.
    assert!(unlocked(&dir, &mine, "office"));
    lock(&mine, "office");
}
