//! A stand-in host for the tests of the layer: what a host hands a layer, with nothing behind it.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

use std::sync::Arc;
use std::time::Duration;

use canoa::connection_layer::{
    Keep, Launch, LayerHost, NearbyVault, Person, Sealing, Started, Unlocking, Vault, VaultError,
};
use serde_json::{Map, Value, json};
use zeroize::Zeroizing;

use crate::tools::Shared;

/// A vault that holds nothing.
#[derive(Default)]
pub(crate) struct Empty;

impl Vault for Empty {
    fn max_wait(&self) -> Duration {
        Duration::from_secs(300)
    }
    fn keeps(&self) -> Vec<Keep> {
        vec![Keep {
            id: "session".to_owned(),
            label: "This session".to_owned(),
        }]
    }
    fn recall(&self, _: &str, _: &str) -> Option<Zeroizing<Vec<u8>>> {
        None
    }
    fn remember(&self, _: Option<&str>, _: &str, _: &[u8], _: &str) -> Result<(), String> {
        Ok(())
    }
    fn end_session(&self, _: &str) {}
    fn list(&self) -> Value {
        json!({"secrets": [], "keeps": []})
    }
    fn providers(&self) -> Value {
        json!({"providers": [], "entries": []})
    }
    fn configure(&self, _: &str, _: Option<Map<String, Value>>) -> Result<(), String> {
        Ok(())
    }
    fn nearby(&self, _: Option<Duration>) -> Result<Vec<NearbyVault>, String> {
        Ok(Vec::new())
    }
    fn look_nearby(&self, _: bool) -> Result<(), String> {
        Ok(())
    }
    fn reveal(&self, _: &str, _: &str) -> Result<Option<Zeroizing<String>>, String> {
        Ok(None)
    }
    fn forget(&self, _: &str, _: &str) -> Result<bool, String> {
        Ok(false)
    }
    fn set_form(&self, provider: &str) -> Result<String, VaultError> {
        Err(VaultError::NotFound(format!(
            "there is no provider entry {provider}"
        )))
    }
    fn set(&self, _: &str, _: &str, _: &[u8], _: &str) -> Result<(), String> {
        Ok(())
    }
    fn unlock(&self, provider: &str) -> Result<Unlocking, VaultError> {
        Err(VaultError::NotFound(format!(
            "{provider} is not a provider entry that can be locked"
        )))
    }
    fn unlock_typed(&self, _: &str, _: &str, _: &str) -> Result<(), String> {
        Ok(())
    }
}

/// A host that binds nothing, keeps nothing and starts nothing; the entries it builds are the host's: HTTP with a bearer, or the stdio
/// bridge with the address and the bearer in its environment.
#[derive(Default)]
pub(crate) struct Standin;

impl LayerHost for Standin {
    fn sealing(&self, _: &str) -> Option<Sealing> {
        None
    }

    fn mcp_entry(&self, name: &str, url: &str, token: &str, http: bool, acp_version: u64) -> Value {
        if http {
            return json!({
                "type": "http", "name": name, "url": url,
                "headers": [{"name": "Authorization", "value": format!("Bearer {token}")}],
            });
        }
        let mut entry = json!({
            "name": name, "command": "canoa", "args": ["mcp-bridge"],
            "env": [{"name": "URL", "value": url}, {"name": "TOKEN", "value": token}],
        });
        if acp_version >= 2 {
            entry["type"] = json!("stdio");
        }
        entry
    }

    fn vault(&self) -> Option<Arc<dyn Vault>> {
        Some(Arc::new(Empty))
    }

    fn person(&self, _: &str) -> Option<Arc<dyn Person>> {
        None
    }

    fn start_process(&self, _: &Launch) -> std::io::Result<Started> {
        Err(std::io::Error::from(std::io::ErrorKind::Unsupported))
    }
}

/// The state every connection of `host` shares.
pub(crate) fn shared_of(host: Standin) -> Arc<Shared> {
    Shared::new(Arc::new(host), Arc::new(Empty))
}
