//! The routes read again from a configuration that changes while it is read, over a store of the test's own.

use std::sync::{Arc, Mutex, RwLock, mpsc};
use std::time::Duration;

use canoa::config_store::{
    Changed, Changes, ConfigStore, Held as HeldValue, Key, Snapshot, StoreInfo,
};
use canoa::reach::HostReach;
use coqui_acp_api::guatiao::library::ProviderError;

use super::{Followed, State, latest_in};
use crate::config::Config;
use crate::config_store::FileStore;
use crate::network::tests::Dir;

/// The files of a store, with what happens once between a lookup's reading of the revision and what follows it.
struct Between {
    files: FileStore,
    then: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

impl ConfigStore for Between {
    fn describe(&self) -> Result<StoreInfo, ProviderError> {
        self.files.describe()
    }

    fn read(&self, reach: &dyn HostReach) -> Result<Snapshot, ProviderError> {
        self.files.read(reach)
    }

    fn get(&self, key: Key, reach: &dyn HostReach) -> Result<HeldValue, ProviderError> {
        self.files.get(key, reach)
    }

    fn change(&self, changes: Changes, reach: &dyn HostReach) -> Result<Changed, ProviderError> {
        self.files.change(changes, reach)
    }

    fn revision(&self, reach: &dyn HostReach) -> Result<String, ProviderError> {
        let revision = self.files.revision(reach);
        let then = self.then.lock().expect("a lock").take();
        if let Some(then) = then {
            then();
        }
        revision
    }
}

/// canoa.cfg with the account `id-1` on the route `name`.
fn on(name: &str) -> String {
    format!("[host.accounts.work]\nkind = \"k\"\nid = \"id-1\"\nroute = \"{name}\"\n")
}

/// The routes of the file `text` in `dir`, followed through a store that does `then` once.
fn following(
    dir: &Dir,
    text: &str,
    then: impl FnOnce() + Send + 'static,
) -> (Mutex<Option<Followed>>, RwLock<Option<Arc<State>>>) {
    let file = dir.0.join("canoa.cfg");
    std::fs::write(&file, text).expect("written");
    let config = Config::from_str_in(text, &dir.0).expect("parses");
    let store: Arc<dyn ConfigStore> = Arc::new(Between {
        files: FileStore::at(&file),
        then: Mutex::new(Some(Box::new(then))),
    });
    (
        Mutex::new(Some(Followed {
            store,
            generations: None,
            seen: None,
        })),
        RwLock::new(Some(Arc::new(State::of(&config)))),
    )
}

fn route(state: Result<Option<Arc<State>>, String>) -> String {
    state.expect("read").expect("routes").accounts["id-1"].clone()
}

#[test]
fn a_file_saved_while_it_is_read_and_then_put_back_is_followed_both_times() {
    let dir = Dir::new("follow-twice");
    let file = dir.0.join("canoa.cfg");
    let saved = file.clone();
    let (followed, state) = following(&dir, &on("first"), move || {
        std::fs::write(&saved, on("second")).expect("written");
    });
    assert_eq!(route(latest_in(&followed, &state)), "second");
    std::fs::write(&file, on("first")).expect("written");
    assert_eq!(
        route(latest_in(&followed, &state)),
        "first",
        "the routes read last were kept under the revision of the file before them"
    );
}

#[test]
fn a_lookup_that_waits_for_the_file_holds_up_no_other() {
    let dir = Dir::new("follow-slow");
    let (reached, waits) = mpsc::channel();
    let (release, released) = mpsc::channel::<()>();
    let (followed, state) = following(&dir, &on("first"), move || {
        reached.send(()).expect("the test is there");
        let _ = released.recv_timeout(Duration::from_secs(60));
    });
    std::thread::scope(|scope| {
        let slow = scope.spawn(|| route(latest_in(&followed, &state)));
        waits
            .recv_timeout(Duration::from_secs(30))
            .expect("the first lookup reads the file");
        let (done, answered) = mpsc::channel();
        let (followed, state) = (&followed, &state);
        scope.spawn(move || {
            let _ = done.send(route(latest_in(followed, state)));
        });
        let other = answered.recv_timeout(Duration::from_secs(20));
        release.send(()).expect("the first lookup waits");
        assert_eq!(other.as_deref(), Ok("first"), "it waited for the other one");
        assert_eq!(slow.join().expect("ends"), "first");
    });
}
