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
use super::speech_rows::ProviderTable;
use super::{Stores, say, speech};
use crate::config::Layers;

/// A provider and the code that has to stay loaded while it lives.
type Lent<P> = (P, Option<Arc<Registry>>);

/// The voices the Store's types make from what is installed now: which types have one, and the table of each as it is when asked.
pub(crate) trait StoreVoices: Send + Sync {
    /// The types that have a voice, installed or not.
    fn names(&self) -> Vec<String>;

    /// Whether the voice of `name` has its program installed now.
    fn installed(&self, name: &str) -> bool;

    /// The table of the voice of `name` made of the copy installed now.
    fn table(&self, name: &str) -> Option<ProviderTable>;
}

/// The Store's own types.
struct HeldVoices(Option<Stores>);

impl StoreVoices for HeldVoices {
    fn names(&self) -> Vec<String> {
        self.0.as_ref().map_or_else(Vec::new, |stores| {
            stores
                .voice_services()
                .into_iter()
                .map(|(name, _)| name)
                .collect()
        })
    }

    fn installed(&self, name: &str) -> bool {
        self.0
            .as_ref()
            .is_some_and(|stores| stores.voice_installed(name))
    }

    fn table(&self, name: &str) -> Option<ProviderTable> {
        let stores = self.0.as_ref()?;
        let (_, provider) = stores
            .voice_services()
            .into_iter()
            .find(|(each, _)| each == name)?;
        say::store_table(stores, name, provider)
    }
}

/// The accounts and the Store a voice backend opens its provider through.
#[derive(Clone)]
pub(crate) struct VoiceReach {
    layers: Layers,
    home: PathBuf,
    stores: Option<Stores>,
    voices: Arc<dyn StoreVoices>,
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
            voices: Arc::new(HeldVoices(stores.cloned())),
        }
    }

    /// The same reach with other Store voices, for tests that install one after the service was made.
    #[cfg(test)]
    pub(crate) fn with_store_voices(mut self, voices: Arc<dyn StoreVoices>) -> Self {
        self.voices = voices;
        self
    }

    /// The Store's voices, which are found when a request needs them: one installed later is spoken with at its next request.
    pub(crate) fn store_voices(&self) -> &Arc<dyn StoreVoices> {
        &self.voices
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

    /// The voice of the Store type `name`, made of the copy installed now.
    ///
    /// # Errors
    ///
    /// Why it cannot be made: it is not installed, or its provider refuses the settings.
    pub(crate) fn store_voice(
        &self,
        base: &Path,
        name: &str,
    ) -> Result<Lent<Arc<dyn SpeechOutput>>, String> {
        let table = self
            .voices
            .table(name)
            .ok_or_else(|| format!("{name} is not installed"))?;
        self.voice(base, &Value::Object(table.into_map()))
    }

    /// The voices the host offers for the accounts a library describes a voice service for, by name. The Store's (Piper) are
    /// [`store_voices`](Self::store_voices): they do not wait on the account's key and follow what is installed.
    // typed-boundary: free-form a provider's table is its own settings, which its kind's schema reads
    pub(crate) fn account_voices(&self) -> Vec<(String, Value)> {
        self.lend().account_output_tables()
    }

    /// As [`account_voices`](Self::account_voices), built from an already-loaded `config` and `registries` without
    /// reloading canoa.cfg or re-hashing extension libraries.
    // typed-boundary: free-form a provider's table is its own settings, which its kind's schema reads
    pub(crate) fn account_voices_of(
        &self,
        config: &crate::config::Config,
        registries: &[Arc<Registry>],
    ) -> Vec<(String, Value)> {
        self.lend()
            .account_output_tables_of(config, Some(registries))
    }
}
