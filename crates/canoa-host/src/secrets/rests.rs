//! Where the two vaults every host has rest, `system` and `file`: what an entry of `[secrets.providers]` leaves to the host is filled in
//! here, from the host's home, before Guácara's provider opens it.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "files are std's"
)]

use std::fs;
use std::io::{self, Write as _};
use std::path::Path;
use std::sync::OnceLock;

use canoa::secret_provider::LockState;
use coqui_acp_api::guatiao::{Alloc, Value as GuatiaoValue};
use data_encoding::BASE64;
use serde_json::{Map, Value};
use sha2::{Digest as _, Sha256};
use zeroize::{Zeroize as _, Zeroizing};

use super::settings::{FILE, SYSTEM};
use crate::accounts::private;

/// The vault in the home's `secrets` folder, and the key beside it that opens it.
const VAULT: &str = "vault.guacara";
const KEY: &str = "vault.key";
const KEY_LEN: usize = 32;

/// A digest of `text`, as 32 hex digits: a name that holds no character a store or a path reads as structure.
pub(crate) fn tag(text: &str) -> String {
    data_encoding::HEXLOWER.encode(&Sha256::digest(text.as_bytes())[..16])
}

/// The name `home`'s items are filed under in the system's store, so two homes of one user never share one.
pub(crate) fn service_for(home: &Path) -> String {
    format!(
        "{}.{}",
        canoa::brand::ID,
        &tag(&home.to_string_lossy())[..16]
    )
}

/// Fills in what an entry of `provider` with the settings `config` leaves to the host. For a file with no `path` that is the home's
/// own, with the key that opens it, made the first time.
///
/// # Errors
///
/// The key could not be read or made.
// typed-boundary: free-form the provider names its settings
pub(crate) fn fill(
    provider: &str,
    config: &mut Map<String, Value>,
    home: Option<&Path>,
) -> Result<(), String> {
    let own = provider == FILE && !config.contains_key("path");
    place(provider, config, home);
    if let Some(home) = home.filter(|_| own) {
        let key = key(&home.join("secrets"))?;
        config.insert("key".to_owned(), Value::String(key.to_string()));
    }
    Ok(())
}

/// As [`fill`] without the key: what a check of the settings needs, which makes nothing.
// typed-boundary: free-form the provider names its settings
pub(crate) fn place(provider: &str, config: &mut Map<String, Value>, home: Option<&Path>) {
    let own = !config.contains_key("path");
    let mut left = |name: &str, value: Value| {
        config.entry(name).or_insert(value);
    };
    if provider == SYSTEM {
        let service = home.map_or_else(|| format!("{}.secrets", canoa::brand::ID), service_for);
        left("service", Value::String(service));
        left("others", Value::Bool(true));
    } else if provider == FILE
        && let Some(home) = home.filter(|_| own)
    {
        let path = home.join("secrets").join(VAULT);
        left("path", Value::String(path.to_string_lossy().into_owned()));
        left("create", Value::Bool(true));
    }
}

/// The schema of `provider`'s settings as a page shows it: what [`place`] fills in is not asked for.
pub(crate) fn shown(provider: &str, schema: &GuatiaoValue) -> GuatiaoValue {
    let read = serde_json::to_value(guatiao_serde::Serializable::from(schema));
    let Some(mut said) = read.ok().filter(|_| [FILE, SYSTEM].contains(&provider)) else {
        return schema.clone();
    };
    if let Some(required) = said.get_mut("required").and_then(Value::as_array_mut) {
        required.retain(|name| name != "path");
    }
    if let Some(service) = said.pointer_mut("/properties/service") {
        service.as_object_mut().map(|field| field.remove("default"));
    }
    if let Some(others) = said.pointer_mut("/properties/others/default") {
        *others = Value::Bool(true);
    }
    guatiao_serde::adapt::to_value_in(&said, Alloc::rust()).unwrap_or_else(|_| schema.clone())
}

/// The key in `dir` that opens the vault beside it, in base64. It is made when there is none: written whole beside its place and
/// linked in without replacing a key another process made first, so no one reads half of it.
fn key(dir: &Path) -> Result<Zeroizing<String>, String> {
    let failed = |what: &str, error: &io::Error| format!("{what}: {error}");
    let path = dir.join(KEY);
    if let Some(key) = read_key(&path)? {
        return Ok(key);
    }
    private::create_dir(dir).map_err(|error| failed("the folder of secrets", &error))?;
    let mut fresh = [0_u8; KEY_LEN];
    getrandom::fill(&mut fresh).map_err(|error| error.to_string())?;
    let beside = dir.join(format!("{KEY}.{}", coqui_access_kit::secret::identifier()?));
    let written = private::create_file(&beside)
        .and_then(|mut file| file.write_all(&fresh).and_then(|()| file.sync_all()))
        .and_then(|()| fs::hard_link(&beside, &path));
    fresh.zeroize();
    let _ = fs::remove_file(&beside);
    match written {
        Err(error) if error.kind() != io::ErrorKind::AlreadyExists => {
            Err(failed("the vault's key could not be written", &error))
        }
        _ => read_key(&path)?.ok_or_else(|| "the vault's key is gone".to_owned()),
    }
}

fn read_key(path: &Path) -> Result<Option<Zeroizing<String>>, String> {
    match fs::read(path).map(Zeroizing::new) {
        Ok(key) if key.len() == KEY_LEN => Ok(Some(Zeroizing::new(BASE64.encode(&key)))),
        Ok(_) => Err(format!("{} is not a key of a vault", path.display())),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("the vault's key could not be read: {error}")),
    }
}

/// Whether the operating system's store answers on this host, and why when it does not. It is asked once for the process, since a bus
/// that is missing when a host starts as a service stays missing. One that is locked answers.
pub(crate) fn system_store() -> Result<(), String> {
    #[cfg(test)]
    if let Some(named) = NAMED.with(|named| named.borrow().clone()) {
        return named;
    }
    #[cfg(test)]
    crate::test_isolation::ensure();
    /// The store's one answer to this process.
    static ONCE: OnceLock<Result<(), String>> = OnceLock::new();
    ONCE.get_or_init(ask_system).clone()
}

fn ask_system() -> Result<(), String> {
    let catalog = super::catalog::Catalog::built_in();
    let mut config = Map::new();
    place(SYSTEM, &mut config, None);
    let store = catalog.instance(SYSTEM, "|probe", None, &config)?;
    let lock = store
        .lock(super::spawner::spawner(), &crate::reach::host())
        .map_err(|error| error.message().to_owned())?;
    canoa_guacara::close("|probe");
    match lock.state {
        LockState::Unlocked | LockState::Locked => Ok(()),
        _ => Err(format!(
            "the operating system's credential store is not available ({})",
            lock.why.unwrap_or_default()
        )),
    }
}

#[cfg(test)]
std::thread_local! {
    /// What a test says the operating system's store answers on its own thread.
    static NAMED: core::cell::RefCell<Option<Result<(), String>>> = const { core::cell::RefCell::new(None) };
}

/// Makes the operating system's store answer `result` on the calling thread, until the guard drops.
#[cfg(test)]
pub(crate) fn naming_system_store(result: Result<(), String>) -> NamedSystemStore {
    NAMED.with(|named| *named.borrow_mut() = Some(result));
    NamedSystemStore
}

/// Takes the named answer away when it drops.
#[cfg(test)]
pub(crate) struct NamedSystemStore;

#[cfg(test)]
impl Drop for NamedSystemStore {
    fn drop(&mut self) {
        NAMED.with(|named| *named.borrow_mut() = None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_homes_own_vault_has_a_key_beside_it_that_stays_the_same() {
        let dir =
            crate::test_isolation::temp_dir().join(format!("canoa-rests-{}", std::process::id()));
        let filled = || {
            let mut config = Map::new();
            fill(FILE, &mut config, Some(&dir)).expect("filled");
            config
        };
        let first = filled();
        assert_eq!(first["create"], true);
        assert_eq!(first["key"].as_str().map(str::len), Some(44));
        assert_eq!(first, filled());
        // A vault at a place of the person's is opened as the person says.
        let mut own = Map::new();
        own.insert("path".to_owned(), "elsewhere".into());
        fill(FILE, &mut own, Some(&dir)).expect("filled");
        assert_eq!(own.len(), 1);
        fs::remove_dir_all(&dir).expect("removed");
    }

    #[test]
    fn two_homes_have_two_names_in_the_systems_store() {
        let one = service_for(Path::new("/home/a"));
        assert_ne!(one, service_for(Path::new("/home/b")));
        assert!(one.starts_with(canoa::brand::ID));
    }
}
