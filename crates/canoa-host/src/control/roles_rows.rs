//! The answer of `roles/list`.

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::Value;

use crate::config::Bound;

/// A member of a role: what `member_json` says of it, whether it serves now and, when it cannot, why.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub(super) struct MemberRow {
    #[serde(flatten)]
    pub member: Value,
    pub serving: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why_not: Option<Value>,
}

/// A role as the person's file holds it, and who serves it now.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub(super) struct RoleRow {
    pub name: String,
    pub title: Option<String>,
    /// The strategies, in order: each settles the ties of the one before it.
    pub strategy: Vec<&'static str>,
    pub needs: Vec<String>,
    pub stick: bool,
    pub handover: &'static str,
    pub resume_prompt: Option<String>,
    pub retry_task: bool,
    pub ends_with: Option<String>,
    /// The limits of its runs that are not the default, by their key of `[host.roles.NAME]`.
    pub run_limits: BTreeMap<&'static str, u64>,
    pub serving: Option<String>,
    pub members: Vec<MemberRow>,
    pub nothing_left: Option<Value>,
}

/// `roles/list`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub(super) struct RoleList {
    pub roles: Vec<RoleRow>,
    /// The default and the bounds of each limit of a role's runs, by its key of `[host.roles.NAME]`.
    pub limits: BTreeMap<&'static str, Bound>,
}
