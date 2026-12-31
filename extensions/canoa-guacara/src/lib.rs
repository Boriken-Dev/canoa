//! Guácara's vaults as secret providers of Canoa: each provider of Guácara's kind `guacara_secrets` that a registry has, built in
//! here or loaded by the host, is offered as a `secret_provider`, and an entry of canoa.cfg holds that provider's own settings.
//!
//! Nothing here asks the person: a vault that is locked says so, and the host unlocks it or asks. What Canoa did not put in the vault
//! it changes only where the entry says so. No configuration of Guácara's own is read.
#![forbid(unsafe_code)]
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "paths and locks are std's"
)]

extern crate alloc;

mod lent;
mod login;
mod near;
mod offered;
mod texts;
mod vault;

/// The words of a hold and a watch, as Guácara names them.
pub mod hold {
    pub use guacara::guacara_api::Outcome;
    pub use guacara::guacara_api::hold::*;
}
pub use login::{Login, Trouble};
pub use near::{Nearby, nearby};
pub use offered::{Offered, PLAIN, PREFIX, SWITCHES, Switch, built_in, offered};
pub use texts::SPANISH;
pub use vault::{GuacaraSecrets, close};
