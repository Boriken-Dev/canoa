//! What must be in place before something starts: a setting of canoa.cfg, or a secret in the host's store.
//!
//! A [`Need`] is data. The host asks whether it is met (a check never starts a program or reaches the network) and keeps what
//! depends on it stopped, with the need as the reason, until it is. A daemon an extension declares lists its needs
//! ([`crate::contribution::DaemonDecl::needs`]).
//!
//! The models are plain data, the same in every language.

use alloc::string::String;
use alloc::vec::Vec;

use coqui_acp_api::guatiao::{FromValue, Schema, ToValue};

/// The longest need id.
pub const MAX_ID: usize = 64;

/// What a need asks for.
#[derive(ToValue, FromValue, Schema, Debug, Clone, Copy, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao, rename_all = "snake_case")]
#[non_exhaustive]
pub enum NeedKind {
    /// A key of canoa.cfg (dotted, as `[ext.proxy]`'s `upstream` is `ext.proxy.upstream`) that holds a value.
    Setting,
    /// A secret of the host's store, by its id.
    Secret,
}

/// Something that must be in place.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct Need {
    /// Its id: 1 to 64 of `a-z`, `0-9`, `_`, `.` and `-`.
    pub id: String,
    /// What a person is told it is.
    pub title: String,
    /// More words on why it is needed.
    pub detail: Option<String>,
    /// What it asks for.
    pub kind: NeedKind,
    /// The key of canoa.cfg ([`NeedKind::Setting`]) or the id of the secret ([`NeedKind::Secret`]).
    pub target: String,
}

impl Need {
    /// A need for the secret `secret`.
    #[must_use]
    pub fn secret(
        id: impl Into<String>,
        title: impl Into<String>,
        secret: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            detail: None,
            kind: NeedKind::Secret,
            target: secret.into(),
        }
    }

    /// A need for a value at `path` of canoa.cfg.
    #[must_use]
    pub fn setting(
        id: impl Into<String>,
        title: impl Into<String>,
        path: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            detail: None,
            kind: NeedKind::Setting,
            target: path.into(),
        }
    }

    /// This need, with `detail` said of it.
    #[must_use]
    pub fn detailed(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// Why this need cannot be used, or `None` when it can.
    #[must_use]
    pub fn problem(&self) -> Option<String> {
        if !word(&self.id, MAX_ID) {
            return Some(alloc::format!(
                "the need {:?} is not 1 to {MAX_ID} of a-z, 0-9, _, . and -",
                self.id
            ));
        }
        if self.title.trim().is_empty() || self.target.trim().is_empty() {
            return Some(alloc::format!(
                "the need {} has no title or target",
                self.id
            ));
        }
        None
    }
}

/// Whether `text` is 1 to `max` of `a-z`, `0-9`, `_`, `.` and `-`.
#[must_use]
pub fn word(text: &str, max: usize) -> bool {
    !text.is_empty()
        && text.len() <= max
        && text.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'_' | b'.' | b'-')
        })
}

/// The ids of `needs` that appear twice.
#[must_use]
pub fn repeated(needs: &[Need]) -> Vec<&str> {
    needs
        .iter()
        .enumerate()
        .filter(|(at, need)| needs[..*at].iter().any(|each| each.id == need.id))
        .map(|(_, need)| need.id.as_str())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_need_has_a_word_for_an_id_a_title_and_a_target() {
        assert_eq!(
            Need::secret("up", "Upstream password", "up_pw").problem(),
            None
        );
        for id in ["", "Up", "a b", &"a".repeat(65)] {
            assert!(Need::secret(id, "T", "x").problem().is_some(), "{id:?}");
        }
        assert!(Need::secret("a", " ", "x").problem().is_some());
        assert!(Need::setting("a", "T", "").problem().is_some());
    }

    #[test]
    fn a_repeated_id_is_found() {
        let needs = [
            Need::secret("a", "A", "x"),
            Need::setting("b", "B", "ext.p.b"),
            Need::secret("a", "A again", "y"),
        ];
        assert_eq!(repeated(&needs), ["a"]);
    }
}
