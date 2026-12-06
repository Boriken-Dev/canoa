//! The person's own mail as a Canoa session service: the `mail` provider of the `session_service` kind (the `canoa-mail` MCP
//! server an agent's sessions are given, and the control methods `mail/accounts`, `mail/add`, `mail/test` and `mail/remove`) and
//! the `mail` section of Settings. The mailboxes are opened through the `mail_backend` providers the host loaded.
#![forbid(unsafe_code)]

extern crate alloc;

mod accounts;
#[cfg(test)]
mod accounts_tests;
mod config;
mod forms;
pub mod mail_backend;
mod mailboxes;
mod notifier;
mod service;
#[cfg(test)]
mod service_tests;
mod shapes;
#[cfg(test)]
mod testkit;
mod texts;
mod tool_data;
#[cfg(test)]
mod tool_data_tests;
mod tools;

/// The Spanish words of the Mail page and of the Mail notifier, by language, for a host that answers the notifier's description in the
/// person's language.
#[must_use]
pub fn words() -> canoa::texts::Texts {
    texts::all().clone()
}

pub use notifier::MailNotifier;
pub use service::{MailSection, MailService, library};

/// The name this crate's library is registered under.
pub const LIBRARY: &str = "canoa-mail";
