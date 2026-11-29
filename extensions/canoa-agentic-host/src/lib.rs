//! Bohío's remote environments for `[host.environments]`: a Bohío node and a machine reached over the secure shell, each offered
//! by `agentic-host-bohio` on agentic-host's `environment` kind. This machine (`local`) is the host's own and is not here.
#![forbid(unsafe_code)]
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "threads, files and time are std's"
)]

#[cfg(feature = "ssh")]
mod sources;

/// A Bohío node: its programs, files and terminals over the node's authenticated link. The settings are
/// [`agentic_host_bohio::NodeSettings`]: the endpoint, the node's id to expect and the file that holds this client's key.
#[cfg(feature = "node")]
pub mod node {
    /// The name this library is registered under.
    pub const LIBRARY: &str = "agentic-host-bohio-node";

    pub use agentic_host_bohio::node::library;
}

/// A machine reached over the secure shell: programs, SFTP files and terminals. The settings are
/// [`agentic_host_bohio::SshSettings`]; a host or user that `ssh` would read as an option is refused when the environment is made.
#[cfg(feature = "ssh")]
pub mod ssh {
    use agentic_host::Environment;
    use agentic_host::guatiao::Provider;
    use agentic_host_bohio::{Ssh, SshSettings};

    use crate::sources::Sources;

    /// The name this library is registered under.
    pub const LIBRARY: &str = "canoa-agentic-host-ssh";

    /// A machine reached over the secure shell, as an environment.
    #[derive(Provider)]
    #[provider(
        Environment,
        id = "ssh",
        name = "SSH host",
        crate = ::agentic_host::guatiao,
        config = SshSettings
    )]
    pub struct SshEnvironment(Sources);

    impl core::fmt::Debug for SshEnvironment {
        fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
            f.write_str("SshEnvironment")
        }
    }

    impl TryFrom<SshSettings> for SshEnvironment {
        type Error = agentic_host::guatiao::library::ProviderError;

        fn try_from(settings: SshSettings) -> Result<Self, Self::Error> {
            let ssh = Ssh::try_from(settings)?;
            Ok(Self(Sources::remote(&ssh)))
        }
    }

    impl Environment for SshEnvironment {
        fn describe(
            &self,
        ) -> Result<
            agentic_host::environment::EnvironmentInfo,
            agentic_host::guatiao::library::ProviderError,
        > {
            self.0.describe()
        }

        fn spawner(
            &self,
        ) -> Result<
            agentic_host::guatiao::library::Object<dyn agentic_host::ProcessSpawner>,
            agentic_host::guatiao::library::ProviderError,
        > {
            self.0.spawner()
        }

        fn start(
            &self,
            request: agentic_host::model::ExecStart,
        ) -> Result<
            agentic_host::guatiao::library::Object<dyn agentic_host::Process>,
            agentic_host::guatiao::library::ProviderError,
        > {
            self.0.start(request)
        }

        fn open_dir(
            &self,
            path: &str,
        ) -> Result<
            agentic_host::guatiao::library::Object<dyn agentic_host::Directory>,
            agentic_host::guatiao::library::ProviderError,
        > {
            self.0.open_dir(path)
        }

        fn open_terminal(
            &self,
            request: agentic_host::model::TerminalOpen,
        ) -> Result<
            agentic_host::guatiao::library::Object<dyn agentic_host::Terminal>,
            agentic_host::guatiao::library::ProviderError,
        > {
            self.0.open_terminal(request)
        }
    }

    agentic_host::guatiao::local_providers!(
        id = "canoa-agentic-host-ssh",
        version = env!("CARGO_PKG_VERSION"),
        providers = [SshEnvironment]
    );
}
