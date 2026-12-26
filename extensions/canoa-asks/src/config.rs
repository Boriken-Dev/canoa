//! What `[host.services.asks]` holds: whether sessions are given the tools, and the sizes the service keeps text to.

use canoa::session_service::ServiceHost;
use coqui_acp_api::guatiao::{FromValue, Schema, ToValue};

/// The table of `[host.services.asks]`.
#[derive(ToValue, FromValue, Schema, Debug, Clone, Default, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
pub struct Config {
    /// `false` gives no session the tools while the asks stay readable; left out or `true` gives every session the tools.
    pub tools: Option<bool>,
    /// The sizes text is kept to, each by name; a key left out keeps its default.
    #[map(default)]
    pub limits: Limits,
}

/// Each size, as a setting with a default.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
pub struct Limits {
    /// Bytes of a title, a choice's label and `needed_by`.
    #[map(default = 256)]
    pub name_bytes: u64,
    /// Bytes of details, a choice's detail, `meanwhile`, a reason, a thread line and the person's answer.
    #[map(default = 262_144)]
    pub text_bytes: u64,
    /// Choices of one ask.
    #[map(default = 16)]
    pub choices: u64,
    /// References of one ask.
    #[map(default = 16)]
    pub references: u64,
    /// Bytes of one reference.
    #[map(default = 1024)]
    pub reference_bytes: u64,
    /// Open asks of one workspace.
    #[map(default = 1024)]
    pub open_entries: u64,
    /// Asks one `ask_list` answers.
    #[map(default = 50)]
    pub list_results: u64,
    /// Bytes of a list's `words`.
    #[map(default = 4096)]
    pub query_bytes: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            name_bytes: 256,
            text_bytes: 262_144,
            choices: 16,
            references: 16,
            reference_bytes: 1024,
            open_entries: 1024,
            list_results: 50,
            query_bytes: 4096,
        }
    }
}

impl Config {
    /// The configuration the host's table holds.
    ///
    /// # Errors
    ///
    /// The member that does not fit, or a key the table does not know.
    pub fn of(host: &dyn ServiceHost) -> Result<Self, String> {
        host.config_as::<Self>(crate::SERVICE)
    }

    /// Whether sessions are given the tools: every one's, unless `tools` is `false`.
    #[must_use]
    pub fn offers_tools(&self) -> bool {
        self.tools != Some(false)
    }
}
