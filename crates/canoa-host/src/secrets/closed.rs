//! What stands for a vault that is not opened in a program an agent started: it says so at every call.

use canoa::reach::HostReach;
use canoa::secret_provider::{Held, Keeping, Lock, Named, Names, ProviderInfo, SecretProvider};
use canoa::status::unavailable;
use coqui_acp_api::ProcessSpawner;
use coqui_acp_api::guatiao::library::{Object, ProviderError};

/// Why nothing is read.
pub(crate) const WHY: &str = "an agent started this command, so it does not ask another program for its vaults: turn on ask_for_agents for this vault to let it";

#[derive(Debug)]
pub(crate) struct Closed;

impl SecretProvider for Closed {
    fn describe(&self) -> Result<ProviderInfo, ProviderError> {
        Err(unavailable(WHY))
    }

    fn names(
        &self,
        _: Object<dyn ProcessSpawner>,
        _reach: &dyn HostReach,
    ) -> Result<Names, ProviderError> {
        Err(unavailable(WHY))
    }

    fn get(
        &self,
        _: Named,
        _: Object<dyn ProcessSpawner>,
        _reach: &dyn HostReach,
    ) -> Result<Held, ProviderError> {
        Err(unavailable(WHY))
    }

    fn put(
        &self,
        _: Keeping,
        _: Object<dyn ProcessSpawner>,
        _reach: &dyn HostReach,
    ) -> Result<(), ProviderError> {
        Err(unavailable(WHY))
    }

    fn forget(
        &self,
        _: Named,
        _: Object<dyn ProcessSpawner>,
        _reach: &dyn HostReach,
    ) -> Result<(), ProviderError> {
        Err(unavailable(WHY))
    }

    fn lock(
        &self,
        _: Object<dyn ProcessSpawner>,
        _reach: &dyn HostReach,
    ) -> Result<Lock, ProviderError> {
        Ok(Lock::unavailable(WHY))
    }
}
