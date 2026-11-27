//! Bohío's environments as `environment` providers: a Bohío node, a machine reached over the secure shell, and this machine
//! through Bohío's own sources, each offered by `agentic-host-bohio` on agentic-host's kinds.
//!
//! Canoa's `environment` kind ([`canoa::environment`]) and agentic-host's are two kinds of one name with different slots, so
//! [`Shared`] is the adapter: it answers Canoa's kind from any agentic-host environment, maps what the environment says of itself
//! to capabilities, and hands the host a [`coqui_acp_api::ProcessSpawner`] over the environment's own spawner. A provider here
//! is one agentic-host provider and its settings; the host lists it with the others and `[host.environments.NAME]` names it by
//! the provider's id.
#![forbid(unsafe_code)]
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "threads, files and time are std's"
)]

mod convert;
mod shared;
#[cfg(any(feature = "ssh", feature = "native"))]
mod sources;
mod spawner;

pub use shared::Shared;

/// Defines a provider of Canoa's `environment` kind that holds a [`Shared`] and delegates every slot to it.
macro_rules! environment_provider {
    ($(#[$doc:meta])* $name:ident, id = $id:literal, title = $title:literal, config = $config:ty, build = $build:expr) => {
        $(#[$doc])*
        #[derive(Debug, ::coqui_acp_api::guatiao::Provider)]
        #[provider(
            Environment,
            id = $id,
            name = $title,
            crate = ::coqui_acp_api::guatiao,
            config = $config
        )]
        pub struct $name($crate::Shared);

        impl TryFrom<$config> for $name {
            type Error = ::coqui_acp_api::guatiao::library::ProviderError;

            fn try_from(settings: $config) -> Result<Self, Self::Error> {
                let build: fn($config) -> Result<$crate::Shared, Self::Error> = $build;
                build(settings).map(Self)
            }
        }

        impl ::canoa::environment::Environment for $name {
            fn describe(
                &self,
            ) -> Result<::canoa::environment::EnvironmentInfo, ::coqui_acp_api::guatiao::library::ProviderError> {
                self.0.describe()
            }

            fn spawner(
                &self,
            ) -> Result<
                ::coqui_acp_api::guatiao::library::Object<dyn ::coqui_acp_api::ProcessSpawner>,
                ::coqui_acp_api::guatiao::library::ProviderError,
            > {
                self.0.spawner()
            }

            fn read_file(
                &self,
                request: ::canoa::environment::ReadFile,
            ) -> Result<::canoa::environment::FileContent, ::coqui_acp_api::guatiao::library::ProviderError> {
                self.0.read_file(request)
            }

            fn write_file(
                &self,
                request: ::canoa::environment::WriteFile,
            ) -> Result<(), ::coqui_acp_api::guatiao::library::ProviderError> {
                self.0.write_file(request)
            }

            fn list_dir(
                &self,
                request: ::canoa::environment::ListDir,
            ) -> Result<::canoa::environment::Listing, ::coqui_acp_api::guatiao::library::ProviderError> {
                self.0.list_dir(request)
            }

            fn call(
                &self,
                request: ::canoa::environment::Call,
            ) -> Result<::canoa::environment::CallAnswer, ::coqui_acp_api::guatiao::library::ProviderError> {
                self.0.call(request)
            }
        }
    };
}

/// A Bohío node: its programs, files and terminals over the node's authenticated link. The settings are
/// [`agentic_host_bohio::NodeSettings`]: the endpoint, the node's id to expect and the file that holds this client's key.
#[cfg(feature = "node")]
pub mod node {
    use agentic_host_bohio::{Node, NodeSettings};
    use canoa::environment::Environment;

    use crate::Shared;

    /// The name this library is registered under.
    pub const LIBRARY: &str = "canoa-agentic-host-bohio";

    environment_provider!(
        /// A machine reached through a Bohío node.
        BohioNode,
        id = "bohio",
        title = "Bohío node",
        config = NodeSettings,
        build = |settings| Ok(Shared::new(Node::try_from(settings)?))
    );

    coqui_acp_api::guatiao::local_providers!(
        id = "canoa-agentic-host-bohio",
        version = env!("CARGO_PKG_VERSION"),
        providers = [BohioNode]
    );
}

/// A machine reached over the secure shell: programs, SFTP files and terminals. The settings are
/// [`agentic_host_bohio::SshSettings`]; a host or user that `ssh` would read as an option is refused when the environment is made.
#[cfg(feature = "ssh")]
pub mod ssh {
    use agentic_host_bohio::{Ssh, SshSettings};
    use canoa::environment::Environment;

    use crate::Shared;
    use crate::sources::Sources;

    /// The name this library is registered under.
    pub const LIBRARY: &str = "canoa-agentic-host-ssh";

    environment_provider!(
        /// A machine reached over the secure shell.
        SshEnvironment,
        id = "ssh",
        title = "SSH host",
        config = SshSettings,
        build = |settings| {
            let ssh = Ssh::try_from(settings)?;
            Ok(Shared::new(Sources::remote(&ssh)))
        }
    );

    coqui_acp_api::guatiao::local_providers!(
        id = "canoa-agentic-host-ssh",
        version = env!("CARGO_PKG_VERSION"),
        providers = [SshEnvironment]
    );
}

/// This machine through Bohío's native sources: programs in a tree that is always ended, files through directory handles, a
/// pseudo-terminal. The settings are [`agentic_host_bohio::NativeSettings`], every key optional.
#[cfg(feature = "native")]
pub mod native {
    use agentic_host_bohio::{Native, NativeSettings};
    use canoa::environment::Environment;

    use crate::Shared;
    use crate::sources::Sources;

    /// The name this library is registered under.
    pub const LIBRARY: &str = "canoa-agentic-host-native";

    environment_provider!(
        /// This machine, through Bohío's native sources.
        NativeEnvironment,
        id = "native",
        title = "This machine (Bohío)",
        config = NativeSettings,
        build = |settings| {
            let native = Native::try_from(settings)?;
            Ok(Shared::new(Sources::local(&native)))
        }
    );

    coqui_acp_api::guatiao::local_providers!(
        id = "canoa-agentic-host-native",
        version = env!("CARGO_PKG_VERSION"),
        providers = [NativeEnvironment]
    );
}
