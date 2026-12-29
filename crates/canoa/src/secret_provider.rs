//! The `secret_provider` kind: somewhere a secret comes from and, for some, goes to.
//!
//! The person's form, the operating system's credential store and a password manager are all providers of this kind, the ones Canoa
//! carries and the ones an extension adds alike, so Canoa names none of them and an agent that needs a secret does not know which
//! one answered. A provider is one configuration of one provider: its settings are a schema the library declares, with a form that
//! says how to show them (`config = ..., form = ...` on the provider), and a setting that holds a secret is marked so.
//!
//! Every method works on one secret by its name, or on the names alone: no method lists values, so a host never asks for the
//! whole store. What a provider does about the person is said in [`ProviderInfo`]: one that needs a person (a form, a vault that
//! must be unlocked first) is never asked while no one can answer.
//!
//! A value may carry its own lifetime ([`Held::expires_in`]), and a host keeps it no longer than that.
//!
//! The models are plain data, the same in every language, so a provider can be a script.

use crate::reach::HostReach;
use alloc::string::String;
use alloc::vec::Vec;

use coqui_acp_api::ProcessSpawner;
use guatiao::library::{Object, ProviderError};
use guatiao::{FromValue, Schema, Secret, ToValue};

/// The name of the `secret_provider` kind.
pub const KIND: &str = "secret_provider";

/// What a provider is and can do, from [`SecretProvider::describe`]. Cheap, and the same on every call.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(deny_unknown_fields)]
#[non_exhaustive]
pub struct ProviderInfo {
    /// Its name for people.
    pub title: String,
    /// One line on what it is.
    pub description: Option<String>,
    /// Whether [`SecretProvider::put`] and [`SecretProvider::forget`] work: it keeps what it is given.
    #[map(default)]
    pub can_store: bool,
    /// Whether [`SecretProvider::names`] answers: it can say what it holds.
    #[map(default)]
    pub can_list: bool,
    /// Whether answering needs a person at the screen (a form to fill, a vault to unlock): the host asks it of no session whose
    /// person is not there.
    #[map(default)]
    pub needs_person: bool,
    /// Whether [`SecretProvider::lock`] means something: it can be locked, so a host shows its state and an Unlock action. A provider
    /// that is always unlocked leaves it out.
    #[map(default)]
    pub can_lock: bool,
}

impl ProviderInfo {
    /// A provider called `title` that keeps nothing, lists nothing and needs no one.
    #[must_use]
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            description: None,
            can_store: false,
            can_list: false,
            needs_person: false,
            can_lock: false,
        }
    }

    /// Why this description cannot be used, or `None` when it can.
    #[must_use]
    pub fn problem(&self) -> Option<String> {
        self.title
            .trim()
            .is_empty()
            .then(|| String::from("a secret provider has no title"))
    }
}

/// One secret, by its name.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(deny_unknown_fields)]
#[non_exhaustive]
pub struct Named {
    /// The name the secret is kept under; see [`name_problem`].
    pub name: String,
}

impl Named {
    /// The secret called `name`.
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        Self { name: name.into() }
    }
}

/// A secret to keep.
#[derive(ToValue, FromValue, Schema, Debug)]
#[map(deny_unknown_fields)]
#[non_exhaustive]
pub struct Keeping {
    /// The name to keep it under; see [`name_problem`].
    pub name: String,
    /// The value.
    pub value: Secret<String>,
}

impl Keeping {
    /// `value` to be kept as `name`.
    #[must_use]
    pub fn new(name: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            value: Secret::new(value.into()),
        }
    }
}

/// What a provider holds for a name, from [`SecretProvider::get`].
#[derive(ToValue, FromValue, Schema, Debug)]
#[map(deny_unknown_fields)]
#[non_exhaustive]
pub struct Held {
    /// The value; absent when the provider holds nothing under that name.
    pub value: Option<Secret<String>>,
    /// How many seconds from now the value stops being good (a token that expires, a credential with an end), or absent when it
    /// has no end of its own. A host keeps it no longer than this, whatever the person chose.
    pub expires_in: Option<u64>,
}

impl Held {
    /// Nothing held.
    #[must_use]
    pub fn none() -> Self {
        Self {
            value: None,
            expires_in: None,
        }
    }

    /// `value`, with no end of its own.
    #[must_use]
    pub fn of(value: impl Into<String>) -> Self {
        Self {
            value: Some(Secret::new(value.into())),
            expires_in: None,
        }
    }

    /// This, good for `seconds` more.
    #[must_use]
    pub fn expiring(mut self, seconds: u64) -> Self {
        self.expires_in = Some(seconds);
        self
    }
}

/// A name a provider lists that it did not make: an entry of a store other programs keep too, which the person can see and read.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(deny_unknown_fields)]
#[non_exhaustive]
pub struct Other {
    /// The name, as the store spells it, so asking for it by this name reads that entry.
    pub name: String,
    /// What the store says of the entry besides its name (the user name of a credential), or absent.
    pub summary: Option<String>,
}

impl Other {
    /// This name, with what the store says of it.
    #[must_use]
    pub fn new(name: impl Into<String>, summary: Option<String>) -> Self {
        Self {
            name: name.into(),
            summary,
        }
    }
}

/// Which vault the names of a listing that begin with `prefix` are of, so that a host shows a vault two entries reach once.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(deny_unknown_fields)]
#[non_exhaustive]
pub struct VaultMark {
    /// How those names begin; empty for every name.
    #[map(default)]
    pub prefix: String,
    /// What stays the same for this vault wherever it is kept and whoever reaches it, opaque.
    pub id: String,
    /// Which content it holds, opaque: the same `id` with another one is a copy that differs.
    pub revision: String,
}

impl VaultMark {
    /// The vault `id` with the content `revision`, which the names that begin with `prefix` are of.
    #[must_use]
    pub fn new(
        prefix: impl Into<String>,
        id: impl Into<String>,
        revision: impl Into<String>,
    ) -> Self {
        Self {
            prefix: prefix.into(),
            id: id.into(),
            revision: revision.into(),
        }
    }
}

/// The names a provider holds.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(deny_unknown_fields)]
#[non_exhaustive]
pub struct Names {
    /// Every name the provider holds, each one [`name_problem`] accepts.
    pub names: Vec<String>,
    /// The names of entries of the same store that the provider did not make, each one [`name_problem`] accepts and none of them in
    /// `names`. Absent for a provider that holds only what it keeps.
    #[map(default)]
    pub others: Vec<Other>,
    /// The vaults the names are of, as far as the provider is sure. It joins rows for showing alone: a secret is read and written
    /// only through the entry the person chose.
    #[map(default)]
    pub vaults: Vec<VaultMark>,
}

impl Names {
    /// These names, and no others.
    #[must_use]
    pub fn new(names: Vec<String>) -> Self {
        Self {
            names,
            others: Vec::new(),
            vaults: Vec::new(),
        }
    }

    /// These names, which are of these vaults.
    #[must_use]
    pub fn of_vaults(mut self, vaults: Vec<VaultMark>) -> Self {
        self.vaults = vaults;
        self
    }

    /// These names, and these entries of the store that another program wrote.
    #[must_use]
    pub fn with_others(mut self, others: Vec<Other>) -> Self {
        self.others = others;
        self
    }
}

/// Whether a provider can be read now.
#[derive(ToValue, FromValue, Schema, Debug, Clone, Copy, PartialEq, Eq)]
#[map(rename_all = "snake_case")]
#[non_exhaustive]
pub enum LockState {
    /// It answers.
    Unlocked,
    /// It holds secrets and will answer once it is unlocked ([`SecretProvider::unlock`]).
    Locked,
    /// It cannot answer on this host and unlocking would not change that: no store is there, or a program it needs is missing.
    Unavailable,
}

/// An instance of a provider found on this computer, from [`SecretProvider::discover`]. A listing shows its `id`, `title` and
/// `capabilities` and nothing of its settings.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq)]
#[map(deny_unknown_fields)]
#[non_exhaustive]
pub struct FoundProvider {
    /// The name the instance is referred to by; an entry of `[secrets.providers]` of the same name takes its place.
    pub id: String,
    /// Its name for people.
    pub title: Option<String>,
    /// What it can do, in the provider's own words (`store`, `list`, `lock`).
    #[map(default)]
    pub capabilities: Vec<String>,
    /// The settings the provider is made with, as its schema says them; absent makes it with the provider's defaults. Never a
    /// secret: they are plain data.
    pub settings: Option<guatiao::Value>,
}

impl FoundProvider {
    /// An instance called `id` with nothing else said.
    #[must_use]
    pub fn new(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: None,
            capabilities: Vec::new(),
            settings: None,
        }
    }
}

/// What [`SecretProvider::discover`] found.
#[derive(ToValue, FromValue, Schema, Debug, Clone, Default, PartialEq)]
#[map(deny_unknown_fields)]
#[non_exhaustive]
pub struct FoundProviders {
    /// The instances found, each with an id of its own.
    #[map(default)]
    pub found: Vec<FoundProvider>,
}

impl FoundProviders {
    /// Nothing found.
    #[must_use]
    pub fn none() -> Self {
        Self::default()
    }

    /// These instances.
    #[must_use]
    pub fn of(found: Vec<FoundProvider>) -> Self {
        Self { found }
    }
}

/// A provider's lock state, from [`SecretProvider::lock`].
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(deny_unknown_fields)]
#[non_exhaustive]
pub struct Lock {
    /// Whether it answers.
    pub state: LockState,
    /// Why it does not, in words that hold no value; absent when it is unlocked.
    pub why: Option<String>,
    /// Whether [`SecretProvider::unlock`] takes a secret (a password) from the host. A provider that is locked and takes none opens
    /// its own prompt to the person (a daemon's window), which the host cannot fill in.
    #[map(default)]
    pub takes_secret: bool,
    /// Whether the store is not made yet and the secret [`SecretProvider::unlock`] is given makes it. A host asks the person for it
    /// twice, and never gives one by itself.
    #[map(default)]
    pub makes_store: bool,
}

impl Lock {
    /// It answers.
    #[must_use]
    pub fn unlocked() -> Self {
        Self {
            state: LockState::Unlocked,
            why: None,
            takes_secret: false,
            makes_store: false,
        }
    }

    /// It is locked, for `why`; `takes_secret` says whether the host can give it the secret that unlocks it.
    #[must_use]
    pub fn locked(why: impl Into<String>, takes_secret: bool) -> Self {
        Self {
            state: LockState::Locked,
            why: Some(why.into()),
            takes_secret,
            makes_store: false,
        }
    }

    /// There is no store yet, for `why`: the secret it is unlocked with makes it.
    #[must_use]
    pub fn not_made(why: impl Into<String>) -> Self {
        Self {
            makes_store: true,
            ..Self::locked(why, true)
        }
    }

    /// It cannot answer on this host, for `why`.
    #[must_use]
    pub fn unavailable(why: impl Into<String>) -> Self {
        Self {
            state: LockState::Unavailable,
            why: Some(why.into()),
            takes_secret: false,
            makes_store: false,
        }
    }
}

/// What [`SecretProvider::unlock`] is given.
#[derive(ToValue, FromValue, Schema, Debug)]
#[map(deny_unknown_fields)]
#[non_exhaustive]
pub struct Unlocking {
    /// The secret that unlocks it (a password), or absent when [`Lock::takes_secret`] is false and the provider asks the person
    /// itself.
    pub secret: Option<Secret<String>>,
}

impl Unlocking {
    /// Unlock with `secret`.
    #[must_use]
    pub fn with(secret: impl Into<String>) -> Self {
        Self {
            secret: Some(Secret::new(secret.into())),
        }
    }

    /// Unlock with no secret from the host.
    #[must_use]
    pub fn without() -> Self {
        Self { secret: None }
    }
}

/// A provider of secrets. One instance is one configuration of one provider. Every setting has a default, so a host can make an
/// instance with none to describe the provider before anyone has set it up.
///
/// A provider that runs a program (a password manager's command) starts it through the `spawner` it is handed, which is the host's:
/// every program a provider runs starts through it, and the provider destroys it, even when it refuses. A script has no other way
/// to start one.
///
/// A value is text. A provider that is asked something it cannot do answers `UNSUPPORTED` ([`crate::status::unsupported`]); one
/// that cannot be reached or has not been unlocked answers `GONE` ([`crate::status::unavailable`]) with a reason that holds no
/// value, and the host asks the person instead.
///
/// `lock` and `unlock` have defaults: a provider that cannot be locked is always unlocked, and refuses an unlock with `UNSUPPORTED`.
/// A provider that holds its secrets behind a password (an operating system's store, a vault) answers `lock` with its state and takes
/// the password in `unlock`; the host gives it the one the person typed, or the one another provider holds.
#[guatiao::kind(name = "secret_provider")]
pub trait SecretProvider: Send + Sync {
    /// What it is and can do. Cheap, and the same on every call.
    fn describe(&self) -> Result<ProviderInfo, ProviderError>;

    /// The names it holds, and nothing else. `UNSUPPORTED` when [`ProviderInfo::can_list`] is false.
    fn names(
        &self,
        spawner: Object<dyn ProcessSpawner>,
        reach: &dyn HostReach,
    ) -> Result<Names, ProviderError>;

    /// What it holds under `request`'s name: [`Held::none`] when nothing.
    fn get(
        &self,
        request: Named,
        spawner: Object<dyn ProcessSpawner>,
        reach: &dyn HostReach,
    ) -> Result<Held, ProviderError>;

    /// Keeps a value, replacing one of that name. `UNSUPPORTED` when [`ProviderInfo::can_store`] is false.
    fn put(
        &self,
        request: Keeping,
        spawner: Object<dyn ProcessSpawner>,
        reach: &dyn HostReach,
    ) -> Result<(), ProviderError>;

    /// Forgets what it keeps under the name; not having it is no error. `UNSUPPORTED` when [`ProviderInfo::can_store`] is false.
    fn forget(
        &self,
        request: Named,
        spawner: Object<dyn ProcessSpawner>,
        reach: &dyn HostReach,
    ) -> Result<(), ProviderError>;

    /// Whether it can be read now, asked without changing anything. The default: [`Lock::unlocked`].
    fn lock(
        &self,
        spawner: Object<dyn ProcessSpawner>,
        reach: &dyn HostReach,
    ) -> Result<Lock, ProviderError> {
        let _ = (spawner, reach);
        Ok(Lock::unlocked())
    }

    /// Unlocks it with the secret in `request`. A secret that does not unlock it answers `BAD_VALUE` and leaves it locked. The
    /// default: `UNSUPPORTED`.
    fn unlock(
        &self,
        request: Unlocking,
        spawner: Object<dyn ProcessSpawner>,
        reach: &dyn HostReach,
    ) -> Result<(), ProviderError> {
        let _ = (request, spawner, reach);
        Err(crate::status::unsupported("this provider cannot be locked"))
    }

    /// The instances of this provider found on this computer that no configuration names (a password manager's vaults, say). The
    /// host lists them beside the configured entries and makes one by its id when a reference names it and no entry does; an entry of
    /// the same id wins. It lists names and capabilities, never a value. The default: none.
    fn discover(
        &self,
        spawner: Object<dyn ProcessSpawner>,
        reach: &dyn HostReach,
    ) -> Result<FoundProviders, ProviderError> {
        let _ = (spawner, reach);
        Ok(FoundProviders::none())
    }
}

/// Why `name` cannot be a secret's name, or `None` when it can: text of any length with no control character.
#[must_use]
pub fn name_problem(name: &str) -> Option<String> {
    if name.is_empty() {
        return Some(String::from("a secret's name is not empty"));
    }
    name.chars()
        .any(char::is_control)
        .then(|| String::from("a secret's name has a control character"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_of_text_with_no_control_character_is_usable() {
        assert_eq!(name_problem("github_token"), None);
        assert_eq!(name_problem("Work: staging key"), None);
        assert_eq!(name_problem(&"a".repeat(100_000)), None);
    }

    #[test]
    fn an_empty_or_control_name_is_refused() {
        for name in ["", "a\nb", "a\u{0}b"] {
            assert!(name_problem(name).is_some(), "{name:?}");
        }
    }

    #[test]
    fn a_description_needs_a_title() {
        assert_eq!(ProviderInfo::new("Form").problem(), None);
        assert!(ProviderInfo::new("  ").problem().is_some());
    }

    #[test]
    fn a_held_secret_is_never_printed() {
        let held = Held::of("hunter2-plain").expiring(60);
        assert!(!alloc::format!("{held:?}").contains("hunter2"));
        let keeping = Keeping::new("n", "hunter2-plain");
        assert!(!alloc::format!("{keeping:?}").contains("hunter2"));
    }
}
