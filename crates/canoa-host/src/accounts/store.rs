//! Where an account's credentials rest. A store keeps bytes by account id; what they mean is [`super::Record`]'s.
//!
//! The operating system's credential store is used when it answers (`auto`, the default, checks with [`probe`]). Windows' Credential Manager refuses a credential over 2560
//! bytes and a Codex `auth.json` is several times that, so a record is cut into chunks of [`CHUNK`] bytes, each its own
//! entry, and an index entry names the generation that is current. A new generation's chunks are written before the index
//! points at them, so a write that stops half way leaves the old record whole. Entry names hold a digest of the account's
//! id, never the id, and the service holds one of the host's home, so two accounts or two homes never share an entry.
//!
//! The file store is for a host with no credential store: a file per account sealed with AES-256-GCM to a key in the same
//! directory, so it protects against a copied file and not against whoever can read the directory.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "files are std's"
)]

use std::fmt;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use aes_gcm::aead::{Aead, Generate, Key, KeyInit, Payload};
use aes_gcm::aes::cipher::consts::U12;
use aes_gcm::{Aes256Gcm, Nonce};
use canoa::secret_provider::Lock;
use coqui_acp_api::ProcessSpawner;
use keyring_core::{CredentialStore, Entry, Error as KeyError};
use sha2::{Digest as _, Sha256};
use zeroize::Zeroize as _;

/// The most one entry of the operating system's store holds; under Windows' 2560.
const CHUNK: usize = 2048;
/// What a sealed file starts with, so another file is not read as one.
const MAGIC: &[u8] = b"CANOA-ACCOUNT\x01";
/// The length of the sealing key and of a nonce.
const KEY_LEN: usize = 32;
const NONCE_LEN: usize = 12;
/// The most a sealed file or a stored record may hold; a record is a few kilobytes.
const MAX_RECORD: usize = 1 << 20;
/// How many times a removal deletes an account again while the store still shows its index.
const REMOVE_ROUNDS: u32 = 5;

/// How many generations a removal looks for when the index is damaged and cannot say.
const DAMAGED_SWEEP: u64 = 16;
/// How many half-seconds a put waits for the index of an account the store showed before it takes the account as gone.
const SHOWN_PATIENCE: u32 = 10;

/// Why a store could not be used. It carries the store's words and never a credential.
#[derive(Debug)]
pub(crate) struct StoreError(pub(crate) String);

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl core::error::Error for StoreError {}

/// Why a store was not unlocked. It carries words and never the secret that was tried.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum UnlockError {
    /// The store cannot be locked, or the host has no way to unlock it.
    Unsupported,
    /// The secret given is not the one that unlocks it; the store is still locked.
    Wrong,
    /// Unlocking could not be tried or did not finish.
    Failed(String),
}

fn failed(what: &str, error: impl fmt::Display) -> StoreError {
    StoreError(format!("{what}: {error}"))
}

/// A store that took over from others: what it lacks it looks for in the stores it replaced, and moves what it finds there into
/// itself, so an account kept before the move still works, and is no longer where it was. A removal clears every place.
pub(crate) struct Migrating {
    current: Box<dyn SecretStore>,
    legacy: Vec<Box<dyn SecretStore>>,
}

impl fmt::Debug for Migrating {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Migrating")
            .field("current", &self.current)
            .finish_non_exhaustive()
    }
}

impl Migrating {
    /// `current`, with the `legacy` stores it replaced, in the order they are looked in.
    pub(crate) fn new(current: Box<dyn SecretStore>, legacy: Vec<Box<dyn SecretStore>>) -> Self {
        Self { current, legacy }
    }
}

impl SecretStore for Migrating {
    fn describe(&self) -> &'static str {
        self.current.describe()
    }

    fn get(&self, id: &str) -> Result<Option<Vec<u8>>, StoreError> {
        if let Some(found) = self.current.get(id)? {
            return Ok(Some(found));
        }
        for old in &self.legacy {
            // A store that cannot answer (no credential store here) or holds a file that is not ours has nothing to move.
            let Ok(Some(mut bytes)) = old.get(id) else {
                continue;
            };
            self.current.put(id, &bytes)?;
            // Removed from the old place only once the new one gives back the same bytes.
            let mut again = self.current.get(id)?.unwrap_or_default();
            let same = again == bytes;
            again.zeroize();
            if !same {
                bytes.zeroize();
                return Err(StoreError(
                    "an account moved to its new store did not read back the same: the old copy is kept".into(),
                ));
            }
            let _ = old.remove(id);
            return Ok(Some(bytes));
        }
        Ok(None)
    }

    fn put(&self, id: &str, bytes: &[u8]) -> Result<(), StoreError> {
        self.current.put(id, bytes)
    }

    fn remove(&self, id: &str) -> Result<(), StoreError> {
        self.current.remove(id)?;
        for old in &self.legacy {
            let _ = old.remove(id);
        }
        Ok(())
    }

    fn lock(&self) -> Lock {
        self.current.lock()
    }

    fn unlock(
        &self,
        secret: Option<&str>,
        spawner: &dyn ProcessSpawner,
    ) -> Result<(), UnlockError> {
        self.current.unlock(secret, spawner)
    }
}

/// Bytes kept by account id.
pub(crate) trait SecretStore: Send + Sync + fmt::Debug {
    /// What the store is called in a message.
    fn describe(&self) -> &'static str;

    /// The bytes of `id`; `None` when it has none.
    fn get(&self, id: &str) -> Result<Option<Vec<u8>>, StoreError>;

    /// Replaces the bytes of `id`.
    fn put(&self, id: &str, bytes: &[u8]) -> Result<(), StoreError>;

    /// Forgets `id`; not having it is no error.
    fn remove(&self, id: &str) -> Result<(), StoreError>;

    /// Whether the store can be read now, asked without changing anything. The default: unlocked, as a store with no password is.
    fn lock(&self) -> Lock {
        Lock::unlocked()
    }

    /// Unlocks the store with `secret` (its password), or with none when the store asks the person itself. The default: it cannot be
    /// locked, so there is nothing to do.
    ///
    /// # Errors
    ///
    /// [`UnlockError::Wrong`] when `secret` does not unlock it, and why the unlocking could not be done otherwise.
    fn unlock(
        &self,
        _secret: Option<&str>,
        _spawner: &dyn ProcessSpawner,
    ) -> Result<(), UnlockError> {
        Err(UnlockError::Unsupported)
    }
}

/// A digest of `text`, as 32 hex digits: a name that holds no character a store reads as structure.
pub(crate) fn tag(text: &str) -> String {
    data_encoding::HEXLOWER.encode(&Sha256::digest(text.as_bytes())[..16])
}

/// The service under which `home`'s accounts rest, so two homes of one user never share a credential.
pub(crate) fn service_for(home: &Path) -> String {
    format!(
        "{}.{}",
        canoa::brand::ID,
        &tag(&home.to_string_lossy())[..16]
    )
}

/// One operation on the operating system's store at a time in this process, whichever store object it comes through. That
/// makes one writer of an account's entries, and it keeps Windows' Credential Manager from answering "no such credential"
/// for a chunk just written while another thread deletes or writes elsewhere, which it was seen to do.
pub(crate) fn one_at_a_time() -> std::sync::MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    TURN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Runs one call on the operating system's store, again after a moment when the platform failed it: Windows answers
/// "not enough memory" to a write when the machine is short of it, and the call is good a moment later.
fn patiently<T>(mut call: impl FnMut() -> Result<T, KeyError>) -> Result<T, KeyError> {
    let mut tries = 0;
    loop {
        match call() {
            Err(KeyError::PlatformFailure(_)) if tries < 4 => {
                tries += 1;
                std::thread::sleep(core::time::Duration::from_millis(150));
            }
            other => return other,
        }
    }
}

/// The environment variable that keeps every credential this process stores in its memory and out of the operating system's store.
/// Only `memory` means anything. A process started with it forgets what it was given when it ends, so it is for tests, which
/// set it, and for nothing a person runs.
pub(crate) const STORE_VARIABLE: &str = canoa::brand::CREDENTIAL_STORE;

/// The credential store a [`KeyringStore`] talks to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Backend {
    /// The operating system's store, except where the process asked for its memory (see [`STORE_VARIABLE`]) and in this crate's own
    /// unit tests, which never reach the operating system's store unless a test names it.
    Chosen,
    /// The operating system's store, whatever the process asked: only a test about that store.
    #[cfg(test)]
    Platform,
}

/// The credential store that is the process's memory, shared by every [`KeyringStore`] of the process, once.
fn memory_store() -> Result<Arc<CredentialStore>, StoreError> {
    static ONCE: OnceLock<Result<Arc<CredentialStore>, String>> = OnceLock::new();
    ONCE.get_or_init(|| {
        keyring_core::mock::Store::new()
            .map(|store| store as Arc<CredentialStore>)
            .map_err(|error| error.to_string())
    })
    .clone()
    .map_err(|why| {
        StoreError(format!(
            "the in-memory credential store is not available ({why})"
        ))
    })
}

/// The operating system's credential store, once.
fn platform_store() -> Result<Arc<CredentialStore>, StoreError> {
    static ONCE: OnceLock<Result<Arc<CredentialStore>, String>> = OnceLock::new();
    ONCE.get_or_init(|| {
        #[cfg(target_os = "windows")]
        let store = windows_native_keyring_store::Store::new();
        #[cfg(target_os = "macos")]
        let store = apple_native_keyring_store::keychain::Store::new();
        #[cfg(all(
            unix,
            not(any(target_os = "macos", target_os = "ios", target_os = "android"))
        ))]
        let store = zbus_secret_service_keyring_store::Store::new();
        #[cfg(any(windows, unix))]
        {
            store
                .map(|store| store as Arc<CredentialStore>)
                .map_err(|error| error.to_string())
        }
        #[cfg(not(any(windows, unix)))]
        {
            Err("this platform has no credential store".to_owned())
        }
    })
    .clone()
    .map_err(|why| {
        StoreError(format!(
            "the operating system's credential store is not available ({why})"
        ))
    })
}

impl Backend {
    /// Whether this is the operating system's store and not the process's memory, without making the store.
    fn is_platform(self) -> bool {
        match self {
            Self::Chosen => {
                !(cfg!(test) || std::env::var(STORE_VARIABLE).is_ok_and(|value| value == "memory"))
            }
            #[cfg(test)]
            Self::Platform => true,
        }
    }

    /// The store, and whether it is the operating system's.
    fn open(self) -> Result<(Arc<CredentialStore>, bool), StoreError> {
        match self {
            Self::Chosen => {
                if self.is_platform() {
                    platform_store().map(|store| (store, true))
                } else {
                    memory_store().map(|store| (store, false))
                }
            }
            #[cfg(test)]
            Self::Platform => platform_store().map(|store| (store, true)),
        }
    }
}

/// Asks the operating system's store a question that changes nothing: whether an entry of `service` exists. A store
/// that answers, even "no such entry", is usable; one that cannot be reached (a service with no session bus) says why.
pub(crate) fn probe(service: &str) -> Result<(), StoreError> {
    let _turn = one_at_a_time();
    let store = KeyringStore::new(service);
    match store.entry("probe")?.get_secret() {
        Ok(_) | Err(KeyError::NoEntry) => Ok(()),
        Err(error) => Err(failed(
            "the operating system's credential store failed",
            error,
        )),
    }
}

/// Whether the operating system's store answers on this host: asked once for the process, since a bus that is missing when a host
/// starts as a service stays missing. The error is the store's own words.
pub(crate) fn os_store() -> Result<(), String> {
    #[cfg(test)]
    if let Some(named) = NAMED_OS_STORE.with(|named| named.borrow().clone()) {
        return named;
    }
    /// Whether the operating system's store answers is a fact of the process's session (its D-Bus bus, its keychain), the same
    /// for every host the process runs, so it is asked once.
    static ONCE: OnceLock<Result<(), String>> = OnceLock::new();
    ONCE.get_or_init(|| {
        probe(&format!("{}.probe", canoa::brand::ID)).map_err(|StoreError(why)| why)
    })
    .clone()
}

#[cfg(test)]
std::thread_local! {
    /// What a test says the operating system's store answers on its own thread.
    static NAMED_OS_STORE: core::cell::RefCell<Option<Result<(), String>>> = const { core::cell::RefCell::new(None) };
}

/// Makes the operating system's store answer `result` on the calling thread, until the guard drops.
#[cfg(test)]
pub(crate) fn naming_os_store(result: Result<(), String>) -> NamedOsStore {
    NAMED_OS_STORE.with(|named| *named.borrow_mut() = Some(result));
    NamedOsStore
}

/// Takes the named answer away when it drops.
#[cfg(test)]
pub(crate) struct NamedOsStore;

#[cfg(test)]
impl Drop for NamedOsStore {
    fn drop(&mut self) {
        NAMED_OS_STORE.with(|named| *named.borrow_mut() = None);
    }
}

/// Whether `dir` holds an account the file store sealed.
#[cfg(test)]
pub(crate) fn holds_files(dir: &Path) -> bool {
    fs::read_dir(dir).is_ok_and(|entries| {
        entries
            .flatten()
            .any(|entry| entry.file_name().to_string_lossy().ends_with(".sealed"))
    })
}

/// The operating system's credential store, through `keyring-core`: one entry per chunk, under `service`.
pub(crate) struct KeyringStore {
    service: String,
    backend: Backend,
    /// Every entry this store asked for, so that a test about the real store can remove each one.
    #[cfg(test)]
    touched: Option<Arc<Mutex<std::collections::BTreeSet<String>>>>,
    /// The accounts this store has shown to this process: written, or read with an index. An index that later reads as
    /// missing, though the store held it a moment ago, is not the account's absence.
    shown: Mutex<std::collections::BTreeSet<String>>,
}

impl fmt::Debug for KeyringStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KeyringStore")
            .field("service", &self.service)
            .finish()
    }
}

/// What the index entry of an account says.
#[derive(serde::Serialize, serde::Deserialize)]
struct Index {
    generation: u64,
    chunks: usize,
    len: usize,
}

/// Why an index could not be had.
enum IndexError {
    /// The store failed; nothing is known about the account.
    Unreadable(StoreError),
    /// The entry is there and is not an index of ours.
    Damaged,
}

impl IndexError {
    fn into_error(self) -> StoreError {
        match self {
            Self::Unreadable(error) => error,
            Self::Damaged => StoreError(
                "the credential store's index for this account is damaged: remove the account and make it again"
                    .into(),
            ),
        }
    }
}

impl KeyringStore {
    pub(crate) fn new(service: impl Into<String>) -> Self {
        Self {
            service: service.into(),
            backend: Backend::Chosen,
            #[cfg(test)]
            touched: None,
            shown: Mutex::new(std::collections::BTreeSet::new()),
        }
    }

    fn shown(&self) -> std::sync::MutexGuard<'_, std::collections::BTreeSet<String>> {
        self.shown.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The index of an account this store has shown, which must not read as missing: Windows' Credential Manager under load
    /// answers "no such credential" for an entry that is there, for longer than [`Self::index`] waits. The miss is asked
    /// again for a while, and an account still missing then is not written over.
    fn index_of_shown(&self, id: &str) -> Result<Option<Index>, IndexError> {
        let mut waited = 0;
        loop {
            match self.index(id)? {
                None if self.shown().contains(id) => {
                    if waited >= SHOWN_PATIENCE {
                        return Err(IndexError::Unreadable(StoreError(
                            "the credential store does not show an account it held a moment ago: nothing is written over it"
                                .into(),
                        )));
                    }
                    waited += 1;
                    std::thread::sleep(core::time::Duration::from_millis(500));
                }
                found => return Ok(found),
            }
        }
    }

    /// An entry of this store, its failure in the platform's words only.
    pub(crate) fn entry(&self, user: &str) -> Result<Entry, StoreError> {
        let (store, platform) = self.backend.open()?;
        self.build(&*store, platform, user)
    }

    fn build(
        &self,
        store: &CredentialStore,
        platform: bool,
        user: &str,
    ) -> Result<Entry, StoreError> {
        #[cfg(test)]
        if let Some(touched) = &self.touched {
            touched
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(user.to_owned());
        }
        // Windows' Credential Manager roams an enterprise credential with the profile; this one stays on this machine. The
        // in-memory store takes no modifiers.
        let modifiers: std::collections::HashMap<&str, &str> = if cfg!(windows) && platform {
            std::collections::HashMap::from([("persistence", "local")])
        } else {
            std::collections::HashMap::new()
        };
        store
            .build(&self.service, user, Some(&modifiers))
            .map_err(|error| failed("the credential store refused an entry", error))
    }

    pub(crate) fn index_user(id: &str) -> String {
        format!("acct.{}", tag(id))
    }

    pub(crate) fn chunk_user(id: &str, generation: u64, number: usize) -> String {
        format!("acct.{}.{generation}.{number}", tag(id))
    }

    fn index(&self, id: &str) -> Result<Option<Index>, IndexError> {
        let entry = self
            .entry(&Self::index_user(id))
            .map_err(IndexError::Unreadable)?;
        // Windows' Credential Manager was seen to answer "no such credential" for one written a moment before, under load: an
        // account is taken to have none only after it has said so a few times.
        let mut asked = 0;
        let read = loop {
            match patiently(|| entry.get_secret()) {
                Err(KeyError::NoEntry) if asked < 2 => {
                    asked += 1;
                    std::thread::sleep(core::time::Duration::from_millis(100));
                }
                other => break other,
            }
        };
        match read {
            Ok(mut bytes) => {
                let index = serde_json::from_slice(&bytes);
                bytes.zeroize();
                index.map(Some).map_err(|_| IndexError::Damaged)
            }
            Err(KeyError::NoEntry) => Ok(None),
            Err(error) => Err(IndexError::Unreadable(failed(
                "the credential store could not be read",
                error,
            ))),
        }
    }

    /// Deletes every chunk of `generation`, however many there are.
    fn forget_generation(&self, id: &str, generation: u64) {
        for number in 0.. {
            let Ok(entry) = self.entry(&Self::chunk_user(id, generation, number)) else {
                return;
            };
            if patiently(|| entry.delete_credential()).is_err() {
                return;
            }
        }
    }

    /// The persistence Windows keeps the account's index with.
    #[cfg(all(test, windows))]
    pub(crate) fn persistence_of(&self, id: &str) -> Option<String> {
        self.entry(&Self::index_user(id))
            .ok()?
            .get_attributes()
            .ok()?
            .get("persistence")
            .cloned()
    }
}

impl SecretStore for KeyringStore {
    fn describe(&self) -> &'static str {
        "the operating system's credential store"
    }

    fn lock(&self) -> Lock {
        self.lock_state()
    }

    fn unlock(
        &self,
        secret: Option<&str>,
        spawner: &dyn ProcessSpawner,
    ) -> Result<(), UnlockError> {
        self.unlock_store(secret, spawner)
    }

    fn get(&self, id: &str) -> Result<Option<Vec<u8>>, StoreError> {
        self.ensure_unlocked()?;
        let _turn = one_at_a_time();
        let Some(index) = self.index(id).map_err(IndexError::into_error)? else {
            return Ok(None);
        };
        if index.len > MAX_RECORD {
            return Err(StoreError(
                "a stored record is larger than any we write".into(),
            ));
        }
        let mut whole = Vec::with_capacity(index.len);
        for number in 0..index.chunks {
            let read = self
                .entry(&Self::chunk_user(id, index.generation, number))
                .and_then(|entry| {
                    patiently(|| entry.get_secret())
                        .map_err(|error| failed("a chunk of the stored record is missing", error))
                });
            match read {
                Ok(mut chunk) => {
                    whole.extend_from_slice(&chunk);
                    chunk.zeroize();
                }
                Err(error) => {
                    whole.zeroize();
                    return Err(error);
                }
            }
        }
        if whole.len() != index.len {
            whole.zeroize();
            return Err(StoreError("a stored record is the wrong length".into()));
        }
        self.shown().insert(id.to_owned());
        Ok(Some(whole))
    }

    fn put(&self, id: &str, bytes: &[u8]) -> Result<(), StoreError> {
        self.ensure_unlocked()?;
        let _turn = one_at_a_time();
        // An index that cannot be read is not a reason to start again at generation 1 over what it names.
        let before = self.index_of_shown(id).map_err(IndexError::into_error)?;
        let generation = before.as_ref().map_or(1, |index| index.generation + 1);
        // What an earlier put that stopped half way left under this generation.
        self.forget_generation(id, generation);
        let chunks = bytes.len().div_ceil(CHUNK).max(1);
        let parts: Vec<&[u8]> = if bytes.is_empty() {
            vec![&[][..]]
        } else {
            bytes.chunks(CHUNK).collect()
        };
        for (number, part) in parts.into_iter().enumerate() {
            let entry = self.entry(&Self::chunk_user(id, generation, number))?;
            let written = patiently(|| entry.set_secret(part))
                .map_err(|error| failed("the credential store refused a credential", error));
            if let Err(error) = written {
                self.forget_generation(id, generation);
                return Err(error);
            }
        }
        let mut index = serde_json::to_vec(&Index {
            generation,
            chunks,
            len: bytes.len(),
        })
        .map_err(|error| failed("index", error))?;
        let index_entry = self.entry(&Self::index_user(id))?;
        let pointed = patiently(|| index_entry.set_secret(&index))
            .map_err(|error| failed("the credential store refused a credential", error));
        index.zeroize();
        if let Err(error) = pointed {
            self.forget_generation(id, generation);
            return Err(error);
        }
        self.shown().insert(id.to_owned());
        if let Some(before) = before {
            self.forget_generation(id, before.generation);
        }
        Ok(())
    }

    fn remove(&self, id: &str) -> Result<(), StoreError> {
        self.ensure_unlocked()?;
        let _turn = one_at_a_time();
        self.shown().remove(id);
        // Windows' Credential Manager under load answers "no such credential" to a delete of an entry that is there, so a
        // delete that said so is believed only once a read of the index agrees. Each round starts from what the index says
        // now, since an index that was missing a moment ago may name a generation the sweep has to reach.
        let mut round = 0;
        loop {
            let newest = match self.index(id) {
                Ok(Some(index)) => index.generation,
                Ok(None) => 0,
                Err(IndexError::Damaged) => DAMAGED_SWEEP,
                Err(error @ IndexError::Unreadable(_)) => return Err(error.into_error()),
            };
            // Every generation there may be: a put that failed left chunks under one the index never named.
            for generation in 1..=newest + 1 {
                self.forget_generation(id, generation);
            }
            let index_entry = self.entry(&Self::index_user(id))?;
            match patiently(|| index_entry.delete_credential()) {
                Ok(()) | Err(KeyError::NoEntry) => {}
                Err(error) => {
                    return Err(failed("the credential store could not forget it", error));
                }
            }
            if matches!(self.index(id), Ok(None)) {
                return Ok(());
            }
            round += 1;
            if round >= REMOVE_ROUNDS {
                return Err(StoreError(
                    "the credential store still shows the account after it was deleted".into(),
                ));
            }
            std::thread::sleep(core::time::Duration::from_millis(300));
        }
    }
}

/// A file per account, sealed to a key beside it: see the module's documentation.
#[derive(Debug)]
pub(crate) struct FileStore {
    dir: PathBuf,
}

/// A name for a file being written, which no other writer in this process or another has.
fn unique_suffix() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    format!(
        "{}.{nanos}.{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

/// Makes what was just renamed or linked into `dir` survive a crash, where the system lets a directory be synced.
fn sync_dir(dir: &Path) {
    #[cfg(unix)]
    if let Ok(dir) = fs::File::open(dir) {
        let _ = dir.sync_all();
    }
    #[cfg(not(unix))]
    let _ = dir;
}

/// How long a read waits for a file a write is putting in its place.
const REWRITE_WAIT: core::time::Duration = core::time::Duration::from_secs(5);

/// Reads a file that `put` may be renaming over. On Windows a read of the name at the moment of the rename is refused ("access
/// denied") or finds the name absent, and the file is whole a moment later: both are read again while a file made beside it is
/// still there (the write has not finished), up to [`REWRITE_WAIT`]. A file that is really unreadable or gone, with no write in
/// progress, still says so.
fn read_over_a_rewrite(path: &Path) -> io::Result<Vec<u8>> {
    let started = std::time::Instant::now();
    loop {
        match fs::read(path) {
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::PermissionDenied | io::ErrorKind::NotFound
                ) && started.elapsed() < REWRITE_WAIT =>
            {
                if error.kind() == io::ErrorKind::NotFound && !has_file_beside(path) {
                    // No write in progress; one last read, since the write may have finished between the two looks.
                    return fs::read(path);
                }
                if error.kind() == io::ErrorKind::PermissionDenied
                    && started.elapsed() > REWRITE_WAIT / 5
                {
                    return Err(error);
                }
                std::thread::sleep(core::time::Duration::from_millis(1));
            }
            other => return other,
        }
    }
}

/// Whether a write of `path` is in progress: a file whose name starts with the file's own, apart from the file.
fn has_file_beside(path: &Path) -> bool {
    let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else {
        return false;
    };
    let name = name.to_string_lossy();
    let stem = format!("{}.", name.split('.').next().unwrap_or(&name));
    fs::read_dir(dir).is_ok_and(|entries| {
        entries.flatten().any(|entry| {
            let found = entry.file_name().to_string_lossy().into_owned();
            found != name && found.starts_with(&stem)
        })
    })
}

impl FileStore {
    pub(crate) fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// The file of `id`: a digest, since an id may hold any character a path cannot.
    pub(crate) fn path_of(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{}.sealed", tag(id)))
    }

    fn key_path(&self) -> PathBuf {
        self.dir.join("store.key")
    }

    fn read_key(path: &Path) -> Result<Option<Vec<u8>>, StoreError> {
        match fs::read(path) {
            Ok(key) if key.len() == KEY_LEN => Ok(Some(key)),
            Ok(mut key) => {
                key.zeroize();
                Err(StoreError(format!(
                    "{} is not a sealing key of ours",
                    path.display()
                )))
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(failed("the sealing key could not be read", error)),
        }
    }

    /// The sealing key, made when there is none: written whole beside its place and linked in without replacing a key
    /// another writer made first, so no one reads half of it.
    fn key(&self) -> Result<Vec<u8>, StoreError> {
        let path = self.key_path();
        if let Some(key) = Self::read_key(&path)? {
            return Ok(key);
        }
        super::private::create_dir(&self.dir)
            .map_err(|error| failed("the account directory", error))?;
        let mut fresh = Key::<Aes256Gcm>::generate();
        let beside = self.dir.join(format!("store.key.{}", unique_suffix()));
        let written = super::private::create_file(&beside)
            .and_then(|mut file| file.write_all(&fresh).and_then(|()| file.sync_all()))
            .and_then(|()| fs::hard_link(&beside, &path));
        let _ = fs::remove_file(&beside);
        let key = fresh.to_vec();
        fresh.zeroize();
        match written {
            Ok(()) => {
                sync_dir(&self.dir);
                Ok(key)
            }
            // Another writer linked its key first: that one is the key, once it is a whole one.
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                let mut ours = key;
                ours.zeroize();
                Self::read_key(&path)?.ok_or_else(|| StoreError("the sealing key vanished".into()))
            }
            Err(error) => {
                let mut ours = key;
                ours.zeroize();
                Err(failed("the sealing key could not be written", error))
            }
        }
    }
}

impl SecretStore for FileStore {
    fn describe(&self) -> &'static str {
        "a sealed file in the host's home"
    }

    fn get(&self, id: &str) -> Result<Option<Vec<u8>>, StoreError> {
        let sealed = match read_over_a_rewrite(&self.path_of(id)) {
            Ok(sealed) => sealed,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(failed("the account could not be read", error)),
        };
        if sealed.len() > MAX_RECORD
            || sealed.len() < MAGIC.len() + NONCE_LEN
            || !sealed.starts_with(MAGIC)
        {
            return Err(StoreError("the account file is not one of ours".into()));
        }
        let mut key = self.key()?;
        let cipher = Aes256Gcm::new_from_slice(&key);
        key.zeroize();
        let cipher = cipher.map_err(|_| StoreError("the sealing key is unusable".into()))?;
        let (nonce, text) = sealed[MAGIC.len()..].split_at(NONCE_LEN);
        let nonce = Nonce::<U12>::try_from(nonce)
            .map_err(|_| StoreError("the account file is damaged".into()))?;
        cipher
            .decrypt(
                &nonce,
                Payload {
                    msg: text,
                    aad: id.as_bytes(),
                },
            )
            .map(Some)
            .map_err(|_| StoreError("the account file does not open with this host's key".into()))
    }

    fn put(&self, id: &str, bytes: &[u8]) -> Result<(), StoreError> {
        let mut key = self.key()?;
        let cipher = Aes256Gcm::new_from_slice(&key);
        key.zeroize();
        let cipher = cipher.map_err(|_| StoreError("the sealing key is unusable".into()))?;
        let nonce = Nonce::<U12>::generate();
        let text = cipher
            .encrypt(
                &nonce,
                Payload {
                    msg: bytes,
                    aad: id.as_bytes(),
                },
            )
            .map_err(|_| StoreError("the account could not be sealed".into()))?;
        let mut sealed = Vec::with_capacity(MAGIC.len() + NONCE_LEN + text.len());
        sealed.extend_from_slice(MAGIC);
        sealed.extend_from_slice(&nonce);
        sealed.extend_from_slice(&text);
        let path = self.path_of(id);
        // The accounts folder is private to its owner and what is made in it takes that, so the file is swapped in by one rename:
        // `get` reads it while it is rewritten.
        crate::replace::write_file_in_folder(&path, &sealed, crate::replace::PRIVATE)
            .map_err(|error| failed("the account could not be written", error))?;
        sync_dir(&self.dir);
        Ok(())
    }

    fn remove(&self, id: &str) -> Result<(), StoreError> {
        match fs::remove_file(self.path_of(id)) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(failed("the account could not be removed", error)),
        }
    }
}

pub(crate) mod lock;
pub(crate) mod outside;

#[cfg(test)]
pub(crate) mod real_store;

#[cfg(test)]
mod write_tests {
    use super::*;
    use crate::replace::proof;

    #[test]
    fn a_sealed_account_is_whole_private_and_keeps_the_mode_it_had() {
        let dir = proof::folder("sealed");
        let store = FileStore::new(dir.join("accounts"));
        store.put("a", b"first").expect("kept");
        store.put("a", b"second").expect("kept");
        assert_eq!(store.get("a").expect("read"), Some(b"second".to_vec()));
        let names = proof::names(&dir.join("accounts"));
        assert!(
            names
                .iter()
                .all(|name| !name.contains(".new") && !name.contains(".tmp")),
            "{names:?}"
        );
        #[cfg(unix)]
        {
            let file = store.path_of("a");
            assert_eq!(proof::mode(&file), 0o600);
            proof::set_mode(&file, 0o640);
            store.put("a", b"third").expect("kept");
            assert_eq!(proof::mode(&file), 0o640);
        }
        let _ = fs::remove_dir_all(&dir);
    }
}
