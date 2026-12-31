//! The host's accounts: which logins exist, where their credentials rest, who holds one, and what a renewal does.
//!
//! canoa.cfg's `[host.accounts]` names an account and holds no credential. The login is one item of a vault of Guácara's ([`Handle`]),
//! in the form every program that shares the vault reads; a session on the account is handed it as an [`AccountGrant`] and the
//! provider places it in the account's `state_dir` through [`Recording`], the spawner the host gives it. Who uses a login and who
//! renews it holds it in the vault ([`hold`]), so a login that is for one at a time is held by one connection across processes and
//! computers. What the harness renews while a connection runs comes back through [`Keeper`]: stored under the hold of who renews, when
//! it is newer than what the vault has. A login somebody else renewed is heard ([`follow`]) and handed to the sessions that run on it.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "files, locks and threads are std's"
)]

pub(crate) mod commands;
mod copies;
#[cfg(test)]
mod edit_tests;
mod follow;
mod gate;
mod hold;
pub(crate) mod lent;
#[cfg(test)]
mod lent_tests;
pub(crate) mod login;
pub(crate) mod login_folders;
mod machine_login;
pub(crate) mod matching;
#[cfg(test)]
mod names_tests;
pub(crate) mod offered;
pub(crate) mod private;
pub(crate) mod providers;
#[cfg(test)]
mod providers_tests;
pub(crate) mod routed;
pub(crate) mod spawner;
pub(crate) mod standards;
#[cfg(test)]
mod tests;
mod watch;

use canoa::brand::CONFIG_FILE;
use canoa::brand::PROGRAM;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak};

use coqui_acp_api::guatiao::library::{Object, ProviderError};
use coqui_acp_api::guatiao::schema::{SchemaRef, inline_refs, validate_value};
use coqui_acp_api::guatiao::{Secret, TryAsRef, Value};
use coqui_acp_api::{
    AccountGrant, AccountKeeper, AccountKindInfo, AccountLoss, AccountRenewal, Credentials,
    HARNESS_LOGIN, ProcessSpawner, TakesRenewed,
};

use crate::config::{AccountConfig, Config, Settings};
use crate::gateways;
use crate::inproc::InProcess;
use crate::secrets::handle::Handle;
use canoa_guacara::hold::HoldPurpose;
use canoa_guacara::{Login, Trouble};
use hold::{Asked, Claim, Left, Place};
use matching::Runs;

pub(crate) use gate::Gated;
use spawner::Recording;
pub(crate) use watch::Watcher;

/// The `_meta` key a client names an account under in `initialize`, and the host reports the account under in its answer.
pub const ACCOUNT_META: &str = "dev.boriken.canoa/account";

/// What the vault keeps of an account: the revision is the vault's own word, and the parts are the credentials by the key the kind's
/// schema gives each.
pub(crate) type Record = Login;

/// The credentials of `record`, as a grant carries them.
fn credentials_of(record: &Record) -> Credentials {
    record
        .parts
        .iter()
        .map(|(key, value)| (key.clone(), value.expose().clone()))
        .collect()
}

/// `credentials` as the parts of a login.
fn parts_of(credentials: &Credentials) -> BTreeMap<String, Secret<String>> {
    credentials
        .iter()
        .map(|(key, value)| (key.clone(), Secret::new(value.clone())))
        .collect()
}

/// Why what the host keeps could not be read or kept. It carries words and never a credential.
#[derive(Debug)]
pub(crate) struct StoreError(pub(crate) String);

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl core::error::Error for StoreError {}

/// What a sign-in says of the login it made, besides its credentials.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Signed<'a> {
    /// The name canoa.cfg gives the account.
    pub(crate) name: &'a str,
    /// The kind of the account.
    pub(crate) kind: &'a str,
    /// Who is signed in, when the sign-in says.
    pub(crate) username: Option<&'a str>,
}

/// Why an account could not be had for a session.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// As many as may use the login at once do; the text says who.
    InUse(String),
    /// The account has no stored credentials.
    NoCredentials,
    /// The store failed; the reason is for the host's log, not for a client.
    Store(String),
    /// The login itself cannot be had: its vault is locked or does not answer, or it ended and was not renewed. The text says which,
    /// for the person.
    Login(String),
    /// The gateway of an account that runs a model on this computer could not be given: the reason is the model's or the
    /// service's, and the person can act on it.
    Gateway(String),
}

impl Refusal {
    /// What a client is told: nothing of a path or of the system's words.
    pub(crate) fn client_reason(&self) -> String {
        match self {
            Self::Gateway(why) | Self::Login(why) => why.clone(),
            Self::Store(why) => {
                tracing::warn!("an account could not be used: {why}");
                "the host's account store could not be used for this account".to_owned()
            }
            other => other.to_string(),
        }
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InUse(holder) => write!(
                f,
                "this account's login is in use by as many as may use it at once: {holder} holds it"
            ),
            Self::NoCredentials => write!(
                f,
                "this account has no credentials: sign in with `{} accounts login`",
                canoa::brand::PROGRAM
            ),
            Self::Store(why) => write!(f, "the account store failed: {why}"),
            Self::Gateway(why) | Self::Login(why) => f.write_str(why),
        }
    }
}

#[derive(Default)]
struct Hold {
    connections: usize,
    /// The connections whose cleanup gives the account back.
    running: Vec<Weak<InProcess>>,
    /// The files providers placed for it, which go once the last connection ends.
    files: Arc<Mutex<BTreeSet<String>>>,
    /// The harnesses that run on it and read their login's file again while they run.
    reads: BTreeSet<String>,
    /// The kind of the account, which says where a harness keeps its login.
    kind: String,
}

#[derive(Default)]
struct State {
    holds: BTreeMap<String, Hold>,
    /// The newest sequence heard from each provider about each account.
    heard: BTreeMap<(String, u64), u64>,
    /// The revision each provider last stored for each account, so its next renewal is known for the next of its chain.
    chains: BTreeMap<(String, u64), String>,
    /// The revision of each login this host read or kept last, and the number it goes by in a grant.
    known: BTreeMap<String, (String, u64)>,
    /// The hold of who renews, of the accounts a command signs in again or removes.
    renewing: BTreeMap<String, hold::Token>,
    /// The entries whose vaults are followed for a login that changes.
    followed: BTreeSet<String>,
    /// The accounts whose sessions run on copies.
    copies: BTreeMap<String, Weak<copies::Copies>>,
}

/// Opens the handle on an entry of `[secrets.providers]`.
type Vaults = Box<dyn Fn(&str) -> Handle + Send + Sync>;

/// The host's accounts: the vaults their logins rest in, the directory their state lives in and who holds what.
pub(crate) struct Accounts {
    own: Weak<Self>,
    dir: PathBuf,
    vaults: Vaults,
    /// The entry that keeps what names no vault of its own.
    entry: String,
    /// Where the accounts of canoa.cfg that name a vault or an item have their login, by the account's id.
    kept: Mutex<BTreeMap<String, Place>>,
    state: Mutex<State>,
    sources: AtomicU64,
    /// Held across reading a record and writing it back, so two renewals do not each replace the other.
    writing: Mutex<()>,
    /// Why the credentials rest in a sealed file, when they do.
    note: Option<String>,
    /// The gateways of accounts that run a model on this computer, which sessions hold.
    gateways: gateways::Gateways,
}

/// The note that the sealed file is in use: what it protects against and what it does not.
fn file_note(why: &str, dir: &Path) -> String {
    format!(
        "non-default: {why}: the credentials rest in a file sealed to a key in the same directory, which protects against a copied file and not against anyone who can read {}",
        dir.display()
    )
}

/// Who keeps what this host keeps for other kinds (the accounts' logins, the session services' passwords and the secret values of
/// Settings' sections): the entry `[secrets] accounts` names, or for `auto` the operating system's store when it answers (`probe` asks)
/// and the sealed file when there is none. Gives the vault that asks it, the entry's name and, for the sealed file, why it is in use.
///
/// # Errors
///
/// `[secrets]` cannot be read.
pub(crate) fn keeping(
    config: &Config,
    home: &Path,
    probe: &dyn Fn() -> Result<(), String>,
) -> Result<(Arc<crate::secrets::vault::Vault>, String, Option<String>), StoreError> {
    use crate::secrets::settings::{AUTO, FILE, SYSTEM, Settings as SecretSettings};

    let files = home.join("secrets");
    let settings = SecretSettings::read(config.secrets.as_ref()).map_err(StoreError)?;
    let (entry, note) = if settings.accounts == AUTO {
        match probe() {
            Ok(()) => (SYSTEM.to_owned(), None),
            Err(why) => (
                FILE.to_owned(),
                Some(file_note(
                    &format!("[secrets] accounts is auto and {why}"),
                    &files,
                )),
            ),
        }
    } else if settings.accounts == FILE {
        (
            FILE.to_owned(),
            Some(file_note(
                "[secrets] accounts is file, default auto",
                &files,
            )),
        )
    } else {
        (settings.accounts.clone(), None)
    };
    let provider = settings
        .entries
        .get(&entry)
        .map(|each| each.provider.as_str());
    if provider == Some(SYSTEM)
        && settings.accounts != AUTO
        && let Err(why) = probe()
    {
        return Err(StoreError(format!(
            "[secrets] accounts is {entry:?}, which keeps in the operating system's credential store, and this host has none to use: {why}. Set [secrets] accounts to \"auto\" (the credential store when there is one, a sealed file when there is not) or \"file\""
        )));
    }
    let catalog = catalog_of(&settings, config, home);
    let vault = crate::secrets::vault::Vault::standalone(catalog, config.secrets.clone(), home);
    Ok((vault, entry, note))
}

/// The providers the entries of `settings` need: those the host carries when that is all of them, so that no library is loaded.
fn catalog_of(
    settings: &crate::secrets::settings::Settings,
    config: &Config,
    home: &Path,
) -> crate::secrets::catalog::Catalog {
    use crate::secrets::catalog::Catalog;

    let carried = Catalog::built_in();
    let is_carried =
        |each: &crate::secrets::settings::Entry| carried.info(&each.provider).is_some();
    if settings.entries.values().all(is_carried) {
        carried
    } else {
        Catalog::of(config, Some(home))
    }
}

/// The entries of `[secrets.providers]` that can keep an account's login, by name. The operating system's store is among them only
/// where it answers.
pub(crate) fn vaults(config: &Config, home: &Path) -> Vec<String> {
    use crate::secrets::settings::{SYSTEM, Settings as SecretSettings};

    let Ok(settings) = SecretSettings::read(config.secrets.as_ref()) else {
        return Vec::new();
    };
    let catalog = catalog_of(&settings, config, home);
    let keeps = |provider: &str| {
        catalog.keeps_logins(provider)
            && (provider != SYSTEM || crate::secrets::rests::system_store().is_ok())
    };
    let entries = settings.entries.into_iter();
    entries
        .filter(|(_, entry)| keeps(&entry.provider))
        .map(|(name, _)| name)
        .collect()
}

impl fmt::Debug for Accounts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Accounts")
            .field("dir", &self.dir)
            .field("entry", &self.entry)
            .finish_non_exhaustive()
    }
}

/// The name an account's directory has: a digest of its id, since an id may hold characters a path cannot.
pub(crate) fn directory_name(id: &str) -> String {
    crate::secrets::rests::tag(id)[..24].to_owned()
}

/// A directory for one sign-in. It is private to the owner, holds a lock for as long as the sign-in lives so that no other
/// process sweeps it, and goes when this does.
pub(crate) struct LoginDir {
    path: PathBuf,
    lock: Option<fs::File>,
}

impl LoginDir {
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for LoginDir {
    fn drop(&mut self) {
        drop(self.lock.take());
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn io_error(path: &Path, error: &std::io::Error) -> StoreError {
    StoreError(format!("{}: {error}", path.display()))
}

impl Accounts {
    /// The accounts under `home` (the directory `accounts/` of it), their logins kept by the vault `[secrets] accounts` names: the
    /// operating system's store when it answers and a sealed file when there is none (`auto`, the default), or the entry the person
    /// chose. An account may name another vault. The sealed file is not the operating system's store, and the host logs it as a
    /// `non-default:` setting.
    ///
    /// # Errors
    ///
    /// The directory could not be made private to this user, or `[secrets]` cannot be read.
    pub(crate) fn open(config: &Config, home: &Path) -> Result<Arc<Self>, StoreError> {
        Self::open_probing(config, home, &crate::secrets::rests::system_store)
    }

    /// As [`Accounts::open`], asking `probe` whether the operating system's store answers for `auto`.
    pub(crate) fn open_probing(
        config: &Config,
        home: &Path,
        probe: &dyn Fn() -> Result<(), String>,
    ) -> Result<Arc<Self>, StoreError> {
        let (vault, entry, note) = keeping(config, home, probe)?;
        if let Some(note) = &note {
            tracing::info!("{note}");
        }
        let vaults = Box::new(move |entry: &str| Handle::new(Arc::clone(&vault), entry));
        let accounts = Self::with_note(home.join("accounts"), vaults, entry, note)?;
        for account in config.accounts.values() {
            accounts.place_of(account);
        }
        // Once it is known where each login is.
        accounts.sweep();
        Ok(accounts)
    }

    /// Why the logins rest in a file, when that is not what the person asked for by default; `None` for the operating system's
    /// store.
    pub(crate) fn note(&self) -> Option<&str> {
        self.note.as_deref()
    }

    /// The accounts in the directory `dir`, their logins in a sealed file in it, whatever this computer's store is.
    #[cfg(test)]
    pub(crate) fn in_files(dir: &Path) -> Arc<Self> {
        Self::in_file_of(dir.to_owned(), dir)
    }

    /// As [`Self::in_files`], with the sealed file in the home `home`: another computer, when two of them name one home.
    #[cfg(test)]
    pub(crate) fn in_file_of(dir: PathBuf, home: &Path) -> Arc<Self> {
        let vault = crate::secrets::vault::Vault::standalone_in(
            crate::secrets::catalog::Catalog::built_in(),
            None,
            home,
            false,
        );
        Self::in_vault(dir, vault, crate::secrets::settings::FILE)
    }

    /// The accounts in the directory `dir`, their logins in the entry `entry` of `vault`.
    #[cfg(test)]
    pub(crate) fn in_vault(
        dir: PathBuf,
        vault: Arc<crate::secrets::vault::Vault>,
        entry: &str,
    ) -> Arc<Self> {
        let vaults = Box::new(move |entry: &str| Handle::new(Arc::clone(&vault), entry));
        let accounts = Self::with_note(dir, vaults, entry.to_owned(), None).expect("opens");
        accounts.sweep();
        accounts
    }

    /// The use of the login of `config` as one connection of a kind that rotates has it.
    #[cfg(test)]
    pub(crate) fn lease_alone(
        &self,
        config: &AccountConfig,
        holder: &str,
    ) -> Result<Lease, Refusal> {
        self.lease(config, Way::Alone, holder)
    }

    fn with_note(
        dir: PathBuf,
        vaults: Vaults,
        entry: String,
        note: Option<String>,
    ) -> Result<Arc<Self>, StoreError> {
        private::create_root(&dir).map_err(|error| io_error(&dir, &error))?;
        let gateways = gateways::Gateways::in_home(dir.parent());
        Ok(Arc::new_cyclic(|own| Self {
            own: own.clone(),
            dir,
            vaults,
            entry,
            kept: Mutex::new(BTreeMap::new()),
            state: Mutex::new(State::default()),
            sources: AtomicU64::new(1),
            writing: Mutex::new(()),
            note,
            gateways,
        }))
    }

    /// Whether a session here runs on the account `id`, which keeps its login's file and what renews it.
    pub(crate) fn in_a_session(&self, id: &str) -> bool {
        self.state().holds.get(id).is_some_and(|hold| {
            hold.running
                .iter()
                .any(|connection| connection.strong_count() > 0)
        })
    }

    /// Where the login of `account` is, as canoa.cfg says now. While a session here runs on it, it stays where that session has it:
    /// what the session renews belongs there, and nowhere else.
    fn place_of(&self, account: &AccountConfig) -> Place {
        if self.state().holds.contains_key(&account.id) {
            return self.place(&account.id);
        }
        let keeping = &account.keeping;
        let place = Place {
            vault: (self.vaults)(keeping.vault.as_deref().unwrap_or(&self.entry)),
            item: keeping.item.clone().unwrap_or_else(|| account.id.clone()),
        };
        let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        kept.insert(account.id.clone(), place.clone());
        place
    }

    /// Has each account's login looked for where `config` keeps it; one a session runs on stays where that session has it.
    pub(crate) fn placed_by(&self, config: &Config) {
        for account in config.accounts.values() {
            self.place_of(account);
        }
    }

    /// Where the login of the account `id` is, as was last heard.
    fn place(&self, id: &str) -> Place {
        let kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        kept.get(id).cloned().unwrap_or_else(|| Place {
            vault: (self.vaults)(&self.entry),
            item: id.to_owned(),
        })
    }

    /// Has the gateways read their own tables from the configuration `store` holds.
    pub(crate) fn config_from(
        &self,
        store: alloc::sync::Arc<dyn canoa::config_store::ConfigStore>,
    ) {
        self.gateways.table_from(store);
    }

    /// Names the program that starts the host's own helper command, which a gateway runs part of itself in.
    pub(crate) fn helper_program(&self, program: crate::cli::Program) {
        self.gateways.helper(program);
    }

    /// The gateways of the accounts that run a model on this computer.
    #[cfg(test)]
    pub(crate) fn gateways(&self) -> &gateways::Gateways {
        &self.gateways
    }

    /// A number for a provider instance, so its sequences are not taken for another's.
    pub(crate) fn source(&self) -> u64 {
        self.sources.fetch_add(1, Ordering::Relaxed)
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The directory of account `id`'s own: its `state`, its lease and the note of what was placed in it.
    pub(crate) fn account_dir(&self, id: &str) -> PathBuf {
        self.dir.join(directory_name(id))
    }

    /// Where the harness of account `id` runs.
    pub(crate) fn state_dir(&self, id: &str) -> PathBuf {
        self.account_dir(id).join("state")
    }

    /// A directory for one sign-in, after sweeping those a crash left.
    pub(crate) fn login_dir(&self) -> Result<LoginDir, StoreError> {
        self.sweep_logins();
        let name = coqui_access_kit::secret::identifier().map_err(StoreError)?;
        let path = self.dir.join("login").join(name);
        private::create_dir(&path).map_err(|error| io_error(&path, &error))?;
        let lock =
            private::lease_file(&path.join(".lock")).map_err(|error| io_error(&path, &error))?;
        lock.try_lock()
            .map_err(|_| StoreError("a sign-in directory is already taken".into()))?;
        Ok(LoginDir {
            path,
            lock: Some(lock),
        })
    }

    /// Removes the sign-in directories that no sign-in holds any more.
    pub(crate) fn sweep_logins(&self) {
        let Ok(entries) = fs::read_dir(self.dir.join("login")) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let free = match fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(path.join(".lock"))
            {
                Ok(lock) => lock.try_lock().is_ok(),
                Err(_) => true,
            };
            if free && let Err(error) = fs::remove_dir_all(&path) {
                tracing::warn!("a sign-in directory a crash left could not be removed: {error}");
            }
        }
    }

    /// Removes what a crash left: sign-in directories, and the credential files a connection placed for an account that
    /// nothing holds now.
    fn sweep(&self) {
        self.sweep_logins();
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return;
        };
        for entry in entries.flatten() {
            let own = entry.path();
            let Ok(lease) = fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(own.join("lease"))
            else {
                continue;
            };
            if lease.try_lock().is_err() {
                continue;
            }
            for own in [own.clone(), own.join("copies"), own.join("renewal")] {
                let note = own.join("placed");
                if note.is_file() {
                    spawner::remove_placed(&own, &note);
                }
            }
            drop(lease);
        }
    }

    /// The login of the account `id`, as its vault has it now.
    pub(crate) fn load(&self, id: &str) -> Result<Option<Record>, StoreError> {
        self.read(id).map_err(|why| StoreError(why.to_string()))
    }

    fn read(&self, id: &str) -> Result<Option<Record>, Trouble> {
        let place = self.place(id);
        place.vault.read(&place.item)
    }

    /// Keeps `record` as the login of the account `id`, in place of the state its revision names, or as a new one when that is empty.
    pub(crate) fn save(&self, id: &str, record: &Record) -> Result<(), StoreError> {
        let hold = self.renewing_hold(id);
        self.keep(id, record, hold.as_ref())
            .map(drop)
            .map_err(|why| StoreError(why.to_string()))
    }

    /// The hold of the command that signs `id` in again or removes it, when there is one here.
    fn renewing_hold(&self, id: &str) -> Option<Secret<String>> {
        let token = self.state().renewing.get(id).cloned();
        token.and_then(|token| token.hold())
    }

    /// As [`Self::save`], naming the hold `hold` of who renews. Answers the new revision.
    fn keep(
        &self,
        id: &str,
        record: &Record,
        hold: Option<&Secret<String>>,
    ) -> Result<String, Trouble> {
        let place = self.place(id);
        let kept = place.vault.keep(&place.item, record, hold);
        if let Ok(revision) = &kept {
            self.number_of(id, revision);
        }
        crate::setup::changed();
        kept
    }

    /// The number the revision `revision` of the login of `id` goes by in a grant: itself when it counts, else one more than the last.
    pub(crate) fn number_of(&self, id: &str, revision: &str) -> u64 {
        let mut state = self.state();
        let before = state.known.get(id);
        let number = match (revision.parse(), before) {
            (Ok(number), _) => number,
            (Err(_), Some((known, number))) if known == revision => *number,
            (Err(_), before) => before.map_or(1, |(_, number)| number + 1),
        };
        state
            .known
            .insert(id.to_owned(), (revision.to_owned(), number));
        number
    }

    /// Forgets the login of `id`.
    pub(crate) fn forget_credentials(&self, id: &str) -> Result<(), StoreError> {
        let place = self.place(id);
        let hold = self.renewing_hold(id);
        let forgot = place.vault.forget(&place.item, hold.as_ref());
        crate::setup::changed();
        crate::options::forget_listed(None, id);
        forgot.map_err(|why| StoreError(why.to_string()))
    }

    /// Forgets the state directory of `id`, once the credentials are gone and nothing holds it.
    pub(crate) fn forget_directory(&self, id: &str) -> Result<(), StoreError> {
        let dir = self.account_dir(id);
        if dir.exists() {
            fs::remove_dir_all(&dir).map_err(|error| io_error(&dir, &error))?;
        }
        Ok(())
    }

    /// Whether as many use the login of `id` as may at once, so that a session on it would be refused.
    pub(crate) fn held(&self, id: &str) -> bool {
        let place = self.place(id);
        if place.vault.can_hold() {
            return hold::see(&place).is_ok_and(|answer| {
                let users = u64::try_from(hold::users(&answer).len()).unwrap_or(u64::MAX);
                answer.uses_at_once.is_some_and(|most| users >= most)
            });
        }
        let Ok(file) = fs::File::open(self.account_dir(id).join("lease")) else {
            return false;
        };
        matches!(file.try_lock_shared(), Err(fs::TryLockError::WouldBlock))
    }

    /// Who holds the login of `id`: each one's id, name and what it holds it for, none for a vault that does not keep that.
    pub(crate) fn holders(&self, id: &str) -> Result<Vec<Holding>, StoreError> {
        let place = self.place(id);
        if !place.vault.can_hold() {
            return Ok(Vec::new());
        }
        let answer = hold::see(&place).map_err(|why| StoreError(why.to_string()))?;
        Ok(answer
            .holders
            .into_iter()
            .map(|holder| Holding {
                id: holder.id,
                name: holder.name,
                renews: holder.purpose == HoldPurpose::Renew,
                ends_in: holder.ends_in,
            })
            .collect())
    }

    /// Ends the hold `holder` of the login of `id`, whoever has it.
    pub(crate) fn free(&self, id: &str, holder: &str) -> Result<(), StoreError> {
        hold::free(&self.place(id), holder).map_err(|why| StoreError(why.to_string()))
    }

    /// Waits for the connections on `id` that are ending to give it back. The state lock must stay free for a connection's final save
    /// and release. True when there was one.
    fn settle(&self, id: &str) -> bool {
        let running = self
            .state()
            .holds
            .get(id)
            .map(|hold| hold.running.clone())
            .unwrap_or_default();
        let ending: Vec<Arc<InProcess>> = running
            .iter()
            .filter_map(Weak::upgrade)
            .filter(|connection| connection.is_ending())
            .collect();
        for connection in &ending {
            connection.wait();
        }
        !ending.is_empty()
    }

    /// Replaces what the vault has for `id` with credentials a sign-in produced: the copy is current, and the account is no longer in
    /// need of one.
    pub(crate) fn keep_signed_in(
        &self,
        id: &str,
        signed: Signed<'_>,
        credentials: &Credentials,
        expires_at: Option<String>,
    ) -> Result<(), StoreError> {
        let _writing = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        let mut record = self.load(id)?.unwrap_or_default();
        record.expires_at = expires_at;
        record.needs_sign_in = false;
        record.parts = parts_of(credentials);
        record.kind = Some(signed.kind.to_owned());
        record.title = Some(format!("{} ({})", signed.name, canoa::brand::NAME));
        if let Some(username) = signed.username {
            record.username = Some(username.to_owned());
        }
        let saved = self.save(id, &record);
        crate::options::forget_listed(None, id);
        saved
    }

    /// As [`Self::keep_signed_in`], for a test that says nothing else of the login.
    #[cfg(test)]
    pub(crate) fn store_login(
        &self,
        id: &str,
        credentials: &Credentials,
        expires_at: Option<String>,
    ) -> Result<(), StoreError> {
        let signed = Signed {
            name: id,
            kind: "a-kind",
            username: None,
        };
        self.keep_signed_in(id, signed, credentials, expires_at)
    }

    /// The grant of the account `config`, of the kind `info`, for a call that only reads with its credential and starts
    /// nothing: it takes no lease, so it answers while a connection holds a rotating account (that connection keeps the
    /// stored copy current).
    ///
    /// # Errors
    ///
    /// The account has no credentials, or the store or its directory failed.
    pub(crate) fn read_grant(
        &self,
        config: &AccountConfig,
        info: &AccountKindInfo,
    ) -> Result<AccountGrant, Refusal> {
        let id = &config.id;
        let mut grant = AccountGrant::new(id.clone(), config.kind.clone())
            .settings(settings_value(config.settings.as_ref()));
        if config.kind == HARNESS_LOGIN {
            return Ok(grant);
        }
        self.place_of(config);
        let record = self.login_of(id)?;
        grant = grant
            .credentials(credentials_of(&record))
            .revision(self.number_of(id, &record.revision));
        if info.state_dir {
            let dir = self.state_dir(id);
            private::create_dir(&dir)
                .map_err(|error| Refusal::Store(format!("{}: {error}", dir.display())))?;
            grant = grant.state_dir(dir.to_string_lossy().into_owned());
        }
        Ok(grant)
    }

    /// The login of `id` for a call that needs it, or why there is none.
    fn login_of(&self, id: &str) -> Result<Record, Refusal> {
        self.read(id)
            .map_err(|why| self.refusal(id, &why))?
            .ok_or(Refusal::NoCredentials)
    }

    /// What a person is told of a vault that did not answer for `id`: which it is, and why.
    fn refusal(&self, id: &str, why: &Trouble) -> Refusal {
        match why {
            Trouble::Locked(_) | Trouble::Unreachable(_) => Refusal::Login(format!(
                "the vault {} keeps the login of this account: {why}",
                self.place(id).vault.entry()
            )),
            Trouble::Failed(_) => {
                Refusal::Store(format!("the vault {}: {why}", self.place(id).vault.entry()))
            }
            _ => Refusal::Store(why.to_string()),
        }
    }

    /// The grant [`Self::begin`] would give for the account `config` names, with no credential and nothing made: the
    /// settings, the standards it provides and the directory its harness would run in. For the host to tell a profile's
    /// layers what an account sets before a session starts.
    pub(crate) fn preview(
        &self,
        config: &AccountConfig,
        info: &AccountKindInfo,
        runs: Runs<'_>,
    ) -> AccountGrant {
        let id = config.id.clone();
        let applied = applied_as(config, info, runs);
        let mut grant = AccountGrant::new(id.clone(), config.kind.clone())
            .settings(standards::for_harness(
                info,
                config.settings.as_ref(),
                &applied,
                runs.borrowed(config),
            ))
            .provides(info.provides.iter().cloned());
        if config.kind != HARNESS_LOGIN && (info.state_dir || runs.directory(config, info)) {
            grant = grant.state_dir(self.state_dir(&id).to_string_lossy().into_owned());
        }
        grant
    }

    /// The account `name` of `config`, of the kind `info`, for one connection of `holder` to the harness `runs`, which may not
    /// be the one that made the account: the grant says which standards it provides, and `runs` applies it by one it accepts.
    pub(crate) fn begin(
        self: &Arc<Self>,
        name: &str,
        config: &AccountConfig,
        info: &AccountKindInfo,
        runs: Runs<'_>,
        holder: &str,
    ) -> Result<Held, Refusal> {
        let id = config.id.clone();
        let applied = applied_as(config, info, runs);
        let borrowed = runs.borrowed(config);
        let for_harness =
            standards::for_harness(info, config.settings.as_ref(), &applied, borrowed);
        let mut grant = AccountGrant::new(id.clone(), config.kind.clone())
            .settings(standards::for_maker(info, config.settings.as_ref()))
            .provides(info.provides.iter().cloned());
        if config.kind == HARNESS_LOGIN {
            let mut held = Held::new(self, (name, config), grant, None, Arc::default(), false);
            held.owner = config.owner.clone().unwrap_or_default();
            return Ok(held);
        }
        let gateway = self.gateways.serves(&config.kind);
        if !gateway && let Some(held) = self.begin_copy(name, config, info, runs, holder, &grant)? {
            return Ok(held);
        }
        // Every connection on the account holds its login, so that a command which signs in again or removes the account waits for
        // them all, and one that is for one at a time is refused to the next.
        let way = if info.rotates {
            Way::Alone
        } else {
            Way::Shared
        };
        let lease = self.lease(config, way, holder)?;
        let alone = info.rotates && lease.most == Some(1);
        let files = self.join(&id, info, runs.harness);
        let give_back = |grant: AccountGrant, lease: Lease, files| {
            drop(Held::new(
                self,
                (name, config),
                grant,
                Some(lease),
                files,
                alone,
            ));
        };
        let record = match self.login_of(&id) {
            Ok(record) => record,
            Err(refusal) => {
                give_back(grant, lease, files);
                return Err(refusal);
            }
        };
        grant = grant
            .credentials(credentials_of(&record))
            .revision(self.number_of(&id, &record.revision));
        if info.state_dir || runs.directory(config, info) {
            let dir = self.state_dir(&id);
            match private::create_dir(&dir) {
                Ok(()) => grant = grant.state_dir(dir.to_string_lossy().into_owned()),
                Err(error) => {
                    give_back(grant, lease, files);
                    return Err(Refusal::Store(format!("{}: {error}", dir.display())));
                }
            }
        }
        let mut session = None;
        if gateway {
            match gateways::grant(&self.gateways, runs.harness, &grant) {
                Ok((mapped, ticket)) => {
                    grant = mapped;
                    session = Some(ticket);
                }
                Err(why) => {
                    give_back(grant, lease, files);
                    return Err(Refusal::Gateway(why));
                }
            }
        }
        let keys = standards::keys_for(&info.provides, borrowed, grant.credentials.expose());
        let mut held = Held::new(self, (name, config), grant, Some(lease), files, alone);
        held.session = session;
        held.keys = keys;
        held.credential = applied.credential;
        if standards::names_per_standard(info) || (borrowed && standards::picks_by_value(info)) {
            held.harness_settings = Some(for_harness);
        }
        if gateway {
            held.kind.clone_from(&config.kind);
        }
        self.follow(&id);
        Ok(held)
    }

    /// Counts one more connection on `id`, run by `harness`. The files its provider places are the account's.
    fn join(
        &self,
        id: &str,
        info: &AccountKindInfo,
        harness: &str,
    ) -> Arc<Mutex<BTreeSet<String>>> {
        let mut state = self.state();
        let hold = state.holds.entry(id.to_owned()).or_default();
        hold.connections += 1;
        hold.kind.clone_from(&info.id);
        if info.takes_renewed == Some(TakesRenewed::ReadsFile) {
            hold.reads.insert(harness.to_owned());
        }
        Arc::clone(&hold.files)
    }

    /// The lock on an account's lease file, `alone` or shared. A look that `held` is taking can hold it for an instant, so a refusal is
    /// only believed after a few tries.
    fn lock_file(file: &fs::File, alone: bool) -> Result<(), Refusal> {
        for attempt in 0..LEASE_TRIES {
            let locked = if alone {
                file.try_lock()
            } else {
                file.try_lock_shared()
            };
            match locked {
                Ok(()) => return Ok(()),
                Err(fs::TryLockError::WouldBlock) if attempt + 1 < LEASE_TRIES => {
                    std::thread::sleep(LEASE_WAIT);
                }
                Err(fs::TryLockError::WouldBlock) => break,
                Err(fs::TryLockError::Error(error)) => {
                    return Err(Refusal::Store(error.to_string()));
                }
            }
        }
        Err(Refusal::InUse("another connection or command".to_owned()))
    }

    fn lease_file(&self, id: &str) -> Result<(PathBuf, fs::File), Refusal> {
        let dir = self.account_dir(id);
        private::create_dir(&dir)
            .map_err(|error| Refusal::Store(format!("{}: {error}", dir.display())))?;
        let file = private::lease_file(&dir.join("lease"))
            .map_err(|error| Refusal::Store(error.to_string()))?;
        Ok((dir, file))
    }

    /// The use of the login of `config` for one connection of `holder`. The vault says how many may use it at once; one that keeps no
    /// holds leaves that to the lease file, which this computer's programs share.
    fn lease(&self, config: &AccountConfig, way: Way, holder: &str) -> Result<Lease, Refusal> {
        let id = &config.id;
        let place = self.place_of(config);
        let (dir, file) = self.lease_file(id)?;
        let chosen = config.keeping.uses_at_once;
        if !place.vault.can_hold() {
            let alone = chosen.map_or(way == Way::Alone, |most| most == 1);
            if Self::lock_file(&file, alone).is_err() {
                self.settle(id);
                Self::lock_file(&file, alone)?;
            }
            return Ok(Lease::of(self, id, file, alone.then_some(1)));
        }
        Self::lock_file(&file, false)?;
        let name = hold::named(holder);
        let mut tries = 0;
        loop {
            let asked = hold::take(&place, HoldPurpose::Use, &name, core::time::Duration::ZERO)
                .map_err(|why| self.refusal(id, &why))?;
            match asked {
                Asked::Missing => return Err(Refusal::NoCredentials),
                Asked::Taken(claim, answer) => {
                    let most = match (chosen, answer.uses_at_once, way) {
                        (Some(chosen), ..) => Some(chosen),
                        (None, None, Way::Alone) => Some(1),
                        // What said one at a time was of sessions that had the login itself.
                        (None, Some(_), Way::Copy) => None,
                        (None, said, _) => said,
                    };
                    let others = but_mine(&hold::users(&answer), &name, 1);
                    let count = u64::try_from(others.len()).unwrap_or(u64::MAX);
                    if most.is_some_and(|most| count >= most) {
                        drop(claim);
                        return Err(Refusal::InUse(hold::names(&others)));
                    }
                    if most != answer.uses_at_once {
                        self.set_uses(id, most);
                    }
                    Left(&dir).note(&name, &answer);
                    let mut lease = Lease::of(self, id, file, most);
                    lease.claims.push(claim);
                    return Ok(lease);
                }
                Asked::Busy(answer) => {
                    tries += 1;
                    if tries > 3 {
                        return Err(Refusal::InUse(hold::names(&hold::users(&answer))));
                    }
                    let more =
                        chosen.filter(|most| answer.uses_at_once.is_some_and(|was| was < *most));
                    if let Some(most) = more {
                        self.set_uses(id, Some(most));
                    } else if !self.settle(id) && !Self::end_left(&place, &dir, &file) {
                        return Err(Refusal::InUse(hold::names(&hold::users(&answer))));
                    }
                }
            }
        }
    }

    /// Ends the holds that killed programs of this home left, when no other has the lease file `file`, which this one shares. True when
    /// there was any.
    fn end_left(place: &Place, dir: &Path, file: &fs::File) -> bool {
        let _ = file.unlock();
        let ended = file.try_lock().is_ok() && Left(dir).end(place);
        let _ = file.unlock();
        ended && Self::lock_file(file, false).is_ok()
    }

    /// Writes on the login of `id` how many may use it at once; none leaves it to any number.
    fn set_uses(&self, id: &str, most: Option<u64>) {
        let _writing = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        for _ in 0..3 {
            let Ok(Some(mut record)) = self.read(id) else {
                return;
            };
            if record.uses_at_once == most {
                return;
            }
            record.uses_at_once = most;
            match self.keep(id, &record, None) {
                Ok(_) => return,
                Err(Trouble::Conflict) => {}
                Err(why) => {
                    tracing::warn!("how many may use account {id} at once was not kept: {why}");
                    return;
                }
            }
        }
    }

    /// The account `id` for a command that signs in again or removes it, refused while anybody uses it: nobody else begins or renews
    /// until it is given back.
    pub(crate) fn exclusive(self: &Arc<Self>, id: &str) -> Result<Lease, Refusal> {
        let place = self.place(id);
        let (dir, file) = self.lease_file(id)?;
        let can_hold = place.vault.can_hold();
        if Self::lock_file(&file, true).is_err() {
            self.settle(id);
            Self::lock_file(&file, true).map_err(|refusal| match hold::see(&place) {
                Ok(answer) if can_hold => Refusal::InUse(hold::names(&hold::users(&answer))),
                _ => refusal,
            })?;
        }
        let mut lease = Lease::of(self, id, file, Some(1));
        if !can_hold {
            return Ok(lease);
        }
        Left(&dir).end(&place);
        let name = hold::named("a command that signs in again or removes the account");
        for purpose in [HoldPurpose::Use, HoldPurpose::Renew] {
            let asked = hold::take(&place, purpose.clone(), &name, core::time::Duration::ZERO)
                .map_err(|why| self.refusal(id, &why))?;
            match asked {
                // There is no login to hold: a sign-in makes it.
                Asked::Missing => return Ok(lease),
                Asked::Busy(answer) => return Err(Refusal::InUse(hold::names(&answer.holders))),
                Asked::Taken(claim, answer) => {
                    let others = but_mine(&answer.holders, &name, lease.claims.len() + 1);
                    if !others.is_empty() {
                        return Err(Refusal::InUse(hold::names(&others)));
                    }
                    if purpose == HoldPurpose::Renew {
                        let mut state = self.state();
                        state.renewing.insert(id.to_owned(), claim.token());
                        drop(state);
                        lease.renews = true;
                    }
                    lease.claims.push(claim);
                }
            }
        }
        Ok(lease)
    }

    /// What a provider reported about the renewal of `id`: stored when it is the next of its chain or newer than the stored
    /// copy, and never when it is empty or lacks what the stored login has.
    pub(crate) fn renewed(&self, source: u64, id: &str, renewal: &AccountRenewal) {
        if self.already_heard(source, id, renewal.sequence) {
            return;
        }
        let credentials = renewal.credentials.expose();
        if credentials.is_empty()
            || credentials
                .iter()
                .any(|(key, value)| key.is_empty() || value.is_empty())
        {
            tracing::warn!(
                "a renewal of account {id} was ignored: it holds no credential or an empty one"
            );
            return;
        }
        if let Err(why) = self.store_renewed(source, id, credentials, renewal) {
            tracing::warn!("account {id} renewed but could not be stored: {why}");
        }
    }

    /// Stores `credentials`, which `renewal` says of itself, under the hold of who renews. A login the vault has that is newer is handed
    /// to the sessions here instead.
    fn store_renewed(
        &self,
        source: u64,
        id: &str,
        credentials: &Credentials,
        renewal: &AccountRenewal,
    ) -> Result<(), Trouble> {
        let place = self.place(id);
        let _claim = self.renewing(&place, "a session that renewed it")?;
        let hold = _claim.as_ref().and_then(Claim::hold);
        for _ in 0..3 {
            let _writing = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
            let Some(mut record) = self.read(id)? else {
                tracing::info!("a renewal for an account this host does not hold was ignored");
                return Ok(());
            };
            match self.takes(source, id, &record, credentials, renewal) {
                Takes::Yes => {}
                Takes::Same => return Ok(()),
                Takes::Not => {
                    self.number_of(id, &record.revision);
                    self.hand_on(id, &record);
                    return Ok(());
                }
                Takes::Lacks => return Ok(()),
            }
            record.parts = parts_of(credentials);
            record.expires_at.clone_from(&renewal.expires_at);
            record.needs_sign_in = false;
            match self.keep(id, &record, hold.as_ref()) {
                Ok(revision) => {
                    tracing::info!("account {id} renewed: now revision {revision}");
                    let mut state = self.state();
                    state.chains.insert((id.to_owned(), source), revision);
                    return Ok(());
                }
                // Somebody changed it between the read and the write: what the vault has now is looked at.
                Err(Trouble::Conflict) => {}
                Err(why) => return Err(why),
            }
        }
        Err(Trouble::Conflict)
    }

    /// The hold of who renews the login at `place`, after whoever has it now; none for a vault that keeps no holds.
    fn renewing(&self, place: &Place, who: &str) -> Result<Option<Claim>, Trouble> {
        if !place.vault.can_hold() {
            return Ok(None);
        }
        let name = hold::named(who);
        match hold::take(place, HoldPurpose::Renew, &name, hold::RENEW_WAIT)? {
            Asked::Taken(claim, _) => Ok(Some(claim)),
            Asked::Missing => Ok(None),
            Asked::Busy(answer) => Err(Trouble::Waiting(answer.why.unwrap_or_default())),
        }
    }

    /// Whether what a provider renewed takes the place of `record`.
    fn takes(
        &self,
        source: u64,
        id: &str,
        record: &Record,
        credentials: &Credentials,
        renewal: &AccountRenewal,
    ) -> Takes {
        let lacks = |key: &&String| credentials.get(key).is_none();
        if let Some(missing) = record.parts.keys().find(lacks) {
            tracing::warn!(
                "a renewal of account {id} was ignored: it lacks {missing}, which the stored login has"
            );
            return Takes::Lacks;
        }
        let stored = record.parts.iter();
        if stored
            .map(|(key, value)| (key, value.expose()))
            .eq(credentials.iter())
        {
            return Takes::Same;
        }
        // A provider's hold names the revision it began from in each renewal of the hold and counts them: the next of a chain is the
        // one that follows what this source stored last, whatever revision it names.
        let chained = self.state().chains.get(&(id.to_owned(), source)) == Some(&record.revision);
        // A report that goes back in time is an older copy coming back, which is no successor whoever sends it.
        let goes_back = matches!(
            (instant(record.expires_at.as_deref()), instant(renewal.expires_at.as_deref())),
            (Some(stored), Some(new)) if new < stored
        );
        let newer = !goes_back
            && (chained
                || is_newer(
                    record.expires_at.as_deref(),
                    self.number_of(id, &record.revision),
                    renewal.expires_at.as_deref(),
                    renewal.from_revision,
                ));
        if newer {
            return Takes::Yes;
        }
        tracing::info!(
            "a renewal of account {id} was ignored: it is not newer than revision {}",
            record.revision
        );
        Takes::Not
    }

    /// Hands `record`, which somebody else put in the vault, to the sessions on `id` that read their login's file again. One that does
    /// not has it at its next start.
    fn hand_on(&self, id: &str, record: &Record) {
        let copies = self.state().copies.get(id).and_then(Weak::upgrade);
        match copies {
            Some(copies) => {
                if let Err(why) = copies.adopt(record) {
                    tracing::warn!("a new login of account {id} gave no copy: {why}");
                }
            }
            None => self.hand_to(id, &self.state_dir(id), &credentials_of(record)),
        }
    }

    /// Writes `credentials` in `dir` for the harnesses that run on `id` there and read their login's file again.
    fn hand_to(&self, id: &str, dir: &Path, credentials: &Credentials) {
        let (kind, reads, files) = {
            let state = self.state();
            let Some(hold) = state.holds.get(id) else {
                return;
            };
            (
                hold.kind.clone(),
                hold.reads.clone(),
                Arc::clone(&hold.files),
            )
        };
        for harness in reads {
            place_login(dir, &harness, &kind, credentials, &files);
        }
    }

    /// Follows the vault of `id`, on which a session runs, for a login somebody else changes.
    fn follow(&self, id: &str) {
        let vault = self.place(id).vault;
        if vault.can_hold() && self.state().followed.insert(vault.entry().to_owned()) {
            follow::start(self.own.clone(), vault);
        }
    }

    /// The accounts sessions here run on whose login is in `vault`, each with its item and the revision known; `None`, and no longer
    /// followed, when there is none.
    fn followed(&self, vault: &Handle) -> Option<Vec<(String, String, String)>> {
        let mut state = self.state();
        let mut known: Vec<_> = state
            .holds
            .keys()
            .filter_map(|id| {
                let place = self.place(id);
                let (revision, _) = state.known.get(id)?;
                let here = place.vault.entry() == vault.entry();
                here.then(|| (id.clone(), place.item, revision.clone()))
            })
            .collect();
        known.truncate(canoa_guacara::hold::MOST_WATCHED);
        if known.is_empty() {
            state.followed.remove(vault.entry());
            return None;
        }
        Some(known)
    }

    /// Hears that the login of `id` is not the one known here: reads it and hands it on. False when it cannot be read.
    fn changed(&self, id: &str) -> bool {
        // What this host is writing itself is known once it is written.
        let _writing = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        let Ok(Some(record)) = self.read(id) else {
            return false;
        };
        let known = self.state().known.get(id).map(|(known, _)| known.clone());
        if known.as_ref() != Some(&record.revision) {
            self.number_of(id, &record.revision);
            tracing::info!(
                "account {id} was changed by another program, and its sessions are told"
            );
            self.hand_on(id, &record);
        }
        true
    }

    /// The harness lost the login of `id`: the account needs a sign-in, and the stored copy stays. A login somebody renewed meanwhile is
    /// not the one that was lost.
    fn lost(&self, source: u64, id: &str, from: u64, loss: &AccountLoss) {
        if self.already_heard(source, id, loss.sequence) {
            return;
        }
        let _writing = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        let Ok(Some(mut record)) = self.read(id) else {
            return;
        };
        let ours = self.state().chains.get(&(id.to_owned(), source)) == Some(&record.revision);
        if !ours && self.number_of(id, &record.revision) != from {
            tracing::info!("account {id} was lost by a session that had an older login of it");
            self.hand_on(id, &record);
            return;
        }
        record.needs_sign_in = true;
        match self.keep(id, &record, None) {
            Ok(revision) => {
                let mut state = self.state();
                if ours {
                    state.chains.insert((id.to_owned(), source), revision);
                }
                tracing::warn!("account {id} needs a sign-in: {}", loss.reason);
            }
            Err(why) => tracing::warn!("account {id} was lost and could not be marked: {why}"),
        }
    }

    /// Whether an event with `sequence` is one already heard, noting it when it is not.
    fn already_heard(&self, source: u64, id: &str, sequence: u64) -> bool {
        let mut state = self.state();
        let newest = state.heard.entry((id.to_owned(), source)).or_insert(0);
        if sequence <= *newest {
            return true;
        }
        *newest = sequence;
        false
    }

    /// One connection lets go of the account. The placed files go under the state's lock, by who then has the lease file alone, so that no
    /// one who begins next has a file of theirs removed; the holds in the vault are given back after, as a vault may be far.
    fn release(
        &self,
        id: &str,
        files: &Mutex<BTreeSet<String>>,
        dir: Option<&Path>,
        lease: Option<Lease>,
    ) {
        let mut state = self.state();
        if let Some(hold) = state.holds.get_mut(id) {
            hold.connections = hold.connections.saturating_sub(1);
            hold.running
                .retain(|connection| connection.strong_count() > 0);
            if hold.connections == 0 {
                state.holds.remove(id);
            }
        }
        let Some(mut lease) = lease else { return };
        if let Some(file) = lease.file.take() {
            let _ = file.unlock();
            if file.try_lock().is_ok() {
                // The credential files go with the last connection; the harness's own state stays.
                let placed =
                    core::mem::take(&mut *files.lock().unwrap_or_else(PoisonError::into_inner));
                if let Some(dir) = dir {
                    spawner::remove_these(dir, &placed);
                }
                Left(&self.account_dir(id)).clear();
            }
        }
        drop(state);
        drop(lease);
    }
}

/// What a renewal is to the login the vault has.
enum Takes {
    /// It takes its place.
    Yes,
    /// It is the same.
    Same,
    /// The vault's is newer.
    Not,
    /// It is no whole login.
    Lacks,
}

/// Who holds a login, as `accounts list` shows it.
#[derive(Debug, Clone, serde::Serialize)]
pub(crate) struct Holding {
    /// What a person frees it by.
    pub(crate) id: String,
    pub(crate) name: String,
    /// Whether it renews the login; it uses it otherwise.
    pub(crate) renews: bool,
    /// The seconds until it ends unless its holder extends it.
    pub(crate) ends_in: u64,
}

/// `holders` without the last `mine` of them called `name`, which are who asks: two connections of one program have one name.
fn but_mine(
    holders: &[canoa_guacara::hold::Holder],
    name: &str,
    mine: usize,
) -> Vec<canoa_guacara::hold::Holder> {
    let mut others = holders.to_vec();
    for _ in 0..mine {
        let Some(at) = others.iter().rposition(|holder| holder.name == name) else {
            break;
        };
        others.remove(at);
    }
    others
}

/// What a connection has of a login.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Way {
    /// The login itself, which its renewal replaces, so that it is for one at a time until somebody says it is not.
    Alone,
    /// The login itself, which no renewal replaces.
    Shared,
    /// A copy that cannot renew it, so any number may.
    Copy,
}

/// Writes the login `credentials` of the kind `kind` where a running `harness` reads it again, in `dir`, noting the file in `files`.
fn place_login(
    dir: &Path,
    harness: &str,
    kind: &str,
    credentials: &Credentials,
    files: &Arc<Mutex<BTreeSet<String>>>,
) {
    let Some(login) = crate::options::login_file(harness, kind) else {
        return;
    };
    let Some(text) = credentials.get(login.key.as_str()) else {
        return;
    };
    let dir = dir.to_string_lossy();
    let spawner = Recording::new(Some(&dir), Arc::clone(files), |_| {}).into_object();
    let bytes = coqui_acp_api::SecretBytes::new(text.as_bytes().to_vec());
    if let Err(error) = spawner.write_file(&login.file, Secret::new(bytes), true) {
        tracing::warn!(
            "a renewed login was not handed to a running session: {}",
            error.message()
        );
    }
}

/// What a connection or a command holds of an account: the lease file, for this computer, and its holds in the vault.
pub(crate) struct Lease {
    accounts: Weak<Accounts>,
    id: String,
    file: Option<fs::File>,
    claims: Vec<Claim>,
    /// How many may use the login at once, when that is known.
    most: Option<u64>,
    /// Whether one of the holds is of who renews, which the writes of this account name.
    renews: bool,
}

impl Lease {
    fn of(accounts: &Accounts, id: &str, file: fs::File, most: Option<u64>) -> Self {
        Self {
            accounts: accounts.own.clone(),
            id: id.to_owned(),
            file: Some(file),
            claims: Vec::new(),
            most,
            renews: false,
        }
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        if self.renews
            && let Some(accounts) = self.accounts.upgrade()
        {
            accounts.state().renewing.remove(&self.id);
        }
    }
}

/// How many times a lease is tried, and how long between tries.
const LEASE_TRIES: u32 = 6;
const LEASE_WAIT: core::time::Duration = core::time::Duration::from_millis(25);

/// Whether a renewal that is not the next of its provider's chain replaces the stored copy: the stored `expires_at` and
/// `revision` against the renewal's, which says which revision it began from. An older revision or an earlier expiry is
/// stale.
fn is_newer(
    stored_expires: Option<&str>,
    stored_revision: u64,
    new_expires: Option<&str>,
    from_revision: u64,
) -> bool {
    if from_revision < stored_revision {
        return false;
    }
    match (instant(stored_expires), instant(new_expires)) {
        (Some(stored), Some(new)) => new >= stored,
        _ => true,
    }
}

fn instant(text: Option<&str>) -> Option<time::OffsetDateTime> {
    time::OffsetDateTime::parse(text?, &time::format_description::well_known::Rfc3339).ok()
}

/// What the account `config` says of how `runs` applies it: the address and the credential key for the standard `runs` applies it as.
fn applied_as(
    config: &AccountConfig,
    info: &AccountKindInfo,
    runs: Runs<'_>,
) -> coqui_acp_api::StandardSettings {
    runs.standard(config, info)
        .map(|standard| standards::applied_as(info, config.settings.as_ref(), &standard))
        .unwrap_or_default()
}

/// `value` written out whole, for a digest: `Debug` of a value names only its type. It may hold a secret, so hash it and nothing else.
// typed-boundary: free-form a provider's settings are whatever its own schema says, and are only hashed
pub(crate) fn written(value: &Value) -> String {
    serde_json::to_string(&guatiao_serde::Serializable::from(value)).unwrap_or_default()
}

/// An account's non-secret settings as the value a provider takes.
fn settings_value(settings: Option<&Settings>) -> Value {
    match settings {
        Some(settings) => Value::from(settings.as_map().clone()),
        None => Value::from(coqui_acp_api::guatiao::Map::new()),
    }
}

/// An account in use by one connection: what the provider is handed, and what gives it back when the connection ends.
pub(crate) struct Held {
    accounts: Arc<Accounts>,
    name: String,
    /// The account as canoa.cfg names it.
    account: AccountConfig,
    grant: AccountGrant,
    /// What it holds of the account, given back when this goes.
    lock: Option<Lease>,
    files: Arc<Mutex<BTreeSet<String>>>,
    rotates: bool,
    /// The copies of the login the session runs on one of, which nobody renews or watches through it.
    copies: Option<Arc<copies::Copies>>,
    /// The account's own kind, which the grant of an account served by a gateway does not carry: the harness is given its own.
    kind: String,
    /// The provider that made the account, whose account provider signs it in, renews it and watches it.
    owner: String,
    /// The session's bearer on a gateway, ended when the account is let go.
    session: Option<gateways::Lease>,
    /// The keys of the credentials a harness is given, when the account holds more than the standard it is applied as takes (a
    /// refresh token the account's maker renews with): the maker is given them all, the harness only these.
    keys: Option<BTreeSet<String>>,
    /// The key the harness is given the account's credential under, when the account names one for the standard it is applied as:
    /// the maker is given the credential under the key it holds it as.
    credential: Option<String>,
    /// The settings the harness is given when they are not the maker's: the account's own for the standard it is applied as.
    harness_settings: Option<Value>,
}

impl fmt::Debug for Held {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Held")
            .field("name", &self.name)
            .field("kind", &self.kind)
            .field("rotates", &self.rotates)
            .finish_non_exhaustive()
    }
}

impl Held {
    fn new(
        accounts: &Arc<Accounts>,
        (name, account): (&str, &AccountConfig),
        grant: AccountGrant,
        lock: Option<Lease>,
        files: Arc<Mutex<BTreeSet<String>>>,
        rotates: bool,
    ) -> Self {
        Self {
            accounts: Arc::clone(accounts),
            name: name.to_owned(),
            account: account.clone(),
            owner: String::new(),
            kind: grant.kind.clone(),
            grant,
            lock,
            files,
            rotates,
            copies: None,
            session: None,
            keys: None,
            credential: None,
            harness_settings: None,
        }
    }

    /// What `initialize` answers: the account's name and kind, never a value.
    pub(crate) fn report(&self) -> serde_json::Value {
        serde_json::json!({"name": self.name, "kind": self.kind})
    }

    /// The name the host lists the account under.
    pub(crate) fn name(&self) -> &str {
        &self.name
    }

    /// The id usage is recorded and reported under: the account's own, but for the automatic `local`, told apart by its harness.
    pub(crate) fn usage_id(&self) -> String {
        crate::config::usage_id(&self.owner, &self.grant.id, &self.grant.kind)
    }

    /// Whether one session at a time may use the login.
    pub(crate) const fn rotates(&self) -> bool {
        self.rotates
    }

    /// The copies the session runs on one of, which say why a renewal did not come.
    pub(crate) const fn copies(&self) -> Option<&Arc<copies::Copies>> {
        self.copies.as_ref()
    }

    /// Notes the connection that will give the account back.
    pub(crate) fn closing_with(&self, connection: &Arc<InProcess>) {
        if let Some(hold) = self.accounts.state().holds.get_mut(&self.grant.id) {
            hold.running.push(Arc::downgrade(connection));
        }
    }

    /// The provider that made the account.
    pub(crate) fn owner(&self) -> &str {
        &self.owner
    }

    /// The id the account's credentials and route go by.
    pub(crate) fn id(&self) -> &str {
        &self.grant.id
    }

    /// The account as canoa.cfg names it.
    pub(crate) fn account(&self) -> &AccountConfig {
        &self.account
    }

    /// How many times the account's credentials were stored.
    pub(crate) fn revision(&self) -> u64 {
        self.grant.revision
    }

    /// The models of an account a gateway serves, which the gateway's own model lists and no account provider does; `None` for any
    /// other account.
    pub(crate) fn gateway_models(&self) -> Option<coqui_acp_api::ModelListing> {
        self.session.as_ref().map(gateways::Lease::models)
    }

    /// The grant for a call that runs the harness: an account that holds more than its standard takes is given the credentials the
    /// standard names and no others.
    pub(crate) fn grant(&self) -> AccountGrant {
        let mut grant = self.grant.clone();
        if let Some(keys) = &self.keys {
            let kept: Credentials = grant
                .credentials
                .expose()
                .iter()
                .filter(|(key, _)| keys.contains(*key))
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect();
            grant = grant.credentials(kept);
        }
        if let Some(settings) = &self.harness_settings {
            grant = grant.settings(settings.clone());
        }
        if let Some(name) = &self.credential {
            // The credential the harness is given is the account's key, named as the standard takes it: only when it is the one.
            let renamed = {
                let held = grant.credentials.expose();
                let mut entries = held.iter();
                match (entries.next(), entries.next()) {
                    (Some((_, value)), None) => Some((name.clone(), value.clone())),
                    _ => None,
                }
            };
            if let Some(pair) = renamed {
                grant = grant.credentials(Credentials::from_iter([pair]));
            }
        }
        grant
    }

    /// The grant for a call to the account's own provider (to renew it, to list its models): every credential it holds.
    pub(crate) fn provider_grant(&self) -> AccountGrant {
        self.grant.clone()
    }

    /// The keeper that stores what the provider reports, heard through the provider instance numbered `source`.
    pub(crate) fn keeper(&self, source: u64) -> Object<dyn AccountKeeper> {
        // A copy is never what the vault is to keep.
        if self.copies.is_some() {
            return NoAccounts.into_object();
        }
        Keeper {
            accounts: Arc::clone(&self.accounts),
            id: self.grant.id.clone(),
            source,
            from: self.grant.revision,
        }
        .into_object()
    }

    /// The spawner for the provider: this machine's, with the files confined to the account's directory, remembering
    /// which it was asked to write.
    pub(crate) fn spawner(
        &self,
        notices: impl Fn(coqui_acp_api::HarnessNotice) + Send + Sync + 'static,
    ) -> Object<dyn ProcessSpawner> {
        Recording::new(
            self.grant.state_dir.as_deref(),
            Arc::clone(&self.files),
            notices,
        )
        .into_object()
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        if self.grant.kind == HARNESS_LOGIN {
            return;
        }
        self.accounts.release(
            &self.grant.id,
            &self.files,
            self.grant.state_dir.as_deref().map(Path::new),
            self.lock.take(),
        );
    }
}

/// Stores what a provider says happened to an account's credentials.
struct Keeper {
    accounts: Arc<Accounts>,
    id: String,
    source: u64,
    /// The revision the connection began on.
    from: u64,
}

impl AccountKeeper for Keeper {
    fn renewed(&self, renewal: AccountRenewal) -> Result<(), ProviderError> {
        if renewal.id == self.id {
            self.accounts.renewed(self.source, &self.id, &renewal);
        }
        Ok(())
    }

    fn lost(&self, loss: AccountLoss) -> Result<(), ProviderError> {
        if loss.id == self.id {
            self.accounts.lost(self.source, &self.id, self.from, &loss);
        }
        Ok(())
    }
}

/// The host holds no account for a connection, so there is nothing to renew or lose.
pub(crate) struct NoAccounts;

impl AccountKeeper for NoAccounts {
    fn renewed(&self, _renewal: AccountRenewal) -> Result<(), ProviderError> {
        Ok(())
    }

    fn lost(&self, _loss: AccountLoss) -> Result<(), ProviderError> {
        Ok(())
    }
}

/// Why `settings` are not settings of the kind `info`, in words that name a key and never a value. A key the kind marks as
/// a credential is refused first, so that one written in canoa.cfg is named as such.
///
/// # Errors
///
/// The reason.
pub(crate) fn check_settings(
    info: &AccountKindInfo,
    settings: Option<&Settings>,
    policy: &canoa::policy::Policy,
) -> Result<(), String> {
    let map = settings.map(Settings::as_map).cloned().unwrap_or_default();
    let schema =
        inline_refs(&info.settings).map_err(|_| "the kind's schema cannot be read".to_owned())?;
    let credentials = crate::forms::Doc::new(schema.clone()).secrets();
    let schema =
        SchemaRef::new(&schema).ok_or_else(|| "the kind's schema is not one".to_owned())?;
    for key in map.keys() {
        if credentials.contains(key) {
            return Err(format!(
                "{key} is a credential, and a credential never goes in {CONFIG_FILE}: `{PROGRAM} accounts add` keeps it in the account store"
            ));
        }
    }
    // Each key against its own field: the kind's schema also lists its credentials, which are required and are not here.
    for entry in map.iter() {
        check_key(
            schema,
            entry.key(),
            entry.value(),
            "a setting of this kind of account",
        )?;
    }
    for slot in &info.endpoints {
        let Some(key) = &slot.key else { continue };
        if let Some(url) = map.get(key).and_then(<Value as TryAsRef<str>>::try_as_ref) {
            canoa::address::parse(url).map_err(|why| format!("{key}: {why}"))?;
            // What the policy refuses of an address stops the account; what it reports is `address_notes`'.
            for verdict in policy.judge_address(key, url) {
                if let canoa::policy::Verdict::Refused(why) = verdict {
                    return Err(why);
                }
            }
        }
    }
    Ok(())
}

/// What the person is told of the addresses `settings` give `info`'s endpoint slots, as `policy` judges them: each that is plain http
/// beyond this computer or holds a login, when its rule says to report (or refuse: `check_settings` stops the account). `account`
/// names the account in the words.
pub(crate) fn address_notes(
    account: &str,
    info: &AccountKindInfo,
    settings: Option<&Settings>,
    policy: &canoa::policy::Policy,
) -> Vec<String> {
    let Some(settings) = settings else {
        return Vec::new();
    };
    info.endpoints
        .iter()
        .filter_map(|slot| slot.key.as_deref())
        .filter_map(|key| {
            let address = settings.text(key)?;
            Some(policy.judge_address(&format!("account {account}: {key}"), address))
        })
        .flatten()
        .filter_map(|verdict| verdict.text().map(str::to_owned))
        .collect()
}

/// `value` against the field `key` of `schema`; the reason names the key and never the value.
pub(crate) fn check_key(
    schema: SchemaRef<'_>,
    key: &str,
    value: &Value,
    what: &str,
) -> Result<(), String> {
    let field = schema
        .find(key)
        .ok_or_else(|| format!("{key} is not {what}"))?;
    validate_value(field, value).map_err(|error| format!("{key}: {error}"))
}
