//! An agentic-host spawner as the `process_spawner` kind the host starts a harness through.

use coqui_acp_api::guatiao::Secret;
use coqui_acp_api::guatiao::library::{Object, ProviderError};
use coqui_acp_api::{
    FileInfo, HarnessNotice, LinkState, ProcessExit, ProcessSpawner, SecretBytes, SpawnSpec,
    SpawnedProcess, SpawnerInfo, TerminalSize,
};

use crate::convert::convert;

/// Every slot forwarded to the agentic-host spawner it holds, each model converted.
pub(crate) struct SpawnerBridge(pub(crate) Object<dyn agentic_host::ProcessSpawner>);

impl ProcessSpawner for SpawnerBridge {
    fn describe(&self) -> Result<SpawnerInfo, ProviderError> {
        convert(&self.0.describe()?)
    }

    fn spawn(&self, spec: SpawnSpec) -> Result<Object<dyn SpawnedProcess>, ProviderError> {
        let process = self.0.spawn(convert(&spec)?)?;
        Ok(SpawnedProcess::into_object(ProcessBridge(process)))
    }

    fn write_file(
        &self,
        path: &str,
        bytes: Secret<SecretBytes>,
        private: bool,
    ) -> Result<(), ProviderError> {
        self.0.write_file(path, convert(&bytes)?, private)
    }

    fn read_file(&self, path: &str, max_bytes: u64) -> Result<Secret<SecretBytes>, ProviderError> {
        convert(&self.0.read_file(path, max_bytes)?)
    }

    fn file_info(&self, path: &str) -> Result<Option<FileInfo>, ProviderError> {
        self.0.file_info(path)?.as_ref().map(convert).transpose()
    }

    fn remove_file(&self, path: &str) -> Result<(), ProviderError> {
        self.0.remove_file(path)
    }

    fn notice(&self, notice: HarnessNotice) -> Result<(), ProviderError> {
        self.0.notice(convert(&notice)?)
    }
}

struct ProcessBridge(Object<dyn agentic_host::SpawnedProcess>);

impl SpawnedProcess for ProcessBridge {
    fn write(&self, bytes: &[u8]) -> Result<(), ProviderError> {
        self.0.write(bytes)
    }

    fn close_input(&self) -> Result<(), ProviderError> {
        self.0.close_input()
    }

    fn read(&self, dst: &mut [u8], timeout_ms: u64) -> Result<i64, ProviderError> {
        self.0.read(dst, timeout_ms)
    }

    fn read_error(&self, dst: &mut [u8], timeout_ms: u64) -> Result<i64, ProviderError> {
        self.0.read_error(dst, timeout_ms)
    }

    fn resize(&self, size: TerminalSize) -> Result<(), ProviderError> {
        self.0.resize(convert(&size)?)
    }

    fn wait(&self, timeout_ms: u64) -> Result<ProcessExit, ProviderError> {
        convert(&self.0.wait(timeout_ms)?)
    }

    fn kill(&self) -> Result<(), ProviderError> {
        self.0.kill()
    }

    fn link(&self) -> Result<LinkState, ProviderError> {
        convert(&self.0.link()?)
    }
}
