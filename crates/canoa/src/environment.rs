//! The `environment` kind: a place an agent works, which is not necessarily the computer the host runs on.
//!
//! The kind is the one `agentic-host` defines, shared with every other host of the family: a machine reached over a link, a
//! container, a virtual machine or a remote host is a provider of it, the ones Canoa carries and the ones an extension adds alike,
//! so Canoa names none of them. This module re-exports it, with the kinds an environment's parts are (programs, files, terminals)
//! and the models those carry, so a provider and the host name one kind.

pub use agentic_host::environment::*;
pub use agentic_host::{
    DirReader, Directory, EnvironmentInfo, ExecSource, File, FilesSource, Process, ProcessSpawner,
    SpawnSpec, SpawnedProcess, SpawnerInfo, Terminal, TerminalSource, unavailable, unsupported,
};
pub use agentic_host::{exec, files, model, path, spawner, terminal, vocab};
