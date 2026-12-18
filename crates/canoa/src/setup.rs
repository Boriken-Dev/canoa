//! What must be in place before something starts: a setting of canoa.cfg, a secret in the host's store, a secret store to unlock,
//! an account to sign in, a network route that is usable.
//!
//! A [`Need`] is data. The host asks whether it is met (a check never starts a program or reaches the network) and keeps what
//! depends on it stopped, with the need as the reason, until it is. A daemon an extension declares lists its needs
//! ([`crate::contribution::DaemonDecl::needs`]) and an extension its own ([`crate::contribution::Contribution::needs`]); the host
//! gathers them, with its own, into one setup state a person answers on a screen, with `canoa setup` or on the portal's page.
//! A need's `schema` and `form` are what that screen draws, so nothing is drawn by hand for an extension.
//!
//! The models are plain data, the same in every language.

use alloc::string::String;
use alloc::vec::Vec;

use coqui_acp_api::guatiao::{FromValue, Schema, ToValue, Value};

/// The longest need id.
pub const MAX_ID: usize = 64;

/// The `format` of the string schema of a need that takes a file ([`Need::asking_file`]): JSON Schema's own word for text that
/// stands for bytes.
pub const FILE_FORMAT: &str = "binary";

/// What a need asks for.
#[derive(ToValue, FromValue, Schema, Debug, Clone, Copy, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao, rename_all = "snake_case")]
#[non_exhaustive]
pub enum NeedKind {
    /// A key of canoa.cfg (dotted, as `[ext.proxy]`'s `upstream` is `ext.proxy.upstream`) that holds a value.
    Setting,
    /// A secret of the host's store, by its id.
    Secret,
    /// A secret store that is locked, by its name in `[secrets]`: it is opened with its password.
    Unlock,
    /// An account that is signed out, by its id: the person signs in with the account's own flow.
    SignIn,
    /// A network route, by its name in `[network.routes]` (or `system`, `direct`, or one a provider finds): met when its provider
    /// judges its settings with nothing wrong. It is judged, never opened, and no account is involved: the person fixes it in the
    /// route's own settings.
    Route,
}

/// The schema of a need that takes a file: a string whose `format` says its text stands for bytes.
#[derive(ToValue)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct FileSchema {
    #[map(rename = "type")]
    kind: String,
    format: String,
}

/// Something that must be in place.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq)]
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
    /// The key of canoa.cfg ([`NeedKind::Setting`]), the id of the secret ([`NeedKind::Secret`]), the name of the locked store
    /// ([`NeedKind::Unlock`]) or the id of the account ([`NeedKind::SignIn`]).
    pub target: String,
    /// What stays stopped while it is unmet, as a person is told it (`daemon:proxy`, `service:mail`). A daemon's own needs name it
    /// without this.
    #[map(default)]
    pub blocks: Vec<String>,
    /// Whether what it blocks cannot run without it. A need that is not required may be skipped, and what it blocks stays stopped.
    #[map(default)]
    pub required: bool,
    /// The value it asks for ([`NeedKind::Setting`], [`NeedKind::Secret`]), as a guatiao schema; none is a line of text.
    pub schema: Option<Value>,
    /// How the schema is shown, a guatiao-intake form document.
    pub form: Option<Value>,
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
            blocks: Vec::new(),
            required: false,
            schema: None,
            form: None,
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
            blocks: Vec::new(),
            required: false,
            schema: None,
            form: None,
        }
    }

    /// A need to unlock the secret store `store`, which holds a password.
    #[must_use]
    pub fn unlock(
        id: impl Into<String>,
        title: impl Into<String>,
        store: impl Into<String>,
    ) -> Self {
        Self {
            kind: NeedKind::Unlock,
            ..Self::secret(id, title, store)
        }
    }

    /// A need to sign in the account `account`.
    #[must_use]
    pub fn sign_in(
        id: impl Into<String>,
        title: impl Into<String>,
        account: impl Into<String>,
    ) -> Self {
        Self {
            kind: NeedKind::SignIn,
            ..Self::secret(id, title, account)
        }
    }

    /// A need for the network route `route` to be usable: its provider judges its settings and finds nothing wrong.
    #[must_use]
    pub fn route(
        id: impl Into<String>,
        title: impl Into<String>,
        route: impl Into<String>,
    ) -> Self {
        Self {
            kind: NeedKind::Route,
            ..Self::secret(id, title, route)
        }
    }

    /// This need, with `what` kept stopped while it is unmet.
    #[must_use]
    pub fn blocking(mut self, what: impl Into<String>) -> Self {
        self.blocks.push(what.into());
        self
    }

    /// This need, which what it blocks cannot run without.
    #[must_use]
    pub fn required(mut self) -> Self {
        self.required = true;
        self
    }

    /// This need, asking for a value of `schema` shown by `form`.
    #[must_use]
    pub fn asking(mut self, schema: Value, form: Option<Value>) -> Self {
        self.schema = Some(schema);
        self.form = form;
        self
    }

    /// This need, asking for a file of the person's own device: its schema is a string whose `format` is [`FILE_FORMAT`]. The
    /// application draws a control that picks the file beside the field that takes text, and answers with `file`, the file's bytes
    /// in base64, in place of `value`; the host keeps a text file as its text and any other file as base64.
    #[must_use]
    pub fn asking_file(mut self) -> Self {
        self.schema = FileSchema {
            kind: "string".to_owned(),
            format: FILE_FORMAT.to_owned(),
        }
        .to_value()
        .ok();
        self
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
    fn a_need_names_what_it_asks_for_and_whether_it_is_required() {
        let unlock = Need::unlock("s", "The vault", "work").required();
        assert_eq!(
            (unlock.kind, unlock.target.as_str()),
            (NeedKind::Unlock, "work")
        );
        assert!(unlock.required);
        let sign_in = Need::sign_in("a", "Sign in", "me");
        assert_eq!(sign_in.kind, NeedKind::SignIn);
        assert!(!sign_in.required);
    }

    #[test]
    fn a_need_that_takes_a_file_says_so_in_its_schema() {
        let need = Need::secret("id", "Identity", "identity").asking_file();
        let schema = need.schema.as_ref().expect("a schema");
        let json = serde_json::to_value(guatiao_serde::Serializable::from(schema)).unwrap();
        assert_eq!(json["type"], "string");
        assert_eq!(json["format"], FILE_FORMAT);
        assert!(Need::secret("id", "Identity", "identity").schema.is_none());
    }

    #[test]
    fn a_need_can_name_a_network_route() {
        let route = Need::route("tunnel", "The tunnel", "office").blocking("daemon:proxy/proxy");
        assert_eq!(
            (route.kind, route.target.as_str()),
            (NeedKind::Route, "office")
        );
        assert_eq!(route.problem(), None);
        assert!(Need::route("tunnel", "The tunnel", " ").problem().is_some());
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
