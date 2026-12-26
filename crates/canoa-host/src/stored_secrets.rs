//! The secrets of the host's store that extensions and settings name by id: a variable an extension gives programs
//! (`{secret:ID}`), a credential a daemon is handed, a route's `password_secret`.
//!
//! A secret is read when it is used (a program starts, a route opens) and never held in a layer, a document, a log or a report:
//! what is kept here for a moment is wiped when it is dropped, and a failure says the id, not the value.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "locks and the clock are std's"
)]

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::time::{Duration, Instant};

use canoa::session_service::ServiceHost;
use zeroize::Zeroizing;

/// How long a secret read from the store is kept before it is read again: the store may be the operating system's, which a program
/// start must not ask for every variable.
const KEEP: Duration = Duration::from_secs(30);

/// The key of the one value a secret of an extension holds.
const KEY: &str = "value";

/// Where the secrets are: the host's store.
pub(crate) trait Book: Send + Sync {
    /// The secret `id`, or `None` when the store holds none.
    fn read(&self, id: &str) -> Result<Option<Zeroizing<String>>, String>;
    /// Stores `value` as the secret `id`.
    fn write(&self, id: &str, value: &str) -> Result<(), String>;

    /// Binds a stored value to the provider about to use it.
    fn check_destination(
        &self,
        _id: &str,
        _destination: &canoa::destination::Destination,
    ) -> Result<(), String> {
        Ok(())
    }
}

static DESTINATIONS: Mutex<()> = Mutex::new(());

impl Book for crate::services::HostServices {
    fn read(&self, id: &str) -> Result<Option<Zeroizing<String>>, String> {
        self.secret(&record(id), KEY)
            .map(|found| found.map(Zeroizing::new))
    }

    fn write(&self, id: &str, value: &str) -> Result<(), String> {
        let _held = DESTINATIONS.lock().unwrap_or_else(PoisonError::into_inner);
        self.put_secret(&record(id), KEY, value)?;
        self.put_secret(&record(id), "destination", "unbound")
    }

    fn check_destination(
        &self,
        id: &str,
        destination: &canoa::destination::Destination,
    ) -> Result<(), String> {
        let _held = DESTINATIONS.lock().unwrap_or_else(PoisonError::into_inner);
        let record = record(id);
        if let Some(note) = self
            .secret(&record, "destination")?
            .filter(|text| text != "unbound")
        {
            let original = serde_json::from_str::<canoa::destination::Destination>(&note)
                .map_err(|why| why.to_string())?;
            if let Some(setting) = canoa::destination::changed(&original, destination) {
                return Err(canoa::destination::refusal(id, setting));
            }
        } else if self.secret(&record, KEY)?.is_some() {
            self.put_secret(
                &record,
                "destination",
                &serde_json::to_string(destination).map_err(|why| why.to_string())?,
            )?;
        }
        Ok(())
    }
}

/// The record of the store a secret is kept in: apart from every account's.
pub(crate) fn record(id: &str) -> String {
    format!("secret:{id}")
}

/// A book that lives in memory, for tests.
#[cfg(test)]
#[derive(Default)]
pub(crate) struct Memory {
    held: Mutex<BTreeMap<String, Zeroizing<String>>>,
}

#[cfg(test)]
impl Memory {
    /// A book holding `secrets`.
    pub(crate) fn of(secrets: &[(&str, &str)]) -> Arc<Self> {
        let book = Self::default();
        for (id, value) in secrets {
            let _ = book.write(id, value);
        }
        Arc::new(book)
    }
}

#[cfg(test)]
impl Book for Memory {
    fn read(&self, id: &str) -> Result<Option<Zeroizing<String>>, String> {
        Ok(self
            .held
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(id)
            .cloned())
    }

    fn write(&self, id: &str, value: &str) -> Result<(), String> {
        self.held
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(id.to_owned(), Zeroizing::new(value.to_owned()));
        Ok(())
    }
}

/// When a secret was read and what the store said.
type Seen = (Instant, Option<Zeroizing<String>>);

/// A book and what it was last asked.
struct Installed {
    book: Arc<dyn Book>,
    seen: Mutex<BTreeMap<String, Seen>>,
}

/// The book the process reads stored secrets through, replaced when a host installs its own.
static BOOK: RwLock<Option<Arc<Installed>>> = RwLock::new(None);

#[cfg(test)]
std::thread_local! {
    /// The book a test names for its own thread, which [`get`] reads before the process's.
    static NAMED: core::cell::RefCell<Option<Arc<Installed>>> = const { core::cell::RefCell::new(None) };
}

/// Makes `book` the secrets of the calling thread's test, until the guard drops.
#[cfg(test)]
pub(crate) fn naming(book: Arc<dyn Book>) -> NamedGuard {
    NAMED.with(|named| *named.borrow_mut() = Some(installed(book)));
    NamedGuard
}

#[cfg(test)]
pub(crate) struct NamedGuard;

#[cfg(test)]
impl Drop for NamedGuard {
    fn drop(&mut self) {
        NAMED.with(|named| *named.borrow_mut() = None);
    }
}

fn installed(book: Arc<dyn Book>) -> Arc<Installed> {
    Arc::new(Installed {
        book,
        seen: Mutex::new(BTreeMap::new()),
    })
}

/// Makes `book` this process's secrets.
pub(crate) fn install(book: Arc<dyn Book>) {
    *BOOK.write().unwrap_or_else(PoisonError::into_inner) = Some(installed(book));
}

fn current() -> Option<Arc<Installed>> {
    #[cfg(test)]
    if let Some(named) = NAMED.with(|named| named.borrow().clone()) {
        return Some(named);
    }
    BOOK.read().unwrap_or_else(PoisonError::into_inner).clone()
}

/// The secret `id`, when this process has a store and it holds one. A store that cannot be read is no secret, with the id in the log.
pub(crate) fn get(id: &str) -> Option<Zeroizing<String>> {
    match read(id) {
        Ok(value) => value,
        Err(why) => {
            tracing::warn!(secret = id, "the secret cannot be read: {why}");
            None
        }
    }
}

/// A route receives a stored value only while its provider and addresses match.
pub(crate) fn for_route(
    id: &str,
    destination: &canoa::destination::Destination,
) -> Option<Zeroizing<String>> {
    let held = current()?;
    held.book.check_destination(id, destination).ok()?;
    get(id)
}

/// Has the next read of `id` ask the store, for a secret that was just written or forgotten.
pub(crate) fn refresh(id: &str) {
    if let Some(held) = current() {
        held.seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(id);
    }
}

/// The secret `id`: `None` when the store holds none (or this process has no store), and the store's words, which hold no value, when
/// it cannot be read (it is locked, or it did not answer). A failure is not remembered.
pub(crate) fn read(id: &str) -> Result<Option<Zeroizing<String>>, String> {
    let Some(held) = current() else {
        return Ok(None);
    };
    {
        let seen = held.seen.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((at, value)) = seen.get(id)
            && at.elapsed() < KEEP
        {
            return Ok(value.clone());
        }
    }
    let value = held.book.read(id)?;
    held.seen
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(id.to_owned(), (Instant::now(), value.clone()));
    Ok(value)
}

/// Makes the secret `id` at random (32 bytes, as hexadecimal) when `book` holds none.
///
/// # Errors
///
/// The store could not be read or written, or the system has no randomness.
pub(crate) fn ensure(book: &dyn Book, id: &str) -> Result<(), String> {
    if book.read(id)?.is_some() {
        return Ok(());
    }
    let mut bytes = Zeroizing::new([0_u8; 32]);
    getrandom::fill(&mut *bytes).map_err(|error| error.to_string())?;
    let text = Zeroizing::new(data_encoding::HEXLOWER.encode(&*bytes));
    book.write(id, &text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_secret_is_made_once_and_is_not_made_again() {
        let book = Memory::of(&[]);
        ensure(&*book, "credential").expect("made");
        let first = book.read("credential").expect("reads").expect("held");
        assert_eq!(first.len(), 64);
        ensure(&*book, "credential").expect("kept");
        assert_eq!(
            book.read("credential")
                .expect("reads")
                .expect("held")
                .as_str(),
            first.as_str()
        );
    }

    #[test]
    fn a_secret_is_read_from_the_named_book_and_a_missing_one_is_none() {
        let book = Memory::of(&[("a", "one")]);
        let _named = naming(book);
        assert_eq!(get("a").as_deref().map(String::as_str), Some("one"));
        assert!(get("missing").is_none());
    }
}
