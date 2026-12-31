//! A process starter that starts nothing and writes nothing, for a reading that must not run the agent's program.

use alloc::sync::Arc;
use core::sync::atomic::{AtomicBool, Ordering};

use canoa::environment::spawner::ProcessSpawnerWrapper;
use coqui_acp_api::guatiao::library::{Object, ProviderError};
use coqui_acp_api::guatiao::{Secret, Status};
use coqui_acp_api::{
    FileInfo, HarnessNotice, ProcessSpawner, SecretBytes, SpawnSpec, SpawnedProcess, SpawnerInfo,
};

/// The files it may read and the notices of the starter it stands before. Every start is refused and remembered, and so is every
/// file written: a provider lays an account's login only for a program it is about to start.
struct NoPrograms {
    inner: Object<dyn ProcessSpawner>,
    asked: Arc<AtomicBool>,
}

/// `inner` with every start and every written file refused, and what turns true once one was asked for.
pub(super) fn no_programs(
    inner: Object<dyn ProcessSpawner>,
) -> (Object<dyn ProcessSpawner>, Arc<AtomicBool>) {
    let asked = Arc::new(AtomicBool::new(false));
    let refusing = NoPrograms {
        inner,
        asked: Arc::clone(&asked),
    };
    (refusing.into_object(), asked)
}

impl NoPrograms {
    fn refused<T>(&self) -> Result<T, ProviderError> {
        self.asked.store(true, Ordering::SeqCst);
        Err(ProviderError::new(
            Status::GUATIAO_ERR_UNSUPPORTED,
            "no program is started for this reading",
        ))
    }
}

impl ProcessSpawnerWrapper for NoPrograms {
    const KNOWS: u32 = 0;

    fn inner(&self) -> &dyn ProcessSpawner {
        &*self.inner
    }

    fn describe(&self) -> Result<SpawnerInfo, ProviderError> {
        self.inner.describe()
    }

    fn spawn(&self, _: SpawnSpec) -> Result<Object<dyn SpawnedProcess>, ProviderError> {
        self.refused()
    }

    fn write_file(&self, _: &str, _: Secret<SecretBytes>, _: bool) -> Result<(), ProviderError> {
        self.refused()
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

    fn notice(&self, notice: HarnessNotice) -> Result<(), ProviderError> {
        self.inner.notice(notice)
    }
}
