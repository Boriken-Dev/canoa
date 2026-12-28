//! What `[host.services.asks]` holds: whether sessions are given the tools, and the sizes the service keeps text to.

use canoa::session_service::ServiceHost;
use coqui_acp_api::guatiao::{FromValue, Schema, ToValue};

/// The table of `[host.services.asks]`.
#[derive(ToValue, FromValue, Schema, Debug, Clone, Default, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
pub struct Config {
    /// `false` gives no session the tools while the asks stay readable; left out or `true` gives every session the tools.
    pub tools: Option<bool>,
    /// `false` gives no session a turn of the host's: an answer then reaches the agent only with the result of its next tool call.
    #[map(rename = "continue")]
    pub continue_turns: Option<bool>,
    /// Seconds the person's answers wait for each other, so a few given one after another go in one turn.
    pub together_seconds: Option<u64>,
    /// Seconds after a conversation's latest new ask before the person is told of them, unless its turn ends first.
    pub notice_seconds: Option<u64>,
    /// Seconds before the host tries again a turn that a limit refused.
    pub retry_seconds: Option<u64>,
    /// Milliseconds between the worker's looks at the asks.
    pub tick_ms: Option<u64>,
    /// The language of the fixed words of the turn: `en` (the default) or `es`.
    pub language: Option<String>,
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

    /// The table as a host holds it, the text of a JSON object; absent is the defaults.
    ///
    /// # Errors
    ///
    /// The member that does not fit, or a key the table does not know.
    pub fn from_table(text: Option<&str>) -> Result<Self, String> {
        text.map_or_else(
            || Ok(Self::default()),
            |text| {
                canoa::typed::from_object(text)
                    .map_err(|why| format!("[host.services.{}]: {why}", crate::SERVICE))
            },
        )
    }

    /// Whether sessions are given the tools: every one's, unless `tools` is `false`.
    #[must_use]
    pub fn offers_tools(&self) -> bool {
        self.tools != Some(false)
    }

    /// Whether the host may hand a session a turn.
    #[must_use]
    pub fn continues(&self) -> bool {
        self.continue_turns != Some(false)
    }

    /// Milliseconds answers wait for each other.
    #[must_use]
    pub fn together_ms(&self) -> i64 {
        i64::try_from(self.together_seconds.unwrap_or(5).saturating_mul(1000)).unwrap_or(i64::MAX)
    }

    /// Milliseconds a notice of new asks waits for more of them.
    #[must_use]
    pub fn notice_ms(&self) -> u64 {
        self.notice_seconds.unwrap_or(30).saturating_mul(1000)
    }

    /// Milliseconds before a refused turn is tried again.
    #[must_use]
    pub fn retry_ms(&self) -> i64 {
        i64::try_from(self.retry_seconds.unwrap_or(300).saturating_mul(1000)).unwrap_or(i64::MAX)
    }

    /// Milliseconds between the worker's looks.
    #[must_use]
    pub fn tick(&self) -> u64 {
        self.tick_ms.unwrap_or(1000).max(10)
    }

    /// Whether the fixed words of a turn are Spanish.
    #[must_use]
    pub fn spanish(&self) -> bool {
        self.language.as_deref().is_some_and(|tag| {
            tag.split(['-', '_'])
                .next()
                .is_some_and(|primary| primary.eq_ignore_ascii_case("es"))
        })
    }
}
