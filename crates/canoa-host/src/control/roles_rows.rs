//! The parameters and answers of `roles/*`.

use std::collections::BTreeMap;

use coqui_acp_api::guatiao::FromValue;
use serde::Serialize;
use serde_json::Value;

use crate::config::Bound;
use crate::roles::MemberInfo;

/// A member that could not serve, with the words that say why and when it may.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(super) struct SkippedRow {
    pub member: String,
    pub why: String,
    pub until: Option<i64>,
    pub allowance: bool,
    pub unavailable: bool,
}

/// Why no member of a role can serve now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(super) struct NoneLeftRow {
    pub message: String,
    pub skipped: Vec<SkippedRow>,
    pub soonest: Option<i64>,
}

/// A member of a role: what [`MemberInfo`] says of it, whether it serves now and, when it cannot, why.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(super) struct MemberRow {
    #[serde(flatten)]
    pub member: MemberInfo,
    pub serving: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why_not: Option<SkippedRow>,
}

/// A role as the person's file holds it, and who serves it now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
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
    pub nothing_left: Option<NoneLeftRow>,
}

/// `roles/list`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(super) struct RoleList {
    pub roles: Vec<RoleRow>,
    /// The default and the bounds of each limit of a role's runs, by its key of `[host.roles.NAME]`.
    pub limits: BTreeMap<&'static str, Bound>,
}

/// What `roles/resolve` takes.
#[derive(FromValue, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(super) struct ResolveParams {
    pub role: Option<String>,
    pub model: Option<String>,
    pub current: Option<String>,
}

/// `roles/resolve`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(super) struct ResolvedReply {
    pub role: String,
    pub member: MemberInfo,
    pub moved: bool,
    pub why: &'static str,
    pub left: Option<String>,
    pub usage_known: bool,
    pub usage_pending: bool,
    pub same_harness: bool,
    pub skipped: Vec<SkippedRow>,
}

/// What `roles/served` takes.
#[derive(FromValue, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(super) struct ServedParams {
    pub entry: Option<String>,
    pub session: Option<String>,
}

/// One end of a recorded role move.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(super) struct MoveEndpoint {
    pub member: String,
    pub entry: String,
    pub session: String,
}

/// One move of a role session between members.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(super) struct MoveRow {
    pub role: String,
    pub from: MoveEndpoint,
    pub to: MoveEndpoint,
}

/// `roles/served`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub(super) struct ServedReply {
    pub turns: Vec<Value>,
    pub moves: Vec<MoveRow>,
}

/// What `roles/bind` takes.
#[derive(FromValue, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(super) struct BindParams {
    pub role: Option<String>,
    pub member: Option<String>,
    pub entry: Option<String>,
    pub session: Option<String>,
    pub cwd: Option<String>,
}

/// `roles/bind`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(super) struct BoundReply {
    pub bound: bool,
}

/// What `roles/continue` takes.
#[derive(FromValue, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(super) struct ContinueParams {
    pub session: Option<String>,
    pub entry: Option<String>,
}

/// `roles/continue`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(super) struct ContinuedReply {
    pub continued: bool,
}

/// What `roles/unbind` takes.
#[derive(FromValue, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(super) struct UnbindParams {
    pub entry: Option<String>,
    pub session: Option<String>,
}

/// `roles/unbind`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(super) struct UnboundReply {
    pub unbound: bool,
}
