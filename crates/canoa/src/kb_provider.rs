//! The `kb_provider` kind: knowledge an agent can search beside the overlays' own, served by an extension (a wiki, a ticket system,
//! a documentation site).
//!
//! The knowledge tools search the files the overlays of a connection ship. A provider of this kind adds a second place to look: it
//! describes itself, answers a search with hits and, when it can, hands back the document one hit names. The knowledge tools ask
//! every provider the connection may use, put its hits beside the overlays' own passages and say which provider each came from.
//!
//! A provider reaches the world through the host's [`HostReach`], never a path of the person's. The models are plain data, the same
//! in every language.

use crate::reach::HostReach;
use alloc::string::String;
use alloc::vec::Vec;

use coqui_acp_api::guatiao::library::ProviderError;
use coqui_acp_api::guatiao::{FromValue, Schema, Status, ToValue};

/// The name of the `kb_provider` kind.
pub const KIND: &str = "kb_provider";

/// The most hits one search asks a provider for.
pub const MAX_LIMIT: u32 = 100;

/// What a provider is, from [`KbProvider::describe`].
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct KbProviderInfo {
    /// The id the provider is found by, and which names its hits: 1 to 32 lower-case letters, digits and `_`.
    pub id: String,
    /// Its name for people.
    pub title: String,
    /// A line saying what it knows.
    pub help: Option<String>,
    /// The overlays whose knowledge it covers, by the names canoa.cfg gives them. Empty: it is global, and every connection that
    /// has any knowledge may search it.
    #[map(default)]
    pub overlays: Vec<String>,
    /// Whether [`KbProvider::read`] answers: a provider that does not is searched only.
    #[map(default)]
    pub reads: bool,
}

impl KbProviderInfo {
    /// A global provider called `id` that searches only.
    #[must_use]
    pub fn new(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            help: None,
            overlays: Vec::new(),
            reads: false,
        }
    }

    /// Why this provider cannot be offered, or `None` when it can.
    #[must_use]
    pub fn problem(&self) -> Option<String> {
        if !is_word(&self.id) {
            return Some(alloc::format!(
                "the knowledge provider id {:?} is not 1 to 32 lower-case letters, digits and _",
                self.id
            ));
        }
        if self.title.trim().is_empty() {
            return Some(alloc::format!(
                "the knowledge provider {:?} has no title",
                self.id
            ));
        }
        if self.overlays.iter().any(|name| name.trim().is_empty()) {
            return Some(alloc::format!(
                "the knowledge provider {:?} names an overlay with no name",
                self.id
            ));
        }
        None
    }

    /// Whether a connection that applies the overlays `applied` may search this provider: it is global, or covers one of them.
    #[must_use]
    pub fn serves<S: AsRef<str>>(&self, applied: &[S]) -> bool {
        self.overlays.is_empty()
            || self
                .overlays
                .iter()
                .any(|name| applied.iter().any(|each| each.as_ref() == name))
    }
}

/// Returns true when `word` is 1 to 32 lower-case ASCII letters, digits or `_`.
#[must_use]
pub fn is_word(word: &str) -> bool {
    !word.is_empty()
        && word.len() <= 32
        && word
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}

/// A search.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct KbSearchRequest {
    /// What the agent looks for, as it wrote it.
    pub query: String,
    /// The most hits to answer (1 to [`MAX_LIMIT`]); more are dropped.
    pub limit: u32,
    /// The overlays the connection applies that this provider covers: all of the connection's when the provider is global. A
    /// provider that holds knowledge of one overlay narrows its search to these.
    #[map(default)]
    pub overlays: Vec<String>,
}

impl KbSearchRequest {
    /// A search for `query` that wants at most `limit` hits.
    #[must_use]
    pub fn new(query: impl Into<String>, limit: u32) -> Self {
        Self {
            query: query.into(),
            limit,
            overlays: Vec::new(),
        }
    }
}

/// One thing a provider found.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct KbHit {
    /// What it is called.
    pub title: String,
    /// The part that matched, as text.
    pub text: String,
    /// What the agent cites or opens it by: an address, an id, a path in the provider's own space. [`KbProvider::read`] takes it.
    pub reference: String,
    /// How well it matches, from 0 (no match) to 1 (the best a search can say); comparable with the scores of other providers' hits.
    pub score: f64,
}

impl KbHit {
    /// A hit called `title`, found in `reference`, whose matching part is `text`, scored `score`.
    #[must_use]
    pub fn new(
        title: impl Into<String>,
        text: impl Into<String>,
        reference: impl Into<String>,
        score: f64,
    ) -> Self {
        Self {
            title: title.into(),
            text: text.into(),
            reference: reference.into(),
            score,
        }
    }
}

/// What a search answers with.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct KbHits {
    /// The hits, best first; at most the request's `limit` are used.
    pub hits: Vec<KbHit>,
    /// Something to tell the agent about the search (a part of the knowledge that was not searched, why there are few hits).
    pub note: Option<String>,
}

impl KbHits {
    /// An answer of `hits` with no note.
    #[must_use]
    pub fn new(hits: Vec<KbHit>) -> Self {
        Self { hits, note: None }
    }
}

/// A document to read.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct KbReadRequest {
    /// The reference of a hit.
    pub reference: String,
}

impl KbReadRequest {
    /// A request for the document `reference` names.
    #[must_use]
    pub fn new(reference: impl Into<String>) -> Self {
        Self {
            reference: reference.into(),
        }
    }
}

/// A document, read.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[non_exhaustive]
pub struct KbDocument {
    /// What it is called.
    pub title: String,
    /// Its text.
    pub text: String,
}

impl KbDocument {
    /// A document called `title` that says `text`.
    #[must_use]
    pub fn new(title: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            text: text.into(),
        }
    }
}

/// Somewhere to search for knowledge.
///
/// `describe` answers the same on every call with nothing run. `read` has a default that says the provider does not read.
#[coqui_acp_api::guatiao::kind(name = "kb_provider", crate = ::coqui_acp_api::guatiao)]
pub trait KbProvider: Send + Sync {
    /// What this provider is and which overlays it covers.
    fn describe(&self) -> Result<KbProviderInfo, ProviderError>;

    /// What the provider finds for `request`. The host asks it once for each search an agent makes and leaves it out of an answer
    /// that errors or takes too long, with a note.
    fn search(
        &self,
        request: KbSearchRequest,
        reach: &dyn HostReach,
    ) -> Result<KbHits, ProviderError>;

    /// The document `request` names. The default: this provider does not read ([`KbProviderInfo::reads`] is false).
    fn read(
        &self,
        request: KbReadRequest,
        reach: &dyn HostReach,
    ) -> Result<KbDocument, ProviderError> {
        let _ = (request, reach);
        Err(ProviderError::new(
            Status::GUATIAO_ERR_UNSUPPORTED,
            "this knowledge provider does not read documents",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_provider_with_a_word_for_an_id_and_a_title_is_usable() {
        assert_eq!(KbProviderInfo::new("wiki", "Team wiki").problem(), None);
        for bad in ["", "Wiki", "my-wiki", &"a".repeat(33)] {
            assert!(
                KbProviderInfo::new(bad, "Wiki").problem().is_some(),
                "{bad:?}"
            );
        }
        assert!(KbProviderInfo::new("wiki", " ").problem().is_some());
        let mut blank = KbProviderInfo::new("wiki", "Wiki");
        blank.overlays = alloc::vec![" ".into()];
        assert!(blank.problem().is_some_and(|why| why.contains("overlay")));
    }

    #[test]
    fn a_global_provider_serves_every_connection_and_a_tied_one_only_its_overlays() {
        let mut info = KbProviderInfo::new("wiki", "Wiki");
        assert!(info.serves::<&str>(&[]));
        assert!(info.serves(&["team"]));
        info.overlays = alloc::vec!["docs".into(), "ops".into()];
        assert!(info.serves(&["team", "ops"]));
        assert!(!info.serves(&["team"]));
        assert!(!info.serves::<&str>(&[]));
    }
}
