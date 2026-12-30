//! Vaults that other machines of the local network say they share, as suggestions for a new entry. It is listened for while somebody
//! asks and at no other time, nothing is connected to, and what a stranger says fills in an address and no more.

use core::time::Duration;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use canoa::connection_layer::NearbyVault;
use canoa_guacara::Nearby;

use super::{Vault, lock};

/// How long the network is listened to when nobody says.
const USUAL: Duration = Duration::from_secs(3);
/// The longest it is listened to for one question.
const LONGEST: Duration = Duration::from_secs(10);
/// The most suggestions made of what is heard.
const MOST: usize = 32;

type Heard = Result<Vec<Nearby>, String>;
type Look = Arc<dyn Fn(Duration) -> Heard + Send + Sync>;

/// How the network is listened to, and what the last look heard, for whoever asked while it lasted.
pub(super) struct Search {
    look: Mutex<Look>,
    last: Mutex<Option<(Instant, Heard)>>,
}

impl Default for Search {
    fn default() -> Self {
        // No test listens to the network it runs on.
        let look: Look = if cfg!(test) {
            Arc::new(|_| Err("a test gives what is heard".to_owned()))
        } else {
            Arc::new(canoa_guacara::nearby)
        };
        Self {
            look: Mutex::new(look),
            last: Mutex::new(None),
        }
    }
}

impl Search {
    fn hear(&self, wait: Duration) -> Heard {
        let asked = Instant::now();
        let mut last = lock(&self.last);
        if let Some((ended, heard)) = &*last
            && *ended >= asked
        {
            return heard.clone();
        }
        let look = Arc::clone(&lock(&self.look));
        let heard = look(wait);
        *last = Some((Instant::now(), heard.clone()));
        heard
    }
}

impl Vault {
    /// Whether a machine of the local network can be suggested for an entry of `provider`.
    pub(crate) fn finds_nearby(&self, provider: &str) -> bool {
        self.catalog().address_setting(provider).is_some()
    }

    /// Whether the person has the network looked at each time they set such an entry up.
    pub(crate) fn looks_nearby(&self) -> bool {
        self.settings().look_nearby
    }

    /// The machines that say now that they share vaults and that no entry names yet, listened for as long as `wait` says, at most
    /// ten seconds. Whoever asks while another look lasts is answered what that one hears.
    ///
    /// # Errors
    ///
    /// Why the network could not be listened to.
    pub(crate) fn nearby(&self, wait: Option<Duration>) -> Result<Vec<NearbyVault>, String> {
        let catalog = self.catalog();
        let listed = catalog.list();
        let providers: Vec<(&str, &str)> = listed
            .iter()
            .filter_map(|each| Some((each.id.as_str(), catalog.address_setting(&each.id)?)))
            .collect();
        if providers.is_empty() {
            return Ok(Vec::new());
        }
        let heard = self.search.hear(wait.unwrap_or(USUAL).min(LONGEST))?;
        let settings = self.settings();
        let mut found = Vec::new();
        for near in &heard {
            let Some(address) = near.address() else {
                continue;
            };
            for (provider, setting) in &providers {
                let is_known = settings.entries.values().any(|entry| {
                    let held = entry.config.get(*setting).and_then(|held| held.as_str());
                    entry.provider == *provider && held.is_some_and(|held| near.is_at(held))
                });
                if !is_known {
                    found.push(NearbyVault {
                        provider: (*provider).to_owned(),
                        name: near.name.clone(),
                        settings: BTreeMap::from([((*setting).to_owned(), address.clone())]),
                    });
                }
            }
        }
        found.truncate(MOST);
        Ok(found)
    }

    /// Has `look` say what is heard in place of the network.
    #[cfg(test)]
    pub(crate) fn hears(&self, look: impl Fn(Duration) -> Heard + Send + Sync + 'static) {
        *lock(&self.search.look) = Arc::new(look);
    }
}
