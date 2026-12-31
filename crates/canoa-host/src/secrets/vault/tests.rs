//! The vault against stand-in providers: one that answers from its own settings (a password manager's part), one that keeps what it is
//! given (the system store's), each counting its calls so a test can see whether the provider was asked.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a test names what it uses from std"
)]

use canoa::reach::HostReach;
use std::collections::HashMap;
use std::sync::Condvar;
use std::sync::atomic::{AtomicU64, Ordering};

use canoa::secret_provider::{
    FoundProvider, FoundProviders, Held, Keeping, Named, Names, ProviderInfo, SecretProvider,
};
use canoa::status::{unavailable, unsupported};
use coqui_acp_api::ProcessSpawner;
use coqui_acp_api::guatiao::library::{Object, ProviderError, Registry};
use coqui_acp_api::guatiao::{FromValue, Provider, Schema, ToValue};

use super::*;

/// What a stand-in manager is configured with.
#[derive(ToValue, FromValue, Schema, Debug, Clone)]
struct ManagerSettings {
    /// Names its calls apart from every other test's.
    #[map(default)]
    tag: String,
    /// What it holds, as a JSON object of name to value.
    values: Option<String>,
    /// The end it gives every value, in seconds.
    expires_in: Option<u64>,
    /// The session key it is unlocked with: without it, it is locked.
    unlock: Option<String>,
    /// What it takes to open: when set, no key opens it.
    #[schema(sensitive)]
    key: Option<String>,
    /// Whether a listing of it waits until the test calls [`answer`] with its tag.
    #[map(default)]
    waits: bool,
}

/// The tags of the stand-ins that need wait no longer.
static ANSWERING: (Mutex<Vec<String>>, Condvar) = (Mutex::new(Vec::new()), Condvar::new());

fn answer(tag: &str) {
    lock(&ANSWERING.0).push(tag.to_owned());
    ANSWERING.1.notify_all();
}

static CALLS: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn calls(tag: &str) -> usize {
    lock(&CALLS).iter().filter(|each| *each == tag).count()
}

#[derive(Provider)]
#[provider(SecretProvider, id = "manager", config = ManagerSettings, crate = ::coqui_acp_api::guatiao)]
struct Manager {
    settings: ManagerSettings,
}

impl From<ManagerSettings> for Manager {
    fn from(settings: ManagerSettings) -> Self {
        Self { settings }
    }
}

impl SecretProvider for Manager {
    fn describe(&self) -> Result<ProviderInfo, ProviderError> {
        let mut info = ProviderInfo::new("Manager");
        info.can_list = true;
        Ok(info)
    }

    fn names(
        &self,
        _: Object<dyn ProcessSpawner>,
        _reach: &dyn HostReach,
    ) -> Result<Names, ProviderError> {
        Err(unsupported("it lists nothing here"))
    }

    fn get(
        &self,
        request: Named,
        _: Object<dyn ProcessSpawner>,
        reach: &dyn HostReach,
    ) -> Result<Held, ProviderError> {
        crate::reach::seen::note("secret_provider", reach);
        lock(&CALLS).push(self.settings.tag.clone());
        if self.settings.unlock.is_some() && self.settings.unlock != self.settings.key {
            return Err(unavailable("the manager is locked"));
        }
        let values: HashMap<String, String> = self
            .settings
            .values
            .as_deref()
            .and_then(|text| serde_json::from_str(text).ok())
            .unwrap_or_default();
        Ok(match values.get(&request.name) {
            Some(value) => {
                let held = Held::of(value.clone());
                match self.settings.expires_in {
                    Some(seconds) => held.expiring(seconds),
                    None => held,
                }
            }
            None => Held::none(),
        })
    }

    fn put(
        &self,
        _: Keeping,
        _: Object<dyn ProcessSpawner>,
        _reach: &dyn HostReach,
    ) -> Result<(), ProviderError> {
        Err(unsupported("it keeps nothing"))
    }

    fn forget(
        &self,
        _: Named,
        _: Object<dyn ProcessSpawner>,
        _reach: &dyn HostReach,
    ) -> Result<(), ProviderError> {
        Err(unsupported("it keeps nothing"))
    }
}

#[derive(ToValue, FromValue, Schema, Debug, Clone)]
struct KeeperSettings {
    #[map(default)]
    tag: String,
}

static KEPT: Mutex<Vec<(String, String, String)>> = Mutex::new(Vec::new());

#[derive(Provider)]
#[provider(SecretProvider, id = "keeper", config = KeeperSettings, crate = ::coqui_acp_api::guatiao)]
struct Keeper {
    tag: String,
}

impl From<KeeperSettings> for Keeper {
    fn from(settings: KeeperSettings) -> Self {
        Self { tag: settings.tag }
    }
}

impl SecretProvider for Keeper {
    fn describe(&self) -> Result<ProviderInfo, ProviderError> {
        let mut info = ProviderInfo::new("Keeper");
        info.can_store = true;
        info.can_list = true;
        Ok(info)
    }

    fn names(
        &self,
        _: Object<dyn ProcessSpawner>,
        _reach: &dyn HostReach,
    ) -> Result<Names, ProviderError> {
        let mut names: Vec<String> = lock(&KEPT)
            .iter()
            .filter(|(tag, _, _)| *tag == self.tag)
            .map(|(_, name, _)| name.clone())
            .collect();
        names.sort();
        Ok(Names::new(names))
    }

    fn get(
        &self,
        request: Named,
        _: Object<dyn ProcessSpawner>,
        _reach: &dyn HostReach,
    ) -> Result<Held, ProviderError> {
        lock(&CALLS).push(self.tag.clone());
        Ok(lock(&KEPT)
            .iter()
            .find(|(tag, name, _)| *tag == self.tag && *name == request.name)
            .map_or_else(Held::none, |(_, _, value)| Held::of(value.clone())))
    }

    fn put(
        &self,
        request: Keeping,
        _: Object<dyn ProcessSpawner>,
        _reach: &dyn HostReach,
    ) -> Result<(), ProviderError> {
        let mut kept = lock(&KEPT);
        kept.retain(|(tag, name, _)| !(*tag == self.tag && *name == request.name));
        kept.push((
            self.tag.clone(),
            request.name,
            request.value.expose().clone(),
        ));
        Ok(())
    }

    fn forget(
        &self,
        request: Named,
        _: Object<dyn ProcessSpawner>,
        _reach: &dyn HostReach,
    ) -> Result<(), ProviderError> {
        lock(&KEPT).retain(|(tag, name, _)| !(*tag == self.tag && *name == request.name));
        Ok(())
    }
}

/// Lists what its settings hold and reads it, and keeps nothing: a read-only view of a vault another program owns.
#[derive(Provider)]
#[provider(SecretProvider, id = "reader", config = ManagerSettings, crate = ::coqui_acp_api::guatiao)]
struct Reader {
    settings: ManagerSettings,
}

impl From<ManagerSettings> for Reader {
    fn from(settings: ManagerSettings) -> Self {
        Self { settings }
    }
}

impl Reader {
    fn held(&self) -> HashMap<String, String> {
        self.settings
            .values
            .as_deref()
            .and_then(|text| serde_json::from_str(text).ok())
            .unwrap_or_default()
    }
}

impl SecretProvider for Reader {
    fn describe(&self) -> Result<ProviderInfo, ProviderError> {
        let mut info = ProviderInfo::new("Reader");
        info.can_list = true;
        Ok(info)
    }

    fn names(
        &self,
        _: Object<dyn ProcessSpawner>,
        _reach: &dyn HostReach,
    ) -> Result<Names, ProviderError> {
        lock(&CALLS).push(self.settings.tag.clone());
        if self.settings.waits {
            let tag = &self.settings.tag;
            let answering = lock(&ANSWERING.0);
            // A test that failed calls nobody: the thread ends all the same.
            let _ended =
                ANSWERING
                    .1
                    .wait_timeout_while(answering, Duration::from_secs(60), |tags| {
                        !tags.contains(tag)
                    });
        }
        let mut names: Vec<String> = self.held().into_keys().collect();
        names.sort();
        Ok(Names::new(names))
    }

    fn get(
        &self,
        request: Named,
        _: Object<dyn ProcessSpawner>,
        _reach: &dyn HostReach,
    ) -> Result<Held, ProviderError> {
        Ok(self
            .held()
            .get(&request.name)
            .map_or_else(Held::none, |value| Held::of(value.clone())))
    }

    fn put(
        &self,
        _: Keeping,
        _: Object<dyn ProcessSpawner>,
        _reach: &dyn HostReach,
    ) -> Result<(), ProviderError> {
        Err(unsupported("it keeps nothing"))
    }

    fn forget(
        &self,
        _: Named,
        _: Object<dyn ProcessSpawner>,
        _reach: &dyn HostReach,
    ) -> Result<(), ProviderError> {
        Err(unsupported("it keeps nothing"))
    }
}

/// A made-up value in the settings of what the stand-in finds, which no listing may show.
const HIDDEN: &str = "zq9-not-a-real-setting-7f3a";

/// Finds two instances of itself on this computer: one nobody configured and one an entry of the same name replaces.
#[derive(Provider)]
#[provider(SecretProvider, id = "finder", config = ManagerSettings, crate = ::coqui_acp_api::guatiao)]
struct Finder {
    settings: ManagerSettings,
}

impl From<ManagerSettings> for Finder {
    fn from(settings: ManagerSettings) -> Self {
        Self { settings }
    }
}

impl SecretProvider for Finder {
    fn describe(&self) -> Result<ProviderInfo, ProviderError> {
        Ok(ProviderInfo::new("Finder"))
    }

    fn names(
        &self,
        _: Object<dyn ProcessSpawner>,
        _reach: &dyn HostReach,
    ) -> Result<Names, ProviderError> {
        Err(unsupported("it holds nothing"))
    }

    fn get(
        &self,
        request: Named,
        _: Object<dyn ProcessSpawner>,
        _reach: &dyn HostReach,
    ) -> Result<Held, ProviderError> {
        let values: HashMap<String, String> = self
            .settings
            .values
            .as_deref()
            .and_then(|text| serde_json::from_str(text).ok())
            .unwrap_or_default();
        Ok(values
            .get(&request.name)
            .map_or_else(Held::none, |value| Held::of(value.clone())))
    }

    fn put(
        &self,
        _: Keeping,
        _: Object<dyn ProcessSpawner>,
        _reach: &dyn HostReach,
    ) -> Result<(), ProviderError> {
        Err(unsupported("it keeps nothing"))
    }

    fn forget(
        &self,
        _: Named,
        _: Object<dyn ProcessSpawner>,
        _reach: &dyn HostReach,
    ) -> Result<(), ProviderError> {
        Err(unsupported("it keeps nothing"))
    }

    fn discover(
        &self,
        _: Object<dyn ProcessSpawner>,
        _reach: &dyn HostReach,
    ) -> Result<FoundProviders, ProviderError> {
        let manager = |tag: &str| {
            let values = json!({"token": HIDDEN}).to_string();
            guatiao_serde::adapt::to_value_in(
                &json!({"tag": tag, "values": values}),
                coqui_acp_api::guatiao::Alloc::rust(),
            )
            .ok()
        };
        let mut vault = FoundProvider::new("found-vault");
        vault.title = Some("A vault on this computer".to_owned());
        vault.capabilities = vec!["list".to_owned()];
        vault.settings = manager("found");
        let mut twin = FoundProvider::new("mine");
        twin.settings = manager("twin");
        Ok(FoundProviders::of(vec![vault, twin]))
    }
}

coqui_acp_api::guatiao::local_providers!(
    id = "canoa-secret-standins",
    version = "0.0.0",
    providers = [Manager, Keeper, Finder, Reader]
);

fn catalog() -> Catalog {
    let mut registry = Registry::new(canoa::brand::PROGRAM, "0.0.0");
    registry
        .register_local("canoa-secret-standins", library)
        .expect("registered");
    crate::secrets::safe::register(&mut registry);
    Catalog::from_registries(vec![("test".to_owned(), registry)])
}

struct Rig {
    vault: Arc<Vault>,
    clock: Arc<AtomicU64>,
}

impl Rig {
    fn seconds(&self, seconds: u64) {
        self.clock.fetch_add(seconds * 1000, Ordering::SeqCst);
    }
}

fn rig(section: Value) -> Rig {
    let clock = Arc::new(AtomicU64::new(1_000_000));
    let read = Arc::clone(&clock);
    let vault = Vault::with_clock(
        catalog(),
        Arc::new(move || Ok(Some(section.clone()))),
        Arc::new(move || read.load(Ordering::SeqCst)),
    );
    Rig { vault, clock }
}

#[test]
fn an_entry_that_never_answered_is_asked_anew_once_its_settings_are_others() {
    let section = |tag: &str, waits: bool| {
        let values = json!({"token": VALUE}).to_string();
        let entry = json!({"provider": "reader", "tag": tag, "values": values, "waits": waits});
        json!({"providers": {"corrected": entry}})
    };
    let now = Arc::new(Mutex::new(section("typo", true)));
    let read = Arc::clone(&now);
    let source = move || Ok(Some(lock(&read).clone()));
    let mut vault = Vault::with_clock(catalog(), Arc::new(source), Arc::new(|| 1_000));
    Arc::get_mut(&mut vault).expect("nobody else's").patience = Duration::from_secs(3);
    let why = |vault: &Arc<Vault>| {
        let mut unread = vault.listing().unread.into_iter();
        let found = unread.find(|each| each.provider == "corrected");
        found.map(|each| each.why)
    };
    assert!(why(&vault).is_some_and(|why| why.contains("did not answer")));
    *lock(&now) = section("right", false);
    assert_eq!(
        why(&vault),
        None,
        "the question it hangs on is of the old settings"
    );
    *lock(&now) = section("typo", true);
    assert!(vault.is_late("names", &vault.settings(), "corrected"));
    answer("typo");
}

#[test]
fn an_entry_that_does_not_answer_in_time_says_so_holds_up_no_other_and_is_not_asked_twice_at_once()
{
    let reader = |tag: &str, waits: bool| {
        let values = json!({"token": VALUE}).to_string();
        json!({"provider": "reader", "tag": tag, "values": values, "waits": waits})
    };
    let mut rig = rig(json!({"providers": {
        "quick": reader("quick", false),
        "slow": reader("slow", true),
    }}));
    Arc::get_mut(&mut rig.vault)
        .expect("nobody else's")
        .patience = Duration::from_secs(3);
    // Canoa's own entries are asked too, and another test may be holding up the store of one of them.
    let own = |provider: &str| ["quick", "slow"].contains(&provider);
    let ask = |vault: &Arc<Vault>| {
        let mut listing = vault.listing();
        listing.rows.retain(|row| own(&row.provider));
        listing.unread.retain(|each| own(&each.provider));
        listing
    };
    let listing = ask(&rig.vault);
    let rows: Vec<&str> = listing
        .rows
        .iter()
        .map(|row| row.provider.as_str())
        .collect();
    assert_eq!(rows, ["quick"]);
    assert_eq!(listing.unread.len(), 1);
    assert_eq!(listing.unread[0].provider, "slow");
    assert!(listing.unread[0].why.contains("did not answer"));
    assert_eq!(ask(&rig.vault).unread, listing.unread);
    assert_eq!(calls("slow"), 1, "it is still being asked");
    answer("slow");
    let until = std::time::Instant::now() + Duration::from_secs(60);
    // The thread that asks holds the vault until it ends.
    while Arc::strong_count(&rig.vault) > 1 {
        assert!(std::time::Instant::now() < until, "the question never ends");
        std::thread::sleep(Duration::from_millis(20));
    }
    let settings = rig.vault.settings();
    assert!(!rig.vault.is_late("names", &settings, "slow"));
    Arc::get_mut(&mut rig.vault)
        .expect("nobody else's")
        .patience = Duration::from_secs(60);
    assert_eq!(ask(&rig.vault).unread, []);
}

#[test]
fn what_is_locked_is_said_while_the_network_is_still_opening() {
    let rig = rig(json!({"providers": {"safe": shut_safe("route-opening", json!({}))}}));
    let pending = canoa::network::Network::install_pending();
    let (told, asked) = std::sync::mpsc::channel();
    let vault = Arc::clone(&rig.vault);
    let asking = std::thread::spawn(move || {
        let _ = told.send(vault.locks().remove("safe").map(|lock| lock.state));
    });
    let answer = asked.recv_timeout(Duration::from_secs(8));
    // Before anything is asserted: other tests of this program wait for a network too.
    pending.finish(canoa::network::Network::system());
    asking.join().expect("asked");
    assert_eq!(answer, Ok(Some(LockState::Locked)));
}

/// A made-up value no real secret looks like, so a leak is found by its text.
const VALUE: &str = "zq9-not-a-real-secret-7f3a";

fn recalled(vault: &Vault, session: &str, name: &str) -> Option<String> {
    vault
        .recall(session, name)
        .map(|value| String::from_utf8(value.to_vec()).expect("text"))
}

#[test]
fn a_name_the_cache_holds_is_answered_and_one_it_does_not_is_left_for_the_form_to_ask() {
    let rig = rig(json!({}));
    assert_eq!(
        recalled(&rig.vault, "s1", "token"),
        None,
        "nothing is held yet"
    );
    rig.vault
        .remember(Some("s1"), "token", VALUE.as_bytes(), "close")
        .unwrap();
    assert_eq!(recalled(&rig.vault, "s1", "token").as_deref(), Some(VALUE));
    // Until Canoa closes, so another session asking for the name is answered too.
    assert_eq!(recalled(&rig.vault, "s2", "token").as_deref(), Some(VALUE));
    assert_eq!(recalled(&rig.vault, "s2", "other"), None);
}

#[test]
fn once_keeps_nothing_and_this_session_keeps_it_for_that_session_alone() {
    let rig = rig(json!({}));
    rig.vault
        .remember(Some("s1"), "once", VALUE.as_bytes(), "once")
        .unwrap();
    assert_eq!(recalled(&rig.vault, "s1", "once"), None);
    rig.vault
        .remember(Some("s1"), "mine", VALUE.as_bytes(), "session")
        .unwrap();
    assert_eq!(recalled(&rig.vault, "s1", "mine").as_deref(), Some(VALUE));
    assert_eq!(
        recalled(&rig.vault, "s2", "mine"),
        None,
        "another session is not given it"
    );
    rig.vault.end_session("s1");
    assert_eq!(
        recalled(&rig.vault, "s1", "mine"),
        None,
        "the session ended"
    );
}

#[test]
fn a_time_to_live_ends_and_the_table_counts_it_down() {
    let rig = rig(json!({}));
    rig.vault
        .remember(Some("s1"), "short", VALUE.as_bytes(), "15m")
        .unwrap();
    let row = rig.vault.rows().remove(0);
    assert_eq!(
        (row.provider.as_str(), row.name.as_str()),
        ("form", "short")
    );
    assert_eq!(row.kept, Kept::Process);
    assert_eq!(row.expires_in, Some(900));
    rig.seconds(899);
    assert_eq!(recalled(&rig.vault, "s2", "short").as_deref(), Some(VALUE));
    assert_eq!(rig.vault.rows()[0].expires_in, Some(1));
    rig.seconds(2);
    assert_eq!(recalled(&rig.vault, "s2", "short"), None);
    assert!(rig.vault.rows().is_empty());
}

#[test]
fn a_provider_gives_a_value_and_the_answer_is_kept_as_its_entry_says() {
    let tag = "gives";
    let rig = rig(json!({
        "names": {"api_key": "mgr"},
        "providers": {"mgr": {"provider": "manager", "keep": "close", "tag": tag,
            "values": "{\"api_key\": \"zq9-not-a-real-secret-7f3a\"}"}}
    }));
    assert_eq!(
        recalled(&rig.vault, "s1", "api_key").as_deref(),
        Some(VALUE)
    );
    assert_eq!(calls(tag), 1);
    // The second request is the cache's: the provider is not asked again.
    assert_eq!(
        recalled(&rig.vault, "s2", "api_key").as_deref(),
        Some(VALUE)
    );
    assert_eq!(calls(tag), 1);
    let row = &rig.vault.rows()[0];
    assert_eq!(row.provider, "mgr");
    assert_eq!(row.expires_in, None);
    // A secret is the host's to read: the provider is lent the host's scope.
    crate::reach::seen::assert_host("secret_provider");
}

#[test]
fn what_a_provider_says_of_its_own_lifetime_ends_a_value_before_the_person_said_it_should() {
    let tag = "shorter";
    let rig = rig(json!({
        "names": {"token": "mgr"},
        "providers": {"mgr": {"provider": "manager", "keep": "close", "tag": tag, "expires_in": 30,
            "values": "{\"token\": \"zq9-not-a-real-secret-7f3a\"}"}}
    }));
    assert_eq!(recalled(&rig.vault, "s1", "token").as_deref(), Some(VALUE));
    assert_eq!(
        rig.vault.rows()[0].expires_in,
        Some(30),
        "kept for 30 s though the entry says until Canoa closes"
    );
    rig.seconds(29);
    assert_eq!(recalled(&rig.vault, "s1", "token").as_deref(), Some(VALUE));
    assert_eq!(calls(tag), 1);
    rig.seconds(2);
    assert!(
        rig.vault.rows().is_empty(),
        "the value ended at the provider's word"
    );
    // Asked again, the provider is asked again.
    assert_eq!(recalled(&rig.vault, "s1", "token").as_deref(), Some(VALUE));
    assert_eq!(calls(tag), 2);
}

#[test]
fn the_shorter_of_the_persons_choice_and_the_providers_end_wins_either_way() {
    let rig = rig(json!({
        "names": {"token": "mgr"},
        "providers": {"mgr": {"provider": "manager", "keep": "ttl:10", "tag": "either", "expires_in": 3600,
            "values": "{\"token\": \"zq9-not-a-real-secret-7f3a\"}"}}
    }));
    assert_eq!(recalled(&rig.vault, "s1", "token").as_deref(), Some(VALUE));
    assert_eq!(rig.vault.rows()[0].expires_in, Some(10));
}

#[test]
fn a_value_a_provider_says_is_already_over_is_not_given() {
    let rig = rig(json!({
        "names": {"token": "mgr"},
        "providers": {"mgr": {"provider": "manager", "tag": "over", "expires_in": 0,
            "values": "{\"token\": \"zq9-not-a-real-secret-7f3a\"}"}}
    }));
    assert_eq!(recalled(&rig.vault, "s1", "token"), None);
    assert!(rig.vault.rows().is_empty());
}

#[test]
fn remember_keeps_a_secret_in_the_provider_that_keeps_and_it_is_read_from_there_afterwards() {
    let tag = "keeps";
    let rig = rig(json!({
        "store": "kept",
        "providers": {"kept": {"provider": "keeper", "tag": tag, "keep": "once"}}
    }));
    let keeps: Vec<String> = rig.vault.keeps().iter().map(|keep| keep.id()).collect();
    assert_eq!(keeps.first().map(String::as_str), Some("session"));
    assert_eq!(keeps.last().map(String::as_str), Some("store"));
    rig.vault
        .remember(Some("s1"), "deploy", VALUE.as_bytes(), "store")
        .unwrap();
    // It is the provider's now; nothing of it is held in memory, so a later request reads it from the provider.
    assert_eq!(calls(tag), 0);
    assert_eq!(recalled(&rig.vault, "s9", "deploy").as_deref(), Some(VALUE));
    assert_eq!(calls(tag), 1);
    let rows = rig.vault.rows();
    assert_eq!(rows.len(), 1);
    assert_eq!(
        (
            rows[0].provider.as_str(),
            rows[0].name.as_str(),
            &rows[0].kept
        ),
        ("kept", "deploy", &Kept::Stored)
    );
    assert_eq!(
        rig.vault
            .reveal("kept", "deploy")
            .unwrap()
            .as_deref()
            .map(String::as_str),
        Some(VALUE)
    );
    assert!(rig.vault.forget("kept", "deploy").unwrap());
    assert_eq!(recalled(&rig.vault, "s9", "deploy"), None);
    assert!(rig.vault.rows().is_empty());
}

#[test]
fn a_provider_that_lists_and_keeps_nothing_has_its_entries_listed_by_name_and_not_forgotten_where_they_live()
 {
    let rig = rig(json!({
        "names": {"alpha": "ro"},
        "providers": {
            "ro": {"provider": "reader", "tag": "reader", "keep": "close",
                "values": "{\"alpha\": \"zq9-not-a-real-secret-7f3a\", \"beta\": \"zq9-not-a-real-secret-7f3a\"}"},
            "rw": {"provider": "keeper", "tag": "reader-rw"}
        }
    }));
    rig.vault
        .set("rw", "gamma", VALUE.as_bytes(), "close")
        .unwrap();
    let seen = |rig: &Rig| -> Vec<(String, String, bool)> {
        rig.vault
            .rows()
            .into_iter()
            .map(|row| (row.provider, row.name, row.can_forget))
            .collect()
    };
    // Listed with no read: the names, from the provider, and a persistent forget only where it keeps.
    assert_eq!(
        seen(&rig),
        [
            ("ro".to_owned(), "alpha".to_owned(), false),
            ("ro".to_owned(), "beta".to_owned(), false),
            ("rw".to_owned(), "gamma".to_owned(), true),
        ]
    );
    // A read the host cached is the same secret as the one the provider lists: one row, which can be forgotten from the cache.
    assert_eq!(recalled(&rig.vault, "s1", "alpha").as_deref(), Some(VALUE));
    let rows = rig.vault.rows();
    let alpha: Vec<_> = rows.iter().filter(|row| row.name == "alpha").collect();
    assert_eq!(alpha.len(), 1, "{rows:?}");
    assert!(alpha[0].can_forget && alpha[0].kept != Kept::Stored);
    // Nothing of any value is in what the person is shown.
    let shown: String = rows
        .iter()
        .map(|row| format!("{row:?}{}", row.json()))
        .collect();
    assert!(!shown.contains(VALUE), "{shown}");
    // Forgetting what the provider lists only drops the cache: the provider's own copy is not asked and still stands.
    assert!(!rig.vault.forget("ro", "beta").unwrap());
    assert!(rig.vault.forget("ro", "alpha").unwrap());
    assert!(seen(&rig).contains(&("ro".to_owned(), "alpha".to_owned(), false)));
    assert_eq!(
        rig.vault
            .reveal("ro", "beta")
            .unwrap()
            .as_deref()
            .map(String::as_str),
        Some(VALUE)
    );
}

#[test]
fn with_no_provider_that_keeps_the_form_does_not_offer_to_remember() {
    let rig = rig(json!({"store": "none"}));
    assert!(rig.vault.keeps().iter().all(|keep| keep.id() != "store"));
    assert!(rig.vault.remember(Some("s1"), "x", b"v", "store").is_err());
}

#[test]
fn a_way_to_keep_that_is_none_a_name_that_is_none_and_a_value_that_is_no_text_are_refused() {
    let rig = rig(json!({}));
    assert!(
        rig.vault
            .remember(Some("s1"), "x", b"v", "forever")
            .is_err()
    );
    assert!(rig.vault.remember(Some("s1"), "", b"v", "close").is_err());
    assert!(
        rig.vault
            .remember(Some("s1"), "x", &[0xff, 0xfe], "close")
            .is_err()
    );
    assert!(rig.vault.rows().is_empty());
}

#[test]
fn no_value_is_in_a_debug_print_a_row_an_error_or_the_listing_of_providers() {
    let rig = rig(json!({
        "names": {"api_key": "mgr"},
        "providers": {"mgr": {"provider": "manager", "tag": "quiet", "keep": "close",
            "values": "{\"api_key\": \"zq9-not-a-real-secret-7f3a\"}"}}
    }));
    rig.vault
        .remember(Some("s1"), "typed", VALUE.as_bytes(), "close")
        .unwrap();
    assert_eq!(
        recalled(&rig.vault, "s1", "api_key").as_deref(),
        Some(VALUE)
    );
    let mut seen = format!("{:?}", rig.vault);
    for row in rig.vault.rows() {
        seen.push_str(&format!("{row:?}{}", row.json()));
    }
    seen.push_str(&format!("{:?}", rig.vault.providers()));
    for error in [
        rig.vault
            .remember(Some("s1"), "x", VALUE.as_bytes(), "forever")
            .unwrap_err(),
        rig.vault
            .set("ghost", "x", VALUE.as_bytes(), "close")
            .unwrap_err(),
        rig.vault
            .set("form", &format!("bad\n{VALUE}"), VALUE.as_bytes(), "close")
            .unwrap_err(),
    ] {
        seen.push_str(&error);
    }
    assert!(!seen.contains(VALUE), "a value reached: {seen}");
    assert!(!seen.contains("zq9"), "a piece of a value reached: {seen}");
}

#[test]
fn setting_a_secret_by_hand_is_kept_as_chosen_and_shown_under_the_provider_it_was_set_in() {
    let rig = rig(json!({}));
    rig.vault
        .set("form", "hand", VALUE.as_bytes(), "8h")
        .unwrap();
    assert_eq!(recalled(&rig.vault, "s1", "hand").as_deref(), Some(VALUE));
    assert_eq!(rig.vault.rows()[0].expires_in, Some(8 * 3600));
    assert!(rig.vault.forget("form", "hand").unwrap());
    assert_eq!(recalled(&rig.vault, "s1", "hand"), None);
}

#[test]
fn a_change_of_canoa_cfg_applies_at_the_next_request() {
    let clock = Arc::new(AtomicU64::new(0));
    let section = Arc::new(Mutex::new(json!({})));
    let read = Arc::clone(&section);
    let vault = Vault::with_clock(
        catalog(),
        Arc::new(move || Ok(Some(lock(&read).clone()))),
        Arc::new(move || clock.load(Ordering::SeqCst)),
    );
    assert_eq!(recalled(&vault, "s1", "late"), None);
    *lock(&section) = json!({
        "names": {"late": "mgr"},
        "providers": {"mgr": {"provider": "manager", "tag": "late",
            "values": "{\"late\": \"zq9-not-a-real-secret-7f3a\"}"}}
    });
    assert_eq!(recalled(&vault, "s1", "late").as_deref(), Some(VALUE));
    // A section that cannot be read is not used, and the defaults answer.
    *lock(&section) = json!({"surprise": 1});
    assert_eq!(recalled(&vault, "s2", "other"), None);
}

#[test]
fn an_accounts_credentials_are_a_named_secret_the_table_lists_and_removing_the_account_forgets() {
    use crate::accounts::{Accounts, Record};
    use crate::secrets::handle::HandleStore;

    let tag = "accounts";
    let rig = rig(json!({
        "providers": {"kept": {"provider": "keeper", "tag": tag}},
        "accounts": "kept"
    }));
    let dir = std::env::temp_dir().join(format!("canoa-accounts-handle-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let accounts = Accounts::with_store(
        dir.clone(),
        Box::new(HandleStore::new(Arc::clone(&rig.vault), "kept")),
    )
    .expect("opens");
    let mut record = Record::default();
    record.revision = 7;
    record
        .credentials
        .insert("API_KEY".to_owned(), VALUE.to_owned());
    accounts.save("acc-1", &record).expect("kept");
    // The key is a secret of the chosen provider, under a name, which the Secrets table lists without its value.
    let rows = rig.vault.rows();
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(
        (rows[0].provider.as_str(), rows[0].name.as_str()),
        ("kept", "accounts/acc-1")
    );
    assert!(!format!("{rows:?}").contains(VALUE));
    // The account's session reads it back from the provider.
    let read = accounts.load("acc-1").expect("reads").expect("held");
    assert_eq!(read.revision, 7);
    assert_eq!(
        read.credentials.get("API_KEY").map(String::as_str),
        Some(VALUE)
    );
    // The person can ask to see it, as any secret of the table.
    let shown = rig
        .vault
        .reveal("kept", "accounts/acc-1")
        .expect("asked")
        .expect("shown");
    assert!(shown.contains(VALUE));
    // Removing the account forgets it.
    accounts.forget_credentials("acc-1").expect("forgotten");
    assert!(rig.vault.rows().is_empty());
    assert!(accounts.load("acc-1").expect("reads").is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

// A provider that can be locked, and the three ways the host opens it.

use canoa::secret_provider::LockState;

use crate::secrets::safe;
use crate::secrets::settings::Taken;

/// A made-up password no real one looks like, so a leak is found by its text.
const PASSWORD: &str = "kx4-not-a-real-password-91cd";

/// An entry for the stand-in safe `tag`, which holds `token` once open.
fn shut_safe(tag: &str, extra: Value) -> Value {
    let mut entry = json!({
        "provider": "safe", "tag": tag, "password": PASSWORD,
        "values": json!({"token": VALUE}).to_string(),
    });
    for (key, value) in extra.as_object().cloned().unwrap_or_default() {
        entry[key] = value;
    }
    entry
}

#[test]
fn a_shut_entry_says_locked_and_a_read_of_it_is_refused_in_the_providers_words() {
    let rig = rig(json!({"providers": {"safe": shut_safe("says_locked", json!({}))}}));
    let lock = rig.vault.lock_of("safe").expect("a provider that locks");
    assert_eq!(lock.state, LockState::Locked);
    assert!(lock.takes_secret);
    assert_eq!(lock.unlock_with, None);
    // An entry whose provider cannot be locked says nothing of locks.
    assert!(rig.vault.lock_of("form").is_none());
    assert!(rig.vault.lock_of("ghost").is_none());
    let refused = rig.vault.get_in("safe", "token").expect_err("it is shut");
    assert!(refused.contains("locked"), "{refused}");
    assert_eq!(lock.json()["state"], "locked");
}

#[test]
fn a_typed_password_opens_it_and_a_wrong_one_is_refused_with_the_providers_words_and_kept_nowhere()
{
    let rig = rig(json!({"providers": {"safe": shut_safe("typed", json!({}))}}));
    let wrong = rig
        .vault
        .unlock_typed("safe", "not-it-at-all", "close")
        .expect_err("refused");
    assert!(wrong.contains("not the safe's password"), "{wrong}");
    assert!(!wrong.contains("not-it-at-all"), "{wrong}");
    assert!(!safe::is_open("typed"));
    // The wrong one was not kept to be tried again.
    assert_eq!(rig.vault.open_quietly("safe"), Ok(Opened::NeedsSecret));
    assert_eq!(safe::given("typed").len(), 1);
    rig.vault.unlock_typed("safe", PASSWORD, "once").unwrap();
    assert_eq!(
        rig.vault.lock_of("safe").unwrap().state,
        LockState::Unlocked
    );
    assert_eq!(
        rig.vault
            .get_in("safe", "token")
            .unwrap()
            .as_deref()
            .map(String::as_str),
        Some(VALUE)
    );
    assert!(rig.vault.unlock_typed("safe", PASSWORD, "forever").is_err());
}

#[test]
fn what_was_typed_is_kept_as_chosen_and_a_store_that_locks_again_is_opened_without_asking() {
    // For the session (or until Canoa closes): the password is kept, and a read of a shut store opens it.
    for keep in ["session", "close"] {
        let tag = format!("kept_{keep}");
        let rig = rig(json!({"providers": {"safe": shut_safe(&tag, json!({}))}}));
        rig.vault.unlock_typed("safe", PASSWORD, keep).unwrap();
        safe::shut(&tag);
        assert_eq!(
            rig.vault
                .get_in("safe", "token")
                .unwrap()
                .as_deref()
                .map(String::as_str),
            Some(VALUE),
            "{keep}"
        );
        assert_eq!(
            safe::given(&tag).len(),
            2,
            "{keep}: opened again by what was kept"
        );
    }
    // Once keeps nothing: one unlock that lasts is all it takes, and a store that locks again asks again.
    let rig_once = rig(json!({"providers": {"safe": shut_safe("kept_once", json!({}))}}));
    rig_once
        .vault
        .unlock_typed("safe", PASSWORD, "once")
        .unwrap();
    safe::shut("kept_once");
    assert_eq!(rig_once.vault.open_quietly("safe"), Ok(Opened::NeedsSecret));
    assert!(rig_once.vault.get_in("safe", "token").is_err());
    assert_eq!(safe::given("kept_once").len(), 1);
}

#[test]
fn a_kept_password_ends_with_its_time() {
    let rig = rig(json!({"providers": {"safe": shut_safe("ttl", json!({}))}}));
    rig.vault.unlock_typed("safe", PASSWORD, "ttl:60").unwrap();
    safe::shut("ttl");
    rig.seconds(30);
    assert_eq!(rig.vault.open_quietly("safe"), Ok(Opened::Yes));
    safe::shut("ttl");
    rig.seconds(31);
    assert_eq!(rig.vault.open_quietly("safe"), Ok(Opened::NeedsSecret));
}

#[test]
fn a_kept_password_that_no_longer_opens_it_is_dropped_and_not_tried_again() {
    let rig = rig(json!({"providers": {"safe": shut_safe("stale", json!({}))}}));
    // What was kept is not what opens the store now (the password changed since).
    rig.vault
        .keep_unlock("safe", "the-old-password", Keep::Close);
    assert_eq!(rig.vault.open_quietly("safe"), Ok(Opened::NeedsSecret));
    assert_eq!(rig.vault.open_quietly("safe"), Ok(Opened::NeedsSecret));
    assert_eq!(safe::given("stale"), [Some("the-old-password".to_owned())]);
}

#[test]
fn another_entry_that_holds_the_password_unlocks_it_and_a_wrong_one_is_refused_naming_it() {
    let held = rig(json!({"providers": {
        "vault": {"provider": "manager", "tag": "uw", "values": json!({"keyring-password": PASSWORD}).to_string()},
        "safe": shut_safe("unlock_with", json!({"unlock_with": "vault:keyring-password"})),
    }}));
    assert_eq!(
        held.vault.lock_of("safe").unwrap().unlock_with,
        Some(Taken {
            entry: "vault".to_owned(),
            name: "keyring-password".to_owned()
        })
    );
    // A read of the shut store opens it with what the other entry holds, and does so again when it shuts again.
    assert_eq!(
        held.vault
            .get_in("safe", "token")
            .unwrap()
            .as_deref()
            .map(String::as_str),
        Some(VALUE)
    );
    safe::shut("unlock_with");
    assert_eq!(held.vault.open_quietly("safe"), Ok(Opened::Yes));
    assert_eq!(safe::given("unlock_with").len(), 2);

    let wrong = rig(json!({"providers": {
        "vault": {"provider": "manager", "tag": "uw2", "values": json!({"keyring-password": "nope-nope"}).to_string()},
        "safe": shut_safe("unlock_with_wrong", json!({"unlock_with": "vault:keyring-password"})),
    }}));
    let why = wrong.vault.open_quietly("safe").expect_err("refused");
    assert!(
        why.contains("vault")
            && why.contains("keyring-password")
            && why.contains("not the safe's password"),
        "{why}"
    );
    assert!(
        !why.contains("nope-nope") && !why.contains(PASSWORD),
        "{why}"
    );
    assert!(!safe::is_open("unlock_with_wrong"));
}

#[test]
fn an_entry_that_gives_nothing_leaves_the_person_to_be_asked() {
    // The other entry holds no such secret, or is itself locked: nothing is guessed, and the person is asked.
    let rig = rig(json!({"providers": {
        "vault": {"provider": "manager", "tag": "uw3", "values": "{}"},
        "locked_vault": {"provider": "manager", "tag": "uw4", "unlock": "a", "key": "b"},
        "one": shut_safe("asks_1", json!({"unlock_with": "vault:keyring-password"})),
        "two": shut_safe("asks_2", json!({"unlock_with": "locked_vault:keyring-password"})),
    }}));
    assert_eq!(rig.vault.open_quietly("one"), Ok(Opened::NeedsSecret));
    assert_eq!(rig.vault.open_quietly("two"), Ok(Opened::NeedsSecret));
    assert!(safe::given("asks_1").is_empty() && safe::given("asks_2").is_empty());
}

#[test]
fn a_store_that_asks_for_its_password_itself_is_never_opened_by_a_request_for_some_other_secret() {
    let rig =
        rig(json!({"providers": {"safe": shut_safe("itself", json!({"asks_itself": true}))}}));
    assert!(!rig.vault.lock_of("safe").unwrap().takes_secret);
    // A read does not open its window; the person's Unlock does.
    assert_eq!(rig.vault.open_quietly("safe"), Ok(Opened::NeedsSecret));
    assert!(rig.vault.get_in("safe", "token").is_err());
    assert!(safe::given("itself").is_empty());
    rig.vault.unlock_by_prompt("safe").unwrap();
    assert_eq!(safe::given("itself"), [None]);
    assert!(rig.vault.get_in("safe", "token").is_ok());
}

#[test]
fn an_unlock_with_that_cannot_work_is_refused_where_it_is_written() {
    let rig = rig(json!({}));
    for (section, why) in [
        (
            json!({"providers": {"k": {"provider": "keeper", "unlock_with": "form:x"}}}),
            "cannot be locked",
        ),
        (
            json!({"providers": {"s": shut_safe("refused_1", json!({"unlock_with": "form:x"}))}}),
            "asks you each time",
        ),
        (
            json!({"providers": {"s": shut_safe("refused_2", json!({"unlock_with": "s:x"}))}}),
            "itself",
        ),
        (
            json!({"providers": {"s": shut_safe("refused_3", json!({"unlock_with": "ghost:x"}))}}),
            "no provider",
        ),
        (
            json!({"providers": {"s": shut_safe("refused_4", json!({"unlock_with": "nocolon"}))}}),
            "entry:name",
        ),
        (
            json!({"providers": {"s": shut_safe("refused_5", json!({"unlock_with": "form:"}))}}),
            "entry:name",
        ),
    ] {
        let error = rig
            .vault
            .check_section(&section, &section)
            .expect_err("refused");
        assert!(error.contains(why), "{section}: {error}");
    }
    let fine = json!({"providers": {
        "vault": {"provider": "manager", "tag": "fine"},
        "s": shut_safe("fine_safe", json!({"unlock_with": "vault:keyring-password"})),
    }});
    rig.vault
        .check_section(&fine, &fine)
        .expect("a usable section");
}

#[test]
fn no_unlock_password_is_in_a_print_a_row_a_listing_or_the_answer_to_a_request_for_a_secret() {
    let rig = rig(json!({"providers": {"safe": shut_safe("no_leak", json!({}))}}));
    rig.vault.unlock_typed("safe", PASSWORD, "close").unwrap();
    let mut shown = format!("{:?}", rig.vault);
    shown.push_str(&rig.vault.lock_of("safe").unwrap().json().to_string());
    for row in rig.vault.rows() {
        shown.push_str(&row.json().to_string());
    }
    for listed in rig.vault.providers() {
        shown.push_str(&listed.json().to_string());
    }
    assert!(!shown.contains(PASSWORD), "{shown}");
    // A request for a secret by the entry's name, or by the name the unlock is kept under, is answered with nothing.
    for name in ["safe", "unlock:safe", "no_leak", "password"] {
        assert_eq!(recalled(&rig.vault, "s1", name), None, "{name}");
    }
}

#[test]
fn an_instance_a_provider_finds_is_listed_with_the_configured_entries_and_made_by_its_id_and_never_shown()
 {
    use canoa::connection_layer::Vault as _;
    let rig = rig(json!({"providers": {"mine": {"provider": "manager", "tag": "configured"}}}));
    // An entry of the same name wins, so only the other is found.
    let ids: Vec<String> = rig
        .vault
        .discovered()
        .into_iter()
        .map(|found| found.id)
        .collect();
    assert_eq!(ids, ["found-vault"]);
    // A reference to the found instance reads from it, made from what its provider said.
    let value = rig.vault.get_in("found-vault", "token").expect("asked");
    assert_eq!(value.as_deref().map(String::as_str), Some(HIDDEN));
    assert!(rig.vault.get_in("nobody", "token").is_err());
    // The listing has the configured entry and the found one, each with an id, a kind, capabilities and where it came from.
    let seam = crate::secrets::seam::Seam::new(
        Arc::clone(&rig.vault),
        Arc::new(crate::control::Files::default()),
    );
    let listed = seam.providers();
    let entries = listed["entries"].as_array().expect("entries");
    let named = |name: &str| -> Vec<&Value> {
        entries.iter().filter(|each| each["name"] == name).collect()
    };
    assert_eq!(named("mine").len(), 1, "{listed}");
    assert_eq!(named("mine")[0]["origin"], "configured");
    assert_eq!(named("mine")[0]["provider"], "manager");
    let found = named("found-vault");
    assert_eq!(found.len(), 1, "{listed}");
    assert_eq!(found[0]["origin"], "discovered");
    assert_eq!(found[0]["kind"], "secret_provider");
    assert_eq!(found[0]["capabilities"], json!(["list"]));
    assert!(found[0]["settings"].is_null(), "{}", found[0]);
    assert!(
        !listed.to_string().contains(HIDDEN),
        "no listing shows what a found instance is made from"
    );
}

#[test]
fn a_secret_written_by_hand_in_an_entry_is_answered_as_the_placeholder() {
    use canoa::connection_layer::Vault as _;
    let rig = rig(json!({"providers": {"mine": {
        "provider": "manager", "tag": "by-hand", "key": "typed-by-hand", "stray": "stray-by-hand",
    }}}));
    let seam = crate::secrets::seam::Seam::new(
        Arc::clone(&rig.vault),
        Arc::new(crate::control::Files::default()),
    );
    let listed = seam.providers();
    let shown = listed.to_string();
    assert!(!shown.contains("typed-by-hand"), "{shown}");
    assert!(!shown.contains("stray-by-hand"), "{shown}");
    let entry = listed["entries"]
        .as_array()
        .expect("entries")
        .iter()
        .find(|each| each["name"] == "mine")
        .expect("the entry");
    let placeholder = canoa::settings_section::SECRET_PLACEHOLDER;
    assert_eq!(entry["settings"]["key"], placeholder, "{entry}");
    assert_eq!(entry["settings"]["stray"], placeholder, "{entry}");
    assert_eq!(entry["settings"]["tag"], "by-hand", "{entry}");
}

#[test]
fn a_secret_provider_an_extension_brings_is_offered_once_it_is_installed_into_the_running_host() {
    use crate::generation::Generations;

    let generations = Generations::over(vec![Arc::new(Registry::new(
        canoa::brand::PROGRAM,
        "0.0.0",
    ))]);
    let vault = Vault::new();
    vault.configure_following(
        Catalog::following(Arc::clone(&generations), None),
        Arc::new(|| Ok(None)),
    );
    // What a vault configured with the providers of the libraries when the host started would hold.
    let fixed = Vault::new();
    let ids = |vault: &Vault| -> Vec<String> {
        vault
            .providers()
            .into_iter()
            .map(|listed| listed.id)
            .collect()
    };
    let before = ids(&vault);
    assert!(before.iter().any(|id| id == "form"), "{before:?}");
    assert!(!before.iter().any(|id| id == "manager"), "{before:?}");

    let mut installed = Registry::new(canoa::brand::PROGRAM, "0.0.0");
    installed
        .register_local("canoa-secret-standins", library)
        .expect("registered");
    assert_eq!(generations.replace(vec![Arc::new(installed)]), 2);
    let after = ids(&vault);
    assert!(
        after.iter().any(|id| id == "manager"),
        "the provider the extension brought is offered: {after:?}"
    );
    assert!(
        !ids(&fixed).iter().any(|id| id == "manager"),
        "a vault made at start does not see it"
    );
}
