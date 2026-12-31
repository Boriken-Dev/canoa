//! A login kept in a vault that another library offers through Guácara's kind, under an id of its own.

use std::sync::LazyLock;

use guacara::guacara_api::guatiao::library::{ProviderError, Registry};
use guacara::guacara_api::guatiao::{FromValue, Provider, Schema, ToValue, Value};
use guacara::guacara_api::{
    Holding, Host, Listed, Listing, Looked, Looking, Placed, Placing, ProviderInfo, Reading,
    Removing, SecretProvider, Vaulted, Vaulting, Writing, Written,
};
use guacara_secrets_memory::Memory;
use serde_json::json;

use super::*;
use crate::secrets::catalog::Catalog;
use crate::secrets::vault::Vault;

/// What the other program keeps: every instance reaches the same items, as two computers with one server do.
static KEPT: LazyLock<Memory> = LazyLock::new(Memory::new);

/// Where the other program keeps the vault.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq, Default)]
#[map(default, deny_unknown_fields, crate = ::guacara::guacara_api::guatiao)]
struct StandinSettings {
    #[schema(title = "Address")]
    address: String,
}

/// The other library's provider.
#[derive(Default, Provider)]
#[provider(
    SecretProvider,
    config = StandinSettings,
    id = "standin_vault",
    name = "Stand-in",
    crate = ::guacara::guacara_api::guatiao
)]
struct Standin;

impl TryFrom<StandinSettings> for Standin {
    type Error = ProviderError;

    fn try_from(_settings: StandinSettings) -> Result<Self, ProviderError> {
        Ok(Self)
    }
}

impl SecretProvider for Standin {
    fn describe(&self) -> Result<ProviderInfo, ProviderError> {
        KEPT.describe()
    }

    fn read(&self, request: Reading, host: &dyn Host) -> Result<Value, ProviderError> {
        KEPT.read(request, host)
    }

    fn list(&self, request: Listing, host: &dyn Host) -> Result<Listed, ProviderError> {
        KEPT.list(request, host)
    }

    fn look(&self, request: Looking, host: &dyn Host) -> Result<Looked, ProviderError> {
        KEPT.look(request, host)
    }

    fn write(&self, request: Writing, host: &dyn Host) -> Result<Value, ProviderError> {
        KEPT.write(request, host)
    }

    fn remove(&self, request: Removing, host: &dyn Host) -> Result<Written, ProviderError> {
        KEPT.remove(request, host)
    }

    fn places(&self, request: Placing, host: &dyn Host) -> Result<Placed, ProviderError> {
        KEPT.places(request, host)
    }

    fn vaults(&self, request: Vaulting, host: &dyn Host) -> Result<Vaulted, ProviderError> {
        KEPT.vaults(request, host)
    }

    fn hold(&self, request: Holding, host: &dyn Host) -> Result<Value, ProviderError> {
        KEPT.hold(request, host)
    }
}

guacara::guacara_api::guatiao::local_providers!(
    id = "canoa-standin-vault",
    version = "0",
    providers = [Standin]
);

/// The accounts of the computer `name`, with a home of its own, whose logins are in the other program's vault.
fn computer(dir: &Dir, name: &str) -> Arc<Accounts> {
    let mut registry = Registry::new("canoa", "0");
    registry
        .register_local("standin", library)
        .expect("registered");
    let catalog = Catalog::from_registries(vec![("another program".to_owned(), registry)]);
    let section = json!({"providers": {"shared": {"provider": "guacara-standin_vault"}}});
    let home = dir.0.join(name);
    let vault = Vault::standalone_in(catalog, Some(section), &home, false);
    Accounts::in_vault(home.join("accounts"), vault, "shared")
}

#[test]
fn a_login_is_kept_held_and_renewed_in_a_vault_another_library_offers() {
    let dir = Dir::new("standin");
    let (one, two) = (computer(&dir, "one"), computer(&dir, "two"));
    one.store_login("a", &login("1"), None).expect("stored");
    let kept = two.load("a").expect("read").expect("there");
    assert_eq!(kept.parts["credentials_file"].expose(), "{\"token\":\"1\"}");
    let account = account(AccountKeeping::default());
    let held = begin(&one, &account, "a connection to Claude").expect("held");
    let who = refused(begin(&two, &account, "another"));
    assert!(who.starts_with("a connection to Claude"), "{who}");
    let begun = one.load("a").expect("read").expect("there");
    let from = one.number_of("a", &begun.revision);
    one.renewed(1, "a", &AccountRenewal::new("a", from, 1, login("2")));
    let kept = two.load("a").expect("read").expect("there");
    assert_eq!(kept.parts["credentials_file"].expose(), "{\"token\":\"2\"}");
    drop(held);
    drop(begin(&two, &account, "another").expect("held after"));
}
