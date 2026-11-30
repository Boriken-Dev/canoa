//! Containers for Canoa's portal: the `docker` provider of the `instance_controller` kind, which runs each person's host in a
//! container of a Docker or Podman engine, and the client of the engine's HTTP API it is made on.
//!
//! [`library`] is what a Canoa host loads. The provider reads nothing from the machine but what its settings name: the engine's
//! address, the image, and the portal's id. Everything about a person (the container, the volume that holds their home, the key
//! their host is reached with) is in the engine, found again by its name and its labels, so a portal that starts again loses nothing.
#![forbid(unsafe_code)]

extern crate alloc;

pub mod api;
mod docker;
pub mod spec;
#[cfg(feature = "standin")]
pub mod standin;

pub use docker::{API_VERSION, Docker, DockerSettings};

/// The name this crate's library is registered under.
pub const LIBRARY: &str = "canoa-containers";

// What this crate offers as a library the host links: handed to `Registry::register_local`.
coqui_acp_api::guatiao::local_providers!(
    id = "canoa-containers",
    version = env!("CARGO_PKG_VERSION"),
    providers = [Docker]
);
