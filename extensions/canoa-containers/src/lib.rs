//! Containers for Canoa's portal: the `docker` and `kubernetes` providers of the `instance_controller` kind, which run each person's
//! host in a container of a Docker or Podman engine, or in a pod of a cluster, and the client of the HTTP API they are made on.
//!
//! [`library`] is what a Canoa host loads. A provider reads nothing from the machine but what its settings name: the engine's or the
//! cluster's address, the image, and the portal's id. Everything about a person (the container or pod, the volume or claim that
//! holds their home, the key their host is reached with) is in the engine or cluster, found again by its name and its labels, so a
//! portal that starts again loses nothing.
#![forbid(unsafe_code)]

extern crate alloc;

pub mod api;
mod docker;
#[cfg(feature = "standin")]
pub mod kube_standin;
pub mod kubeconfig;
mod kubernetes;
pub mod pod;
pub mod spec;
#[cfg(feature = "standin")]
pub mod standin;
mod tls;

pub use docker::{API_VERSION, Docker, DockerSettings};
pub use kubernetes::{Kubernetes, KubernetesSettings, RBAC_RULES};

/// The name this crate's library is registered under.
pub const LIBRARY: &str = "canoa-containers";

// What this crate offers as a library the host links: handed to `Registry::register_local`.
coqui_acp_api::guatiao::local_providers!(
    id = "canoa-containers",
    version = env!("CARGO_PKG_VERSION"),
    providers = [Docker, Kubernetes]
);
