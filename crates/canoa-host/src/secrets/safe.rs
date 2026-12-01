//! A stand-in secret provider that can be locked, for the tests of what the host does with one: a safe that is shut until it is given
//! its password (or, with `asks_itself`, until its own prompt is answered), counting the unlocks it was asked for. Its state is kept by
//! its `tag`, so a test names its own and shuts it again to see the host open it a second time.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a test names what it uses from std"
)]

use canoa::reach::HostReach;
use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use canoa::secret_provider::{
    Held, Keeping, Lock, Named, Names, ProviderInfo, SecretProvider, Unlocking,
};
use canoa::status::{bad_value, unavailable, unsupported};
use coqui_acp_api::ProcessSpawner;
use coqui_acp_api::guatiao::library::{Object, ProviderError, Registry};
use coqui_acp_api::guatiao::{FromValue, Provider, Schema, ToValue};

/// What a safe is configured with.
#[derive(ToValue, FromValue, Schema, Debug, Clone)]
struct SafeSettings {
    /// Names its state apart from every other test's.
    #[map(default)]
    tag: String,
    /// The password that opens it.
    password: Option<String>,
    /// What it holds once open, as a JSON object of name to value.
    values: Option<String>,
    /// Whether it asks for its password in a prompt of its own, which the host cannot answer for the person.
    #[map(default)]
    asks_itself: bool,
}

#[derive(Default)]
struct State {
    open: bool,
    /// What each unlock was given: a password, or nothing.
    given: Vec<Option<String>>,
}

/// Process-wide because a provider is built again for each call and the safe must outlive it; each safe is keyed by its
/// `tag`, so two hosts in one process (each test names its own tag) never share an unlock.
static SAFES: Mutex<Option<HashMap<String, State>>> = Mutex::new(None);

fn with<T>(tag: &str, run: impl FnOnce(&mut State) -> T) -> T {
    let mut safes = SAFES.lock().unwrap_or_else(PoisonError::into_inner);
    run(safes
        .get_or_insert_with(HashMap::new)
        .entry(tag.to_owned())
        .or_default())
}

/// Shuts the safe `tag` again, as a store that locks itself after a while is.
pub(crate) fn shut(tag: &str) {
    with(tag, |state| state.open = false);
}

/// Whether the safe `tag` is open.
pub(crate) fn is_open(tag: &str) -> bool {
    with(tag, |state| state.open)
}

/// What every unlock of the safe `tag` was given, in order.
pub(crate) fn given(tag: &str) -> Vec<Option<String>> {
    with(tag, |state| state.given.clone())
}

#[derive(Provider)]
#[provider(SecretProvider, id = "safe", config = SafeSettings, crate = ::coqui_acp_api::guatiao)]
struct Safe {
    settings: SafeSettings,
}

impl From<SafeSettings> for Safe {
    fn from(settings: SafeSettings) -> Self {
        Self { settings }
    }
}

impl SecretProvider for Safe {
    fn describe(&self) -> Result<ProviderInfo, ProviderError> {
        let mut info = ProviderInfo::new("Safe");
        info.can_lock = true;
        Ok(info)
    }

    fn names(
        &self,
        _: Object<dyn ProcessSpawner>,
        _reach: &dyn HostReach,
    ) -> Result<Names, ProviderError> {
        Err(unsupported("it lists nothing"))
    }

    fn get(
        &self,
        request: Named,
        _: Object<dyn ProcessSpawner>,
        _reach: &dyn HostReach,
    ) -> Result<Held, ProviderError> {
        if !is_open(&self.settings.tag) {
            return Err(unavailable("the safe is locked"));
        }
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

    fn lock(
        &self,
        _: Object<dyn ProcessSpawner>,
        _reach: &dyn HostReach,
    ) -> Result<Lock, ProviderError> {
        Ok(if is_open(&self.settings.tag) {
            Lock::unlocked()
        } else {
            Lock::locked("the safe is shut", !self.settings.asks_itself)
        })
    }

    fn unlock(
        &self,
        request: Unlocking,
        _: Object<dyn ProcessSpawner>,
        _reach: &dyn HostReach,
    ) -> Result<(), ProviderError> {
        let given = request
            .secret
            .as_ref()
            .map(|secret| secret.expose().clone());
        with(&self.settings.tag, |state| state.given.push(given.clone()));
        let opens = match (&given, self.settings.asks_itself) {
            (None, true) => true,
            (Some(_), true) => {
                return Err(bad_value("the safe asks for its password itself"));
            }
            (None, false) => return Err(bad_value("the safe needs its password")),
            (Some(secret), false) => self.settings.password.as_ref() == Some(secret),
        };
        if !opens {
            return Err(bad_value(
                "that is not the safe's password: it is still locked",
            ));
        }
        with(&self.settings.tag, |state| state.open = true);
        Ok(())
    }
}

coqui_acp_api::guatiao::local_providers!(
    id = "canoa-secret-safe",
    version = "0.0.0",
    providers = [Safe]
);

/// Offers the safe from `registry`.
pub(crate) fn register(registry: &mut Registry) {
    registry
        .register_local("canoa-secret-safe", library)
        .expect("registered");
}
