//! The list of this host's entries at [`super::HOST_INDEX`], written in the configuration file's format (TOML), and the
//! small answer a launcher gives in its place.

use alloc::string::String;
use alloc::vec::Vec;

use guatiao::{FromValue, ToValue};
use serde::{Deserialize, Serialize};

/// What a host says of itself to the page that asks: its id, method and operating system, where the person sits, and each entry
/// as `serve` prints it.
///
/// The portal's introduction carries the same shape as a guatiao value, without the entries' addresses, which the portal gives.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, ToValue, FromValue)]
#[serde(default)]
#[map(default)]
pub struct HostIndex {
    /// The host's peer id.
    pub peer: String,
    /// The proof the host runs.
    pub method: String,
    /// The operating system the host runs on, as Rust names it; absent when the host does not say.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub os: String,
    /// `local` when the person sits at this computer, `remote` when the browser is only the interface.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub web: Option<String>,
    /// Where a page on this computer asks for its key to be accepted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub admit: Option<String>,
    /// The account signed in to the portal that serves the page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
    /// The host's entries, written as the tables `[[entries]]`, after the values above.
    #[serde(default)]
    pub entries: Vec<IndexEntry>,
}

/// One entry of a [`HostIndex`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, ToValue, FromValue)]
#[map(default)]
pub struct IndexEntry {
    /// The entry's name.
    pub name: String,
    /// `agent`, `provider`, `tool` or `control`.
    pub kind: String,
    /// What a page dials; absent for a local entry, and for the portal's socket, where the portal gives it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Set for one of the host's own sources, which has no address.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local: Option<bool>,
    /// The programs the entry needs that the host did not find; absent when none is missing and the entry is not local.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missing: Option<Vec<String>>,
    /// The provider id of a `harness` entry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub harness: Option<String>,
    /// The `transport` provider's id of an entry that listens through one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transport: Option<String>,
    /// The entry's `title`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

impl HostIndex {
    /// The list as the page reads it: TOML, as canoa.cfg is, with the values before the `[[entries]]` tables.
    pub(crate) fn to_cfg(&self) -> Vec<u8> {
        toml::to_string(self).unwrap_or_default().into_bytes()
    }
}

/// What a server that only offers to start a host answers in place of the list: where to ask.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct LauncherIndex {
    /// The path the page `POST`s to.
    pub launcher: String,
}

impl LauncherIndex {
    /// The answer as TOML.
    pub(crate) fn to_cfg(&self) -> Vec<u8> {
        toml::to_string(self).unwrap_or_default().into_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, kind: &str) -> IndexEntry {
        IndexEntry {
            name: name.to_owned(),
            kind: kind.to_owned(),
            ..IndexEntry::default()
        }
    }

    #[test]
    fn the_values_come_before_the_entries_and_read_back() {
        let index = HostIndex {
            peer: "sha256:00".to_owned(),
            method: "noise".to_owned(),
            os: "linux".to_owned(),
            web: Some("local".to_owned()),
            admit: Some("/office/admit".to_owned()),
            user: None,
            entries: vec![
                IndexEntry {
                    url: Some("ws://127.0.0.1:1".to_owned()),
                    harness: Some("claude".to_owned()),
                    title: Some("A \"quoted\" title, with \u{e9}".to_owned()),
                    missing: Some(vec!["claude".to_owned()]),
                    ..entry("a", "agent")
                },
                entry("b", "provider"),
            ],
        };
        let text = String::from_utf8(index.to_cfg()).expect("text");
        assert!(text.find("[[entries]]").unwrap() > text.find("os = ").unwrap());
        assert_eq!(text.matches("[[entries]]").count(), 2);
        assert_eq!(toml::from_str::<HostIndex>(&text).expect("TOML"), index);
    }

    #[test]
    fn an_index_with_no_entries_is_still_a_document() {
        let index = HostIndex {
            peer: "p".to_owned(),
            method: "noise".to_owned(),
            os: "linux".to_owned(),
            ..HostIndex::default()
        };
        let text = String::from_utf8(index.to_cfg()).expect("text");
        assert_eq!(toml::from_str::<HostIndex>(&text).expect("TOML"), index);
    }

    #[test]
    fn the_launcher_names_the_path_to_ask() {
        let text = LauncherIndex {
            launcher: "/office/launch".to_owned(),
        }
        .to_cfg();
        assert_eq!(text, b"launcher = \"/office/launch\"\n");
    }
}
