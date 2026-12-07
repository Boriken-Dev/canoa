//! What the `assist` service reaches of the host to open the speech providers of canoa.cfg: the person's accounts (a key is read from
//! the account's store each time a provider is made, never kept), the Store's installed programs and the services its types run.
//! It is the same lending `speech/open` and `speech/say` use, so a table that names an `account`, an `offer` or a `service` is
//! opened by `assist/transcribe` and `assist/speak` as it is by the Voice settings.

use alloc::sync::Arc;
use std::path::{Path, PathBuf};

use canoa::speech::SpeechProvider;
use canoa::speech::output::SpeechOutput;
use coqui_acp_api::guatiao::library::Registry;
use serde_json::Value;

use super::speech_offers::Lend;
use super::{Stores, say, speech};
use crate::config::Layers;

/// A provider and the code that has to stay loaded while it lives.
type Lent<P> = (P, Option<Arc<Registry>>);

/// The accounts and the Store a voice backend opens its provider through.
#[derive(Clone)]
pub(crate) struct VoiceReach {
    layers: Layers,
    home: PathBuf,
    stores: Option<Stores>,
}

impl core::fmt::Debug for VoiceReach {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("VoiceReach").finish_non_exhaustive()
    }
}

impl VoiceReach {
    /// The reach of a host whose accounts are in `layers`, their credentials under `home`, and whose Store is `stores`, when it has one.
    pub(crate) fn new(layers: &Layers, home: &Path, stores: Option<&Stores>) -> Self {
        Self {
            layers: layers.clone(),
            home: home.to_path_buf(),
            stores: stores.cloned(),
        }
    }

    fn lend(&self) -> Lend<'_> {
        Lend::from(&self.layers, &self.home, self.stores.as_ref())
    }

    /// The recognizer `table` (a `[speech.NAME]`) describes, its key and service found now.
    ///
    /// # Errors
    ///
    /// Why it cannot be made, in words for the person.
    // typed-boundary: free-form a provider's table is its own settings, which its kind's schema reads
    pub(crate) fn recognizer(
        &self,
        base: &Path,
        table: &Value,
    ) -> Result<Lent<Arc<dyn SpeechProvider>>, String> {
        speech::lent(base, table, &self.lend())
    }

    /// The voice `table` (a `[say.NAME]`) describes, its key found now.
    ///
    /// # Errors
    ///
    /// Why it cannot be made, in words for the person.
    // typed-boundary: free-form a provider's table is its own settings, which its kind's schema reads
    pub(crate) fn voice(
        &self,
        base: &Path,
        table: &Value,
    ) -> Result<Lent<Arc<dyn SpeechOutput>>, String> {
        say::lent(base, table, &self.lend())
    }

    /// The voices the host offers without a `[say.NAME]` of the person's: those of the Store types whose installed program reads
    /// text aloud (Piper) and one for each account a library describes a voice service for, by name.
    // typed-boundary: free-form a provider's table is its own settings, which its kind's schema reads
    pub(crate) fn offered_voices(&self) -> Vec<(String, Value)> {
        let mut tables = say::from_stores(self.stores.as_ref());
        tables.extend(self.lend().account_output_tables());
        tables
    }
}
