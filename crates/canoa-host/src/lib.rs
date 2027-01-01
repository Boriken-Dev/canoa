#![doc = include_str!("../README.md")]
#![deny(unsafe_code)]

extern crate alloc;

mod accounts;
mod activity;
mod addresses;
mod agent_mark;
mod answers;
pub mod approve;
mod assist;
mod assistant;
mod awake;
mod background;
mod browser_mcp;
mod bundled;
mod child;
pub mod cli;
mod client_tools;
mod closest;
pub mod config;
mod config_store;
#[cfg(unix)]
pub mod container_entry;
mod content;
mod contributions;
pub mod control;
mod daemons;
mod delegate;
mod descriptions;
pub mod disabled;
mod environments;
mod file_viewers;
mod format;
mod forms;
mod free_memory;
mod gateways;
mod generation;
mod harness;
mod history;
pub mod home;
mod host_db;
pub mod host_log;
mod host_turns;
mod inproc;
mod kb_providers;
mod kind;
mod launcher;
mod layers;
#[cfg(test)]
mod layers_tests;
mod limit_notice;
mod limits;
mod local;
#[cfg(test)]
mod log_capture_tests;
mod loopback;
mod makers;
mod mcp_list;
mod model_families;
mod model_scope;
mod named;
pub mod native;
mod network;
mod no_mcp;
mod notify;
pub mod office_addin;
pub mod options;
mod overlay_extensions;
pub mod own;
#[cfg(test)]
mod own_process_tests;
mod pair_run;
mod panel_tabs;
pub mod peers;
pub mod pipe;
mod pools;
#[cfg(all(unix, feature = "portal"))]
pub mod portal;
pub mod portal_link;
pub mod profile;
pub mod provider;
mod reach;
mod replace;
mod roles;
mod run;
mod schedules;
mod scope;
mod scripts;
mod secrets;
pub mod serve;
mod services;
mod session_trace;
mod settings_sections;
mod setup;
mod share;
pub mod shells;
pub mod signals;
mod site;
mod source_settings;
mod sources;
pub mod spawn;
mod speech_scripts;
#[cfg(test)]
mod statics_tests;
pub mod store;
mod stored_secrets;
mod telemetry;
mod terminal;
#[cfg(test)]
mod test_isolation;
#[cfg(test)]
mod test_isolation_guard;
pub mod tool;
mod transport;
mod typescript;
mod usage_log;
mod usage_splice;
mod utc;
mod vendors;
pub mod web;
mod words;
mod worktree;

pub use accounts::ACCOUNT_META;
pub use config::{
    AccountConfig, CACHE_LIFETIMES, Config, ConfigError, ContentConfig, ControlConfig,
    DEFAULT_PRESET, DelegateConfig, ENTRIES, Entry, EntryKind, Extension, ExtensionCheck,
    HarnessOptions, INSTALLED_DIR_VARIABLE, KbConfig, Layers, Listen, Loadout, NativeConfig,
    NetworkRoutes, OpenerConfig, Origin, PoolConfig, Preset, ResolvedLoadout, RouteConfig,
    SecretConfig, Settings, StoreConfig, TransportListen, UnknownLoadout, UnknownPreset, WebConfig,
    WebMode, cache_lifetime_label, cache_lifetime_name, cache_lifetime_named, merge_into,
};
pub use config::{TelemetryConfig, TelemetryExporterConfig};
pub use serve::MAX_MESSAGE_META;
/// The digest of the list of what the host records, which `[host.telemetry] acknowledged` holds once the person has accepted that
/// list; the same as `telemetry/catalog` answers.
#[must_use]
pub fn telemetry_digest() -> String {
    telemetry::catalog::digest()
}
/// The `_meta` key of `initialize` that asks a host for the delegation tools, and that a task's permission request carries
/// with its task id, title and source.
pub const DELEGATE_META: &str = delegate::META;
/// The `_meta` key of `initialize` that asks a host for the `canoa-store` tools (search and inspect the Store).
pub const STORE_META: &str = store::mcp::META;
/// The `_meta` key of `initialize` that asks for the `canoa-kb` tools.
pub const KB_META: &str = canoa_kb::META;
pub use history::EPHEMERAL_META;
pub use home::{Holder, Home, HomeLock, LockError};
pub use kind::{CACHE_META, MODEL_META, REQUIRE_META};
pub use local::{Link, LinkError};
pub use peers::{Peer, PeerState, PeersError};
pub use provider::{HostLine, ProviderError, ProviderOptions, serve_stdio};
pub use secrets::noise_agreement;
pub use serve::{Listening, Local, LocalError, ServeError, ServeOptions, Serving, Stopper};
pub use site::SITE_META;
pub use tool::ToolSpec;
pub use web::{WebError, WebServer, WebStopper};

/// The user's home folder. Every read of it goes through here, so a test process has made its own environment before any code
/// looks for the person's.
pub(crate) fn user_home() -> Option<std::path::PathBuf> {
    isolated();
    std::env::home_dir()
}

/// Under test, makes the process's environment the test's own, once; nothing otherwise. Called before a read of the environment
/// that names a place of the person's, where `user_home` does not already.
#[inline]
pub(crate) fn isolated() {
    #[cfg(test)]
    test_isolation::ensure();
}
