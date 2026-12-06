//! The rows `history/stores`, `history/sessions`, `history/test`, `history/copy` and `history/delete` answer.

use alloc::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The limits of what the store records, as canoa.cfg holds them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Limits {
    pub record: bool,
    pub max_session_bytes: u64,
    pub max_sessions: usize,
    pub max_total_bytes: u64,
    pub attachment_bytes: u64,
}

/// A place sessions are kept: its entry and what its provider says of itself, and whether it opens.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Place {
    pub name: String,
    pub primary: bool,
    pub provider: String,
    pub enabled: bool,
    pub configured: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub access: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub foreign: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capabilities: Option<Vec<String>>,
    /// `open` or `unavailable`.
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<Option<u64>>,
    /// How many sessions it holds (`null` when it does not say).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sessions: Option<Option<u64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rows: Option<BTreeMap<String, u64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub writable: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notice: Option<String>,
}

/// A provider that could keep sessions.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Offered {
    pub id: String,
    pub title: String,
    pub summary: String,
    pub location: String,
    pub access: String,
    pub foreign: bool,
    pub default: bool,
    pub capabilities: Vec<String>,
    pub dialect: Option<String>,
    pub schema: crate::forms::Doc,
    pub form: crate::forms::Form,
}

/// `history/stores`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Stores {
    pub recording: bool,
    pub writable: bool,
    pub notice: Option<String>,
    pub primary: String,
    pub settings: Limits,
    pub stores: Vec<Place>,
    pub providers: Vec<Offered>,
}

/// `history/test`: the draft worked, or why not.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub(crate) enum Tried {
    Worked {
        ok: bool,
        provider: String,
        created_schema: bool,
        sessions: usize,
        millis: u64,
    },
    Failed {
        ok: bool,
        why: String,
    },
}

/// A session a copy touched.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Copied {
    pub id: String,
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
}

/// `history/copy`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct CopyAnswer {
    pub from: String,
    pub to: String,
    pub dry_run: bool,
    pub imported: Vec<Copied>,
    pub skipped: Vec<Copied>,
    pub failed: Vec<Copied>,
    pub attachment_by_digest: usize,
}

/// A session of `history/sessions`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SessionRow {
    pub id: Option<String>,
    pub entry: Option<String>,
    pub session: Option<String>,
    pub harness: Option<String>,
    pub title: Option<String>,
    pub cwd: Option<String>,
    pub updated: i64,
    pub bytes: i64,
    pub turns: i64,
    pub origin: Option<String>,
}

/// `history/delete`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Deleted {
    pub deleted: Vec<String>,
    pub missing: Vec<String>,
}

/// `history/sessions`: a page of the sessions of a store and where the next page starts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SessionsPage {
    pub sessions: Vec<SessionRow>,
    pub next: Option<String>,
}

/// `history/sql`: what one read-only statement answered.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct SqlAnswer {
    pub dialect: Option<String>,
    pub columns: Vec<String>,
    pub rows: Vec<Value>,
    pub truncated: bool,
}
