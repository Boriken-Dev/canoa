//! The arguments a profile adds to the command line of a program that takes its access when it starts. A harness provider takes
//! no arguments, so they are put after its own as the program is spawned.

use alloc::string::String;
use alloc::vec::Vec;

use coqui_acp_api::guatiao::Secret;
use coqui_acp_api::guatiao::library::{Object, ProviderError};
use coqui_acp_api::{
    FileInfo, HarnessNotice, ProcessSpawner, SecretBytes, SpawnSpec, SpawnedProcess, SpawnerInfo,
};

/// `inner` starting every program with `args` after its own; `inner` itself when there are none.
pub(crate) fn spawner(
    inner: Object<dyn ProcessSpawner>,
    args: &[String],
) -> Object<dyn ProcessSpawner> {
    if args.is_empty() {
        return inner;
    }
    WithArgs {
        args: args.to_vec(),
        inner,
    }
    .into_object()
}

/// A spawner that appends [`Self::args`] to each program's and does all else as the one it wraps.
struct WithArgs {
    args: Vec<String>,
    inner: Object<dyn ProcessSpawner>,
}

impl ProcessSpawner for WithArgs {
    /// What the one this passes its calls to answers: no slot here works without it.
    fn has_slot(&self, slot: canoa::environment::spawner::ProcessSpawnerSlot) -> bool {
        self.inner.has_slot(slot)
    }

    fn notice(&self, notice: HarnessNotice) -> Result<(), ProviderError> {
        self.inner.notice(notice)
    }

    fn describe(&self) -> Result<SpawnerInfo, ProviderError> {
        self.inner.describe()
    }

    fn spawn(&self, mut spec: SpawnSpec) -> Result<Object<dyn SpawnedProcess>, ProviderError> {
        spec.args.extend(self.args.iter().cloned());
        self.inner.spawn(spec)
    }

    fn write_file(
        &self,
        path: &str,
        bytes: Secret<SecretBytes>,
        private: bool,
    ) -> Result<(), ProviderError> {
        self.inner.write_file(path, bytes, private)
    }

    fn read_file(&self, path: &str, max_bytes: u64) -> Result<Secret<SecretBytes>, ProviderError> {
        self.inner.read_file(path, max_bytes)
    }

    fn file_info(&self, path: &str) -> Result<Option<FileInfo>, ProviderError> {
        self.inner.file_info(path)
    }

    fn remove_file(&self, path: &str) -> Result<(), ProviderError> {
        self.inner.remove_file(path)
    }
}
