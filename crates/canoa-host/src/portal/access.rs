//! The portal's sign-in providers: an ordered list of coqui-access authenticators, each credential going to the provider that
//! claims it, and every method ending at an account of the operating system.
//!
//! A name and a password go, in list order, to the providers that take a password: `Unknown` passes the credential on and
//! `Invalid` ends the try. A certificate the trusted proxy forwarded (DER in base64 or PEM, in one header) goes to the providers that
//! take a request, as the chain a transport would have verified the key of; they decide whether to trust it (pinned, or signed
//! by a CA) and which account it is. Whoever a provider names is then looked up in the operating system's own directory under the portal's `min_uid` and `groups`, so a
//! method adds a way in and never a person.

mod certs;
mod codes;
mod owners;
mod passkeys;

#[cfg(test)]
mod tests;

use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::fmt;
use core::net::IpAddr;
use std::path::{Path, PathBuf};

use coqui_access::guatiao::library::{ImportSearch, Registry};
use coqui_access::guatiao::schema::{SchemaDoc, inline_refs};
use coqui_access::guatiao::{Alloc, Map, ToValue, Value, ValueError};
use coqui_access::{
    Accounts as AccountKind, Attempt as Credential, Authenticator, Directory, Lookup, Verdict,
    takes,
};
use coqui_access_kit::matcher::{Match, Matcher};
use coqui_access_signin::SignInRules;
use coqui_access_system::SystemAccounts;

pub use certs::PinEntry;
use certs::{PinStore, build_matcher, forwarded, now, pin_store};
pub use codes::FactorEntry;
use codes::{CodeStore, KeyError, code_accounts, code_files};
use coqui_access_claims::forwarded::{Forwarded, Proxies};
use owners::Owners;
pub(crate) use owners::owner_of;
use passkeys::PasskeyStore;

use super::settings::{Entry, Settings};
use super::signin::{
    Accounts, CertificateStatus, CodeCheck, Enrolment, FactorError, FactorStanding, Held, Kept,
    MAX_PASSWORD, Method, PasskeyAnswer, PasskeyChallenge, PasskeyError, PasskeyInfo, PinError,
    SignIn, Standing, valid_user,
};

/// The provider id of the operating system's accounts.
pub const SYSTEM: &str = "coqui_access_system";

/// The provider that reads a certificate a front proxy forwarded and answers by its claims. The portal refuses it: it trusts what
/// the proxy says, and a proxy that ignores certificate errors makes every claim a stranger's.
const PROXY: &str = "coqui_access_proxy";

coqui_access::guatiao::local_providers!(
    id = "canoa-portal",
    version = env!("CARGO_PKG_VERSION"),
    providers = [SystemAccounts, SignInRules]
);

/// One authenticator of the list, built.
struct Link {
    id: String,
    authenticator: Arc<dyn Authenticator>,
    /// The provider's own directory, for naming whoever it says is valid; none for a provider that offers no directory.
    directory: Option<Arc<dyn Directory>>,
    /// Whether it takes the forwarded certificate rather than a password.
    takes_request: bool,
    /// Whose each record is, for a provider that keeps an owner for each: an answer that names another owner, or none, is
    /// refused, so that an account made again under a name or a user id does not inherit what the one before had.
    owners: Option<Arc<Owners>>,
}

/// The portal's accounts: the authenticators of `Settings::authenticators`, in order, over the operating system's directory.
pub struct Access {
    /// Who the operating system admits (`min_uid`, `groups`): every method ends here.
    system: SystemAccounts,
    passwords: Vec<Link>,
    certificates: Vec<Link>,
    /// Whose headers are believed, and the header the proxy puts the verified-or-not client certificate in.
    proxies: Proxies,
    pins: Option<PinStore>,
    /// Ties the claims of a certificate to an account for a provider that names none.
    matcher: Matcher,
    /// The directory the matcher asks, in place of the operating system's: only a test sets it, since only the operating
    /// system's accounts give the numeric user id the match is compared with.
    matcher_directory: Option<Arc<dyn Directory>>,
    /// The one-time codes, when a provider keeps them.
    codes: Option<CodeStore>,
    /// The passkeys, when a provider keeps them.
    passkeys: Option<PasskeyStore>,
    /// Dropped after the links, whose instances point into what it loaded.
    _registry: Arc<Registry>,
}

impl fmt::Debug for Access {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Access")
            .field("passwords", &self.passwords.len())
            .field("certificates", &self.certificates.len())
            .field("passkeys", &self.passkeys.is_some())
            .finish_non_exhaustive()
    }
}

/// A registry holding the providers the portal has built in.
pub(super) fn new_registry() -> Result<Registry, String> {
    let mut registry = Registry::new("canoa-portal", env!("CARGO_PKG_VERSION"));
    registry
        .register_local("canoa-portal", library)
        .map_err(|error| error.to_string())?;
    Ok(registry)
}

/// The setting a provider that keeps an owner for each record declares: with it on, a record that names no owner opens nothing.
const OWNED_ONLY: &str = "owned_only";

/// Whether the provider `id` declares the setting `key` among its own.
fn declares(registry: &Registry, id: &str, key: &str) -> bool {
    let Some(Ok(offer)) = registry.offer::<dyn Authenticator>(id) else {
        return false;
    };
    offer
        .config_schema()
        .and_then(|schema| inline_refs(schema).ok())
        .and_then(|schema| SchemaDoc::from_value(&schema).ok())
        .is_some_and(|schema| schema.property(key).is_some())
}

/// The configuration an entry builds from. The operating system's provider takes the portal's own `pam_service`,
/// `account_check`, `min_uid` and `groups` for each key the entry leaves out, so the default list signs in as the portal always has; a provider that keeps
/// an owner for each record takes `owned_only = true` unless the entry says otherwise.
fn config_of(entry: &Entry, settings: &Settings, registry: &Registry) -> Result<Map, String> {
    let mut config = entry.config.clone();
    if declares(registry, &entry.provider, OWNED_ONLY) {
        leave_out(&mut config, OWNED_ONLY, true.to_value_in(Alloc::rust()))?;
    }
    if entry.provider == SYSTEM {
        leave_out(
            &mut config,
            "pam_service",
            settings.pam_service.to_value_in(Alloc::rust()),
        )?;
        leave_out(
            &mut config,
            "account_check",
            settings.account_check.to_value_in(Alloc::rust()),
        )?;
        leave_out(
            &mut config,
            "min_uid",
            settings.min_uid.to_value_in(Alloc::rust()),
        )?;
        leave_out(
            &mut config,
            "groups",
            settings.groups.to_value_in(Alloc::rust()),
        )?;
    }
    Ok(config)
}

/// Sets `key` to `value` unless the entry's own configuration already holds it.
fn leave_out(config: &mut Map, key: &str, value: Result<Value, ValueError>) -> Result<(), String> {
    if !config.contains_key(key) {
        config.set(
            key,
            value.map_err(|_| format!("the setting {key:?} cannot be a value"))?,
        );
    }
    Ok(())
}

/// Refuses a library unless it and every directory above it belong to root and nobody else may write them: the portal runs its
/// code, so whoever can replace the file can run as the portal.
pub(super) fn check_library(library: &Path) -> Result<(), String> {
    use std::os::unix::fs::MetadataExt as _;
    let real = std::fs::canonicalize(library).map_err(|error| error.to_string())?;
    for each in real.ancestors() {
        let meta =
            std::fs::metadata(each).map_err(|error| format!("{}: {error}", each.display()))?;
        if meta.uid() != 0 {
            return Err(format!("{} is not owned by root", each.display()));
        }
        if meta.mode() & 0o022 != 0 {
            return Err(format!(
                "{} can be written by a group or others",
                each.display()
            ));
        }
    }
    Ok(())
}

/// The files a provider's configuration keeps accounts in (`source` and `waiting`) that a group or others can read.
fn loose_sources(config: &Map) -> Vec<PathBuf> {
    use std::os::unix::fs::MetadataExt as _;
    ["source", "waiting"]
        .iter()
        .filter_map(|key| super::settings::text_at(config, &[*key, "file", "path"]))
        .map(PathBuf::from)
        .filter(|path| {
            std::fs::metadata(path).is_ok_and(|meta| meta.is_file() && meta.mode() & 0o077 != 0)
        })
        .collect()
}

pub(super) fn open_library(registry: &mut Registry, library: &Path) -> Result<(), String> {
    registry.set_import_search(ImportSearch::Library);
    registry
        .load_file(library)
        .map(drop)
        .map_err(|error| error.to_string())
}

impl Access {
    /// The providers `settings.authenticators` name, built, over the system directory `settings` describes.
    ///
    /// # Errors
    ///
    /// A message naming the provider, for one that is not there, does not load, refuses its configuration, takes only bearer
    /// keys, or leaves the portal with no way to sign anyone in.
    pub fn new(settings: &Settings) -> Result<Self, String> {
        let system = SystemAccounts::builder()
            .pam_service(&settings.pam_service)
            .account_check(settings.account_check.into())
            .min_uid(settings.min_uid)
            .groups(settings.groups.iter().cloned())
            .build()
            .map_err(|error| error.to_string())?;
        let mut registry = new_registry()?;
        if settings.libraries_any_owner {
            tracing::warn!(
                "libraries_any_owner: provider libraries are loaded whoever owns or may write them"
            );
        }
        let built_in = |id: &str| id == SYSTEM;
        if settings
            .authenticators
            .iter()
            .any(|entry| entry.provider == PROXY)
        {
            return Err(format!(
                "authenticators: {PROXY} is not used by the portal: a certificate it takes from a header the proxy sets is believed whatever the proxy checked; use `coqui_access_mtls` behind the portal's certificate header"
            ));
        }
        for entry in &settings.authenticators {
            match (&entry.library, built_in(&entry.provider)) {
                (Some(path), false) => {
                    if !settings.libraries_any_owner {
                        check_library(path)
                            .map_err(|why| format!("authenticators: {}: {why}", entry.provider))?;
                    }
                    open_library(&mut registry, path)
                        .map_err(|why| format!("authenticators: {}: {why}", entry.provider))?;
                }
                (Some(_), true) => {
                    return Err(format!(
                        "authenticators: {} is built in; leave its `library` out",
                        entry.provider
                    ));
                }
                (None, false) => {
                    return Err(format!(
                        "authenticators: {} is not built in; name the `library` that provides it",
                        entry.provider
                    ));
                }
                (None, true) => {}
            }
        }
        let mut passwords = Vec::new();
        let mut certificates = Vec::new();
        let mut pins = None;
        let mut codes = None;
        let mut passkeys = None;
        let matcher = build_matcher(settings)?;
        for entry in &settings.authenticators {
            for path in loose_sources(&entry.config) {
                tracing::warn!(
                    "authenticators: {}: {} can be read by a group or others; restrict it to the portal's account",
                    entry.provider,
                    path.display()
                );
            }
            let config = Value::from(
                config_of(entry, settings, &registry)
                    .map_err(|why| format!("authenticators: {}: {why}", entry.provider))?,
            );
            let mut link = link(&registry, &entry.provider, &config)?;
            let description = link
                .authenticator
                .describe()
                .map_err(|error| format!("authenticators: {}: {error}", entry.provider))?;
            // A provider that keeps an owner for each record is asked through its own account kind whose each one is.
            let kept = match description.takes.as_deref() {
                Some(takes::REQUEST) => Some(Kept::Certificate),
                Some(takes::OTP) => Some(Kept::Code),
                Some(takes::PASSKEY) => Some(Kept::Passkey),
                _ => None,
            };
            if let Some(kept) = kept
                && declares(&registry, &entry.provider, OWNED_ONLY)
                && let Some(Ok(offer)) = registry.offer::<dyn AccountKind>(&entry.provider)
            {
                let accounts: Arc<dyn AccountKind> = Arc::new(
                    offer
                        .instantiate(&config)
                        .map_err(|error| format!("authenticators: {}: {error}", entry.provider))?,
                );
                link.owners = Some(Owners::new(kept, accounts));
            }
            if entry.enrol && description.takes.as_deref() != Some(takes::REQUEST) {
                return Err(format!(
                    "authenticators: {} does not take a certificate, so it cannot keep enrolled ones",
                    entry.provider
                ));
            }
            match description.takes.as_deref() {
                Some(takes::KEY) => {
                    tracing::info!(
                        "authenticators: {} takes bearer keys, which are not a sign-in for the page; skipped",
                        entry.provider
                    );
                }
                Some(takes::REQUEST) => {
                    if entry.enrol {
                        pins = Some(pin_store(
                            &registry,
                            &entry.provider,
                            &config,
                            &link,
                            code_files(&entry.config),
                        )?);
                    }
                    certificates.push(Link {
                        takes_request: true,
                        ..link
                    });
                }
                Some(takes::OTP) => {
                    if codes.is_some() {
                        return Err(
                            "authenticators: at most one provider keeps one-time codes".to_owned()
                        );
                    }
                    // The authenticator and the account kind are two instances of the provider; only a file they share makes
                    // a setup the one visible to the other.
                    if !entry.config.contains_key("source") {
                        return Err(format!(
                            "authenticators: {} needs a `source` file to keep one-time codes in",
                            entry.provider
                        ));
                    }
                    let owners = link.owners.clone().ok_or_else(|| {
                        format!(
                            "authenticators: {}: it keeps no owner for its records (it has no `owned_only` setting), so an account made again under a user id would inherit their code",
                            entry.provider
                        )
                    })?;
                    codes = Some(CodeStore {
                        accounts: code_accounts(&registry, &entry.provider, &config)?,
                        owners,
                        link,
                        files: code_files(&entry.config),
                    });
                }
                Some(takes::PASSKEY) => {
                    if passkeys.is_some() {
                        return Err(
                            "authenticators: at most one provider keeps passkeys".to_owned()
                        );
                    }
                    // The challenger, the authenticator and the account kind are three instances of the provider; only the
                    // files they share make a ceremony begun on one visible to the others.
                    if !entry.config.contains_key("source") {
                        return Err(format!(
                            "authenticators: {} needs a `source` file to keep passkeys in",
                            entry.provider
                        ));
                    }
                    passkeys = Some(passkeys::store(
                        &registry,
                        &entry.provider,
                        &config,
                        link,
                        passkeys::files_of(&entry.config),
                    )?);
                }
                // A provider that says nothing of what it takes is asked for a name and a password.
                Some(takes::PASSWORD) | None => passwords.push(link),
                Some(other) => {
                    return Err(format!(
                        "authenticators: {} takes {other:?}, which the portal does not know",
                        entry.provider
                    ));
                }
            }
        }
        if passwords.is_empty() && certificates.is_empty() && passkeys.is_none() {
            return Err("authenticators: none signs anyone in".to_owned());
        }
        Ok(Self {
            system,
            passwords,
            certificates,
            proxies: settings.proxies()?,
            pins,
            matcher,
            matcher_directory: None,
            codes,
            passkeys,
            _registry: Arc::new(registry),
        })
    }

    /// The account called `name` as the portal admits one (`min_uid`, `groups`), for an administrator's command: its name as the
    /// system spells it and its user id.
    ///
    /// # Errors
    ///
    /// A message when the system does not have it, the portal would not admit it, or the directory failed.
    pub fn admitted(&self, name: &str) -> Result<(String, u32), String> {
        match self.admit(name, "") {
            SignIn::Admitted { user, uid, .. } => Ok((user, uid)),
            SignIn::Failed(why) => Err(why),
            _ => Err("not an account this portal signs in".to_owned()),
        }
    }

    /// Who has a one-time code set up, being set up or reset, for an administrator's listing.
    ///
    /// # Errors
    ///
    /// A message when no provider keeps codes or its store cannot be read.
    pub fn list_factors(&self) -> Result<Vec<FactorEntry>, String> {
        self.codes
            .as_ref()
            .ok_or_else(|| "this portal keeps no one-time codes".to_owned())?
            .list_factors()
    }

    /// Removes the code whose record is called `key` (`1000:alice`, as the listing shows it) and marks it reset: for an account
    /// that is gone, whose name no command can give.
    ///
    /// # Errors
    ///
    /// A message for a key that is not one, a portal that keeps no codes or a store that cannot be written.
    pub fn reset_by_id(&self, key: &str) -> Result<bool, String> {
        if codes::split_key(key).is_none() {
            // A record no account's key names is one that says nothing of whose it is, or cannot be read: it goes whole.
            let listed = |found: Vec<(&'static str, Result<Vec<String>, String>)>| {
                found.into_iter().any(|(kind, keys)| {
                    kind == "code" && keys.is_ok_and(|keys| keys.iter().any(|each| each == key))
                })
            };
            if let Some(store) = &self.codes
                && (listed(self.unowned_records()) || listed(self.unreadable_records()))
            {
                return store.remove_key(key);
            }
            return Err("not a code id: it is a user id, a colon and a user name".to_owned());
        }
        self.reset_key(key).map_err(|error| match error {
            KeyError::Unsupported => "this portal keeps no one-time codes".to_owned(),
            KeyError::Failed(why) => why,
        })
    }

    fn reset_key(&self, key: &str) -> Result<bool, KeyError> {
        self.codes
            .as_ref()
            .ok_or(KeyError::Unsupported)?
            .reset_key(key)
    }

    /// Lifts the reset marks of the user id under other names, which were the accounts it was before, once an administrator has
    /// set a code up for the account: the provider lifts the mark of that account itself when its first code is confirmed.
    ///
    /// # Errors
    ///
    /// A message when the marks cannot be removed.
    pub fn clear_reset(&self, uid: u32) -> Result<(), String> {
        let Some(store) = &self.codes else {
            return Ok(());
        };
        store.clear_reset(uid)
    }

    /// Whether the files the one-time codes are kept in, and the folder they are made in, belong to the account this process runs
    /// as: an administrator's command run as another account would make files the portal's account cannot read. Nothing is made
    /// by building an `Access`, so this is asked before the command changes anything.
    ///
    /// # Errors
    ///
    /// A message naming the path and whose it is.
    pub fn check_code_files_owned(&self) -> Result<(), String> {
        self.codes
            .as_ref()
            .map_or(Ok(()), CodeStore::check_files_owned)
    }

    /// Who has passkeys, for an administrator's listing: each account's name and its passkeys, never a key.
    ///
    /// # Errors
    ///
    /// A message when no provider keeps passkeys or its store cannot be read.
    pub fn list_passkeys(&self) -> Result<Vec<(String, Vec<PasskeyInfo>)>, String> {
        self.passkeys
            .as_ref()
            .ok_or_else(|| "this portal keeps no passkeys".to_owned())?
            .all()
            .map_err(|error| format!("{error:?}"))
    }

    /// Takes the passkey `id`, or every passkey, from the account called `name` (as the provider keeps it, which is the system's
    /// spelling: an account that is gone still has its name), and returns how many went. The sessions a passkey opened end at
    /// their next use.
    ///
    /// # Errors
    ///
    /// A message when no provider keeps passkeys or its store cannot be written.
    pub fn remove_passkeys_of(&self, name: &str, id: Option<&str>) -> Result<usize, String> {
        let store = self
            .passkeys
            .as_ref()
            .ok_or_else(|| "this portal keeps no passkeys".to_owned())?;
        let held = store
            .all()
            .map_err(|error| format!("{error:?}"))?
            .into_iter()
            .find(|(each, _)| each == name)
            .map(|(_, passkeys)| passkeys)
            .unwrap_or_default();
        match id {
            Some(id) => {
                if !held.iter().any(|passkey| passkey.id == id) {
                    return Ok(0);
                }
                store
                    .drop_credential(name, id)
                    .map(usize::from)
                    .map_err(|error| format!("{error:?}"))
            }
            None => {
                let count = held.len();
                store
                    .remove_account(name)
                    .map(|_| count)
                    .map_err(|error| format!("{error:?}"))
            }
        }
    }

    /// Every record of the certificate store, for an administrator's listing: never a fingerprint.
    ///
    /// # Errors
    ///
    /// A message when no provider keeps enrolled certificates or its store cannot be read.
    pub fn list_pins(&self) -> Result<Vec<PinEntry>, String> {
        self.pins
            .as_ref()
            .ok_or_else(|| "this portal keeps no enrolled certificates".to_owned())?
            .list()
    }

    /// Takes the record kept under `name` from the certificate store, whatever it holds and whether or not it can be read: an
    /// administrator's. `false` when there was none. The sessions its certificate opened end at their next use.
    ///
    /// # Errors
    ///
    /// A message when no provider keeps enrolled certificates or its store cannot be written.
    pub fn remove_pin(&self, name: &str) -> Result<bool, String> {
        self.pins
            .as_ref()
            .ok_or_else(|| "this portal keeps no enrolled certificates".to_owned())?
            .remove(name)
    }

    /// Whether the files enrolled certificates are kept in, and the folder they are made in, belong to the account this process
    /// runs as: an administrator's command run as another account would make files the portal's account cannot read.
    ///
    /// # Errors
    ///
    /// A message naming the path and whose it is.
    pub fn check_pin_files_owned(&self) -> Result<(), String> {
        self.pins
            .as_ref()
            .map_or(Ok(()), |store| codes::check_owned(&store.files))
    }

    /// The keys of the records each factor's provider holds and cannot read, by what it keeps (`code`, `passkey`,
    /// `certificate`), for the log at the portal's start and the administrator's listings. Whoever such a record is kept for is
    /// asked for that factor and refused until an administrator removes it, or it can be read again.
    pub fn unreadable_records(&self) -> Vec<(&'static str, Result<Vec<String>, String>)> {
        let mut found = Vec::new();
        if let Some(store) = &self.codes {
            found.push((
                "code",
                coqui_access_signin::unreadable(store.accounts.as_ref())
                    .map_err(|error| error.to_string()),
            ));
        }
        if let Some(store) = &self.passkeys {
            found.push((
                "passkey",
                store.unreadable().map_err(|error| format!("{error:?}")),
            ));
        }
        if let Some(store) = &self.pins {
            found.push((
                "certificate",
                coqui_access_signin::unreadable(store.accounts.as_ref())
                    .map_err(|error| error.to_string()),
            ));
        }
        found
    }

    /// Writes to the log each record [`unreadable_records`](Self::unreadable_records) finds, with the command that removes it.
    pub fn log_unreadable(&self) {
        for (kind, keys) in self.unreadable_records() {
            match keys {
                Ok(keys) => {
                    let mut reasons = self.unreadable_reasons(kind);
                    for key in keys {
                        let why = reasons
                            .remove(&key)
                            .map_or_else(String::new, |why| alloc::format!(" ({why})"));
                        tracing::warn!(
                            "a {kind} record kept under {key} cannot be read{why}: its account is refused that way in until it is removed ({}) or its key is given back",
                            removal(kind, &key)
                        );
                    }
                }
                Err(why) => tracing::warn!("the {kind} records cannot be listed: {why}"),
            }
        }
    }

    /// What the provider says is wrong with the records of `kind` it read and cannot use, by the key each is kept under.
    fn unreadable_reasons(&self, kind: &str) -> BTreeMap<String, String> {
        let accounts = match kind {
            "code" => self.codes.as_ref().map(|store| &store.accounts),
            "passkey" => self.passkeys.as_ref().map(|store| &store.accounts),
            _ => self.pins.as_ref().map(|store| &store.accounts),
        };
        accounts
            .and_then(|accounts| accounts.accounts().ok())
            .into_iter()
            .flatten()
            .filter_map(|account| Some((account.name, account.unreadable_reason?)))
            .collect()
    }

    /// The providers that keep an owner for each record, with what they keep.
    fn owned(&self) -> Vec<&Arc<Owners>> {
        let every = self
            .certificates
            .iter()
            .map(|link| link.owners.as_ref())
            .chain([
                self.codes.as_ref().map(|store| &store.owners),
                self.passkeys.as_ref().map(|store| &store.owners),
            ]);
        let mut found: Vec<&Arc<Owners>> = Vec::new();
        for owners in every.flatten() {
            if !found.iter().any(|seen| Arc::ptr_eq(seen, owners)) {
                found.push(owners);
            }
        }
        found
    }

    /// Writes onto each record made before owners were kept whose it is, from the record alone (a certificate's or passkey's
    /// name with its `uid:<n>` group, a code's key), and writes to the log each record that says nothing of whose it is, with
    /// the command that removes it. `canoa portal` runs it once at its start, before it answers anybody. A provider whose table
    /// cannot be reached keeps the group's check, and its claim is tried again at its next use; the portal starts all the same.
    pub fn claim_owners(&self) {
        for owners in self.owned() {
            let kind = owners::kind(owners.kept());
            match owners.claim() {
                Ok(left) => {
                    for key in left.unowned {
                        tracing::warn!(
                            "a {kind} record kept under {key} says nothing of whose it is: it opens nothing until it is removed ({})",
                            removal(kind, &key)
                        );
                    }
                }
                Err(why) => tracing::warn!(
                    "the {kind} records' owners could not be written: {why}; a record with no owner is judged by its group until they are"
                ),
            }
        }
    }

    /// The keys of the records each provider that keeps owners holds with no owner and nothing to claim one from, by what it
    /// keeps (`code`, `passkey`, `certificate`): they open nothing, and an administrator removes them.
    pub fn unowned_records(&self) -> Vec<(&'static str, Result<Vec<String>, String>)> {
        self.owned()
            .into_iter()
            .map(|owners| (owners::kind(owners.kept()), owners.unowned()))
            .collect()
    }

    /// Whether the files the passkeys are kept in, and the folder they are made in, belong to the account this process runs as: an
    /// administrator's command run as another account would make files the portal's account cannot read.
    ///
    /// # Errors
    ///
    /// A message naming the path and whose it is.
    pub fn check_passkey_files_owned(&self) -> Result<(), String> {
        self.passkeys
            .as_ref()
            .map_or(Ok(()), |store| codes::check_owned(&store.files))
    }

    /// Clears what the portal counted of an account's failed second-step tries, and the provider's delay of it, for a person who
    /// was locked out by someone else's guesses and has changed their password. A portal that is running reads the time written
    /// here at the account's next try.
    ///
    /// # Errors
    ///
    /// A message when the time cannot be written or the provider cannot be asked.
    pub fn unlock(&self, user: &str, uid: u32) -> Result<(), String> {
        self.codes
            .as_ref()
            .ok_or_else(|| "this portal keeps no one-time codes".to_owned())?
            .unlock(user, uid)
    }

    /// The account a provider's valid answer names, if the operating system admits it: its name and user id.
    fn resolve(&self, link: &Link, lookup: Lookup) -> SignIn {
        // A provider that names no account itself answers by the credential's claims, and the matcher ties them to an account in
        // the directory. Only a certificate the proxy forwarded reaches here, and the directory, not the certificate, decides
        // the account: it is then admitted by the operating system like any other.
        if lookup.by == "claims" {
            return self.match_claims(&link.id, &lookup);
        }
        let named = if link.id == SYSTEM {
            self.system.lookup(lookup.clone())
        } else if link.directory.is_none() && lookup.by == "name" {
            // A provider with no directory of its own names the account outright.
            return self.admit(&lookup.value, &link.id);
        } else if let Some(directory) = &link.directory {
            directory.lookup(lookup.clone())
        } else {
            return SignIn::Refused;
        };
        match named {
            Ok(Some(person)) => {
                // The answer and the record it found must name one owner: either, said alone, is the one compared.
                let owner = match (lookup.owner.as_deref(), person.owner.as_deref()) {
                    (Some(said), Some(kept)) if said != kept => return SignIn::Refused,
                    (said, kept) => said.or(kept).map(str::to_owned),
                };
                match self.admit(&person.name, &link.id) {
                    // A record of another owner, or of none, is not this account's: an account made again under the name or
                    // the user id of the one before does not inherit it.
                    SignIn::Admitted { ref user, uid, .. }
                        if link.owners.as_ref().is_some_and(|owners| {
                            !owners.fits(owner.as_deref(), &person.groups, user, uid)
                        }) =>
                    {
                        SignIn::Refused
                    }
                    other => other,
                }
            }
            // A certificate a CA signed names its account by a field of the certificate, which no table of the provider holds.
            Ok(None) if link.takes_request && lookup.by == "name" => {
                self.admit(&lookup.value, &link.id)
            }
            Ok(None) => SignIn::Refused,
            Err(error) => SignIn::Failed(error.to_string()),
        }
    }

    /// The account the matcher finds for the claims `link` answered, or why it is none: none matches, or more than one does.
    fn match_claims(&self, provider: &str, lookup: &Lookup) -> SignIn {
        let directory: &dyn Directory = match &self.matcher_directory {
            Some(directory) => directory.as_ref(),
            None => &self.system,
        };
        match self.matcher.resolve(lookup, directory) {
            Ok(matched) => match matched.result {
                Match::Found(person) => {
                    let admitted = self.admit(&person.name, provider);
                    // The directory that found the person and the operating system that admits the account must mean one
                    // account: the directory gives the account's numeric user id as the person's id.
                    match &admitted {
                        SignIn::Admitted { uid, .. }
                            if person.id.parse::<u32>().ok() != Some(*uid) =>
                        {
                            tracing::info!(
                                "a certificate from {provider} matched a directory account that is not the operating system's account of that name: refused"
                            );
                            SignIn::AccountDiffers
                        }
                        _ => admitted,
                    }
                }
                Match::Ambiguous => {
                    tracing::info!(
                        "a certificate from {} matched more than one account: refused",
                        provider
                    );
                    SignIn::SeveralAccounts
                }
                _ => {
                    tracing::info!(
                        "a certificate from {} matched no account: refused",
                        provider
                    );
                    SignIn::NoAccount
                }
            },
            Err(error) => SignIn::Failed(error.to_string()),
        }
    }

    /// `name` as the operating system admits it: under `min_uid` and `groups`, spelled as the system spells it; `provider` is the
    /// one that accepted the credential.
    fn admit(&self, name: &str, provider: &str) -> SignIn {
        if !valid_user(name) {
            return SignIn::Refused;
        }
        let lookup = Lookup {
            by: "name".to_owned(),
            value: name.to_owned(),
            ..Lookup::default()
        };
        match self.system.lookup(lookup) {
            Ok(Some(person)) if valid_user(&person.name) => match person.id.parse() {
                Ok(uid) => SignIn::Admitted {
                    user: person.name,
                    uid,
                    groups: person.groups,
                    provider: provider.to_owned(),
                },
                Err(_) => SignIn::Refused,
            },
            Ok(_) => SignIn::Refused,
            Err(error) => SignIn::Failed(error.to_string()),
        }
    }

    /// Asks `links` in order, or only the ones `providers` names, in the order it names them: the first that does not pass the
    /// credential on decides. A name no link has is skipped, so a policy naming a provider that is not here asks nobody.
    fn ask(&self, links: &[Link], credential: &Credential, providers: &[String]) -> SignIn {
        self.ask_or(links, credential, providers, SignIn::Refused)
    }

    /// [`Self::ask`], answering `unknown` when every provider asked said it does not know the credential.
    fn ask_or(
        &self,
        links: &[Link],
        credential: &Credential,
        providers: &[String],
        unknown: SignIn,
    ) -> SignIn {
        let chosen: Vec<&Link> = if providers.is_empty() {
            links.iter().collect()
        } else {
            providers
                .iter()
                .filter_map(|id| links.iter().find(|link| &link.id == id))
                .collect()
        };
        for link in chosen {
            if let Some(owners) = &link.owners {
                owners.again();
            }
            match link.authenticator.authenticate(credential.clone()) {
                Ok(Verdict::Unknown) => {}
                Ok(Verdict::Valid(lookup)) => return self.resolve(link, lookup),
                Ok(_) => return SignIn::Refused,
                Err(error) => return SignIn::Failed(error.to_string()),
            }
        }
        unknown
    }
}

fn link(registry: &Registry, id: &str, config: &Value) -> Result<Link, String> {
    let built = |why: String| format!("authenticators: {id}: {why}");
    let offer = registry
        .offer::<dyn Authenticator>(id)
        .ok_or_else(|| built("no provider has that id".to_owned()))?
        .map_err(|_| built("it is not an authenticator".to_owned()))?;
    offer.available().map_err(|why| built(why.to_string()))?;
    let authenticator: Arc<dyn Authenticator> = Arc::new(
        offer
            .instantiate(config)
            .map_err(|error| built(error.to_string()))?,
    );
    let directory = if id == SYSTEM {
        None
    } else {
        match registry.offer::<dyn Directory>(id) {
            Some(Ok(offer)) => {
                let directory: Arc<dyn Directory> = Arc::new(
                    offer
                        .instantiate(config)
                        .map_err(|error| built(error.to_string()))?,
                );
                Some(directory)
            }
            _ => None,
        }
    };
    Ok(Link {
        id: id.to_owned(),
        authenticator,
        directory,
        takes_request: false,
        owners: None,
    })
}

impl Accounts for Access {
    fn methods(&self) -> Vec<Method> {
        let mut methods = Vec::new();
        if !self.passwords.is_empty() {
            methods.push(Method::Password);
        }
        if !self.certificates.is_empty() {
            methods.push(Method::Certificate);
        }
        if self.codes.is_some() {
            methods.extend([Method::Totp, Method::RecoveryCode]);
        }
        if self.passkeys.is_some() {
            methods.push(Method::Passkey);
        }
        methods
    }

    fn sign_in(&self, user: &str, password: &str, providers: &[String]) -> SignIn {
        if self.passwords.is_empty()
            || !valid_user(user)
            || password.is_empty()
            || password.len() > MAX_PASSWORD
        {
            return SignIn::Refused;
        }
        let credential = Credential {
            name: Some(user.to_owned()),
            secret: Some(password.to_owned()),
            ..Credential::default()
        };
        self.ask(&self.passwords, &credential, providers)
    }

    fn sign_in_certificate(
        &self,
        headers: &[(String, String)],
        client: IpAddr,
        providers: &[String],
    ) -> SignIn {
        if self.certificates.is_empty() {
            return SignIn::Refused;
        }
        let certificate = match forwarded(&self.proxies, headers) {
            Forwarded::Certificate(certificate) => certificate,
            Forwarded::Unreadable => return SignIn::Unreadable,
            _ => return SignIn::NoCertificate,
        };
        // Pinned trust does not look at dates, and a certificate past them is not one to let in.
        if certificate.expired(now()) {
            return SignIn::Expired;
        }
        let chain = certificate.chain;
        // The proxy proved the browser holds the leaf's key, and the portal believes the proxy only on its own socket; whether
        // the certificate is trusted is for the provider to say.
        let credential = Credential {
            certificates: Some(chain.into_iter().map(Into::into).collect()),
            secure: Some(true),
            // Where the browser is, which the providers that keep a waiting list of unknown certificates record.
            peer: Some(client.to_string()),
            ..Credential::default()
        };
        self.ask_or(&self.certificates, &credential, providers, SignIn::Unpinned)
    }

    fn carries_certificate(&self, headers: &[(String, String)]) -> bool {
        !matches!(forwarded(&self.proxies, headers), Forwarded::Absent)
    }

    fn certificate_subject(&self, headers: &[(String, String)]) -> Option<String> {
        certs::presented(&self.proxies, headers)
            .ok()
            .flatten()
            .map(|presented| presented.subject)
            .filter(|subject| !subject.is_empty())
    }

    fn certificate_status(
        &self,
        user: &str,
        uid: u32,
        headers: &[(String, String)],
    ) -> Option<CertificateStatus> {
        Some(
            self.pins
                .as_ref()?
                .status(&self.proxies, user, uid, headers),
        )
    }

    fn certificate_stands(
        &self,
        user: &str,
        uid: u32,
        provider: &str,
        fingerprint: &str,
    ) -> Result<bool, PinError> {
        match &self.pins {
            Some(pins) if pins.provider == provider => pins.holds(user, uid, fingerprint),
            _ => Ok(true),
        }
    }

    fn pin(&self, user: &str, uid: u32, headers: &[(String, String)]) -> Result<(), PinError> {
        self.pins
            .as_ref()
            .ok_or(PinError::Unsupported)?
            .pin(&self.proxies, user, uid, headers)
    }

    fn unpin(&self, user: &str, uid: u32) -> Result<bool, PinError> {
        self.pins
            .as_ref()
            .ok_or(PinError::Unsupported)?
            .unpin(user, uid)
    }

    fn held_under(&self, user: &str, uid: u32, kept: Kept) -> Option<Held> {
        let (accounts, owners, key) = match kept {
            Kept::Code => self
                .codes
                .as_ref()
                .map(|store| (&store.accounts, &store.owners, owner_of(user, uid)))?,
            Kept::Passkey => self
                .passkeys
                .as_ref()
                .map(|store| (&store.accounts, &store.owners, user.to_owned()))?,
            _ => self
                .pins
                .as_ref()
                .map(|store| (&store.accounts, &store.owners, user.to_owned()))?,
        };
        let all = accounts.accounts().ok()?;
        let record = all.iter().find(|record| record.name == key)?;
        if record.is_unreadable() {
            return Some(Held::Unreadable);
        }
        let theirs = owners.fits(record.owner.as_deref(), &record.groups, user, uid);
        if record.owner.is_none() && !theirs {
            return Some(Held::Unowned);
        }
        (theirs && record.disabled == Some(true)).then_some(Held::Disabled)
    }

    fn check_code(
        &self,
        user: &str,
        uid: u32,
        method: Method,
        code: &str,
        providers: &[String],
    ) -> CodeCheck {
        let Some(store) = &self.codes else {
            return CodeCheck::Refused;
        };
        store.check_code(user, uid, method, code, providers)
    }

    fn factor_record(&self, user: &str, uid: u32) -> (FactorStanding, Option<i64>) {
        let Some(store) = &self.codes else {
            return (FactorStanding::Unsupported, None);
        };
        store.factor_record(user, uid)
    }

    fn unlock_stamp(&self, user: &str, uid: u32) -> Option<i64> {
        self.codes
            .as_ref()?
            .unlock_stamp(&codes::code_key(user, uid))
    }

    fn begin_factor(
        &self,
        user: &str,
        uid: u32,
        proved_current: bool,
    ) -> Result<Enrolment, FactorError> {
        self.codes
            .as_ref()
            .ok_or(FactorError::Unsupported)?
            .begin_factor(user, uid, proved_current)
    }

    fn confirm_factor(&self, user: &str, uid: u32, code: &str) -> Result<String, FactorError> {
        self.codes
            .as_ref()
            .ok_or(FactorError::Unsupported)?
            .confirm_factor(user, uid, code)
    }

    fn reset_factor(&self, user: &str, uid: u32) -> Result<bool, FactorError> {
        self.reset_key(&codes::code_key(user, uid))
            .map_err(|error| match error {
                KeyError::Unsupported => FactorError::Unsupported,
                KeyError::Failed(why) => FactorError::Failed(why),
            })
    }

    fn passkey_challenge(
        &self,
        account: Option<(&str, u32)>,
        client: IpAddr,
        providers: &[String],
    ) -> Result<PasskeyChallenge, PasskeyError> {
        self.passkeys
            .as_ref()
            .ok_or(PasskeyError::Unsupported)?
            .challenge(account, client, providers)
    }

    fn sign_in_passkey(
        &self,
        answer: &str,
        challenge: &str,
        client: IpAddr,
        providers: &[String],
    ) -> PasskeyAnswer {
        let refused = |result| PasskeyAnswer {
            result,
            credential: None,
        };
        let Some(store) = &self.passkeys else {
            return refused(SignIn::Refused);
        };
        match store.authenticate(answer, challenge, client, providers) {
            Ok(Verdict::Valid(lookup)) => {
                let credential = lookup
                    .claims
                    .as_ref()
                    .and_then(|claims| claims.get("passkey.credential").first().cloned());
                let result = self.resolve(&store.link, lookup);
                let credential = matches!(result, SignIn::Admitted { .. })
                    .then_some(credential)
                    .flatten();
                PasskeyAnswer { result, credential }
            }
            Ok(_) => refused(SignIn::Refused),
            Err(PasskeyError::Failed(why)) => refused(SignIn::Failed(why)),
            Err(_) => refused(SignIn::Refused),
        }
    }

    fn passkeys(&self, user: &str, uid: u32) -> Result<Vec<PasskeyInfo>, PasskeyError> {
        self.passkeys
            .as_ref()
            .ok_or(PasskeyError::Unsupported)?
            .passkeys(user, uid)
    }

    fn begin_passkey(&self, user: &str, uid: u32) -> Result<String, PasskeyError> {
        self.passkeys
            .as_ref()
            .ok_or(PasskeyError::Unsupported)?
            .begin(user, uid)
    }

    fn confirm_passkey(
        &self,
        user: &str,
        uid: u32,
        answer: &str,
        label: &str,
    ) -> Result<String, PasskeyError> {
        self.passkeys
            .as_ref()
            .ok_or(PasskeyError::Unsupported)?
            .confirm(user, uid, answer, label)
    }

    fn remove_passkey(&self, user: &str, uid: u32, id: &str) -> Result<bool, PasskeyError> {
        self.passkeys
            .as_ref()
            .ok_or(PasskeyError::Unsupported)?
            .remove(user, uid, id)
    }

    fn label_passkey(
        &self,
        user: &str,
        uid: u32,
        id: &str,
        label: &str,
    ) -> Result<(), PasskeyError> {
        self.passkeys
            .as_ref()
            .ok_or(PasskeyError::Unsupported)?
            .label(user, uid, id, label)
    }

    fn still(&self, user: &str, uid: u32) -> Standing {
        let ask = || {
            self.system.lookup(Lookup {
                by: "id".to_owned(),
                value: uid.to_string(),
                ..Lookup::default()
            })
        };
        // A directory that fails once may answer the next time; only a definite answer ends a session.
        let found = ask().or_else(|_| {
            std::thread::sleep(core::time::Duration::from_millis(200));
            ask()
        });
        match found {
            Ok(Some(person)) if person.name == user => Standing::Present(person.groups),
            Ok(_) => Standing::Gone,
            Err(_) => Standing::Unknown,
        }
    }
}

/// The command that takes a record of `kind` kept under `key` away.
fn removal(kind: &str, key: &str) -> String {
    let program = canoa::brand::PROGRAM;
    match kind {
        "code" => format!("{program} portal factor reset --id {key}"),
        "passkey" => format!("{program} portal passkeys remove {key}"),
        _ => format!("{program} portal certificates remove {key}"),
    }
}
