//! What keeps a lease open, and what is opened for a provider that does not answer.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a test names what it uses from std"
)]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use batey_net::route::{
    Checked, LeaseStatus, NetworkRoute, OpenRequest, Reach, RouteInfo, RouteLease,
};
use batey_net::routes::{DirectSettings, Lease};
use coqui_acp_api::guatiao::Provider;
use coqui_acp_api::guatiao::library::{Object, ProviderError, Registry};

use super::*;
use crate::network::tests::Dir;

/// The opens of [`Silent`] so far, and whether they may return.
static OPENS: AtomicUsize = AtomicUsize::new(0);
static RELEASED: AtomicBool = AtomicBool::new(false);

#[derive(Provider)]
#[provider(NetworkRoute, id = "silent", config = DirectSettings, crate = ::coqui_acp_api::guatiao)]
struct Silent {
    _settings: DirectSettings,
}

impl From<DirectSettings> for Silent {
    fn from(_settings: DirectSettings) -> Self {
        Self { _settings }
    }
}

impl NetworkRoute for Silent {
    fn describe(&self) -> Result<RouteInfo, ProviderError> {
        Ok(RouteInfo::new("Silent"))
    }

    fn check(&self, _request: OpenRequest) -> Result<Checked, ProviderError> {
        Ok(Checked::ok())
    }

    fn open(&self, _request: OpenRequest) -> Result<Object<dyn RouteLease>, ProviderError> {
        OPENS.fetch_add(1, Ordering::SeqCst);
        while !RELEASED.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(5));
        }
        Ok(Lease::new(Reach::direct, LeaseStatus::new("open"), ()).into_object())
    }
}

coqui_acp_api::guatiao::local_providers!(
    id = "canoa-standin-silent",
    version = "0",
    providers = [Silent]
);

fn state(dir: &Dir, text: &str) -> State {
    State::of(&Config::from_str_in(text, &dir.0).expect("parses"))
}

#[test]
fn a_provider_that_never_answers_is_not_opened_without_end() {
    let dir = Dir::new("leases-silent");
    let mut registry = Registry::new("canoa", "0");
    registry
        .register_local("silent", library)
        .expect("registers");
    let mut state = state(
        &dir,
        "[network.routes.quiet]\nprovider = \"silent\"\n[network.routes.other]\nprovider = \"direct\"\n",
    );
    state.open_seconds = 0;
    state.providers = Providers::Fixed(Arc::new(RouteCatalog::from_arcs(&[(
        "test".to_owned(),
        Arc::new(registry),
    )])));
    let mut last = None;
    for _ in 0..20 {
        last = held(&state, "quiet", "session:1").err();
    }
    let last = last.expect("it never opens");
    assert!(
        last.to_string().contains("earlier attempts"),
        "the last one was tried again: {last}"
    );
    let begun = || OPENS.load(Ordering::SeqCst);
    assert!(begun() <= 8, "{} opens were begun", begun());

    state.open_seconds = 600;
    held(&state, "other", "session:1").expect("another route is not held up");
    RELEASED.store(true, Ordering::SeqCst);
    let started = std::time::Instant::now();
    while held(&state, "quiet", "session:1").is_err() {
        assert!(
            started.elapsed() < Duration::from_secs(60),
            "it is still refused after every earlier open ended"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn the_lease_of_an_account_that_moved_ends_and_the_hosts_stays() {
    const ROUTES: &str = "[network.routes.old]\nprovider = \"manual\"\nsettings = { all_proxy = \"127.0.0.1:9\" }\n[network.routes.new]\nprovider = \"direct\"\n";
    let account = |route: &str| {
        format!("{ROUTES}[host.accounts.work]\nkind = \"k\"\nid = \"id-1\"\nroute = \"{route}\"\n")
    };
    let dir = Dir::new("leases-moved");
    let before = state(&dir, &account("old"));
    drop(held(&before, "old", "account:id-1").expect("opens"));
    before.let_go();
    let pins = |state: &State| state.pinned.lock().expect("not poisoned").len();
    assert_eq!(pins(&before), 1, "its account still goes by it");

    let mut moved = state(&dir, &account("new"));
    moved.pinned = Arc::clone(&before.pinned);
    moved.let_go();
    assert_eq!(pins(&moved), 0, "the account left the route");

    drop(held(&moved, "old", "account:id-1").expect("opens"));
    drop(held(&moved, "old", "host").expect("opens"));
    moved.let_go();
    assert_eq!(pins(&moved), 1, "the host's own use holds it");
}
