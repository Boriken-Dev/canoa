//! The parameters and the rows of the `pools/*` methods.

use coqui_acp_api::guatiao::FromValue;
use serde::Serialize;

/// What `pools/set` takes.
#[derive(FromValue, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(super) struct SetParams {
    /// The pool to make or change.
    pub name: String,
    /// The credential standard its accounts provide.
    pub standard: String,
    /// The accounts, in the order the pool takes them.
    pub accounts: Vec<String>,
    /// `round_robin`, `priority`, `headroom` or `least_recent`; `round_robin` when absent.
    pub strategy: Option<String>,
}

/// What `pools/remove` takes.
#[derive(FromValue, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(super) struct RemoveParams {
    /// The pool to remove.
    pub name: String,
}

/// A limit the client heard of for an account.
#[derive(FromValue, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(super) struct Limited {
    /// The account that was refused.
    pub account: String,
    /// Unix seconds when the refusal said the limit ends.
    pub resets_at: Option<i64>,
}

/// What `pools/turn` takes.
#[derive(FromValue, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(super) struct TurnParams {
    /// The agent entry the session runs on.
    pub entry: String,
    /// What the session was started on: a pool or one account.
    pub account: String,
    /// The model the turn asks for.
    pub model: Option<String>,
    /// The account the session runs on now.
    pub current: Option<String>,
    /// How long ago its last turn ended; absent for one that has not started a turn.
    pub idle_seconds: Option<u64>,
    /// The session's prompt cache: `default`, `off`, `short` or `long`.
    pub lifetime: Option<String>,
    /// What the client heard of a limit.
    pub limited: Option<Vec<Limited>>,
}

/// A pool, as `pools/list` and the entries of a host say it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(super) struct PoolRow {
    pub name: String,
    pub standard: String,
    pub automatic: bool,
    pub accounts: Vec<String>,
}

/// `pools/list`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(super) struct PoolList {
    pub pools: Vec<PoolRow>,
}

/// The pool `pools/set` made.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(super) struct PoolMade {
    pub name: String,
    pub standard: String,
    pub automatic: bool,
    pub accounts: Vec<String>,
    pub strategy: String,
}

/// `pools/set`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(super) struct SetAnswer {
    pub pool: PoolMade,
    /// Whether the host has to start again to use the pool: never, the next session reads the pools for itself.
    pub restart: bool,
}

/// `pools/remove`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(super) struct Removed {
    pub removed: bool,
    pub restart: bool,
}

/// An account of a pool that could not take the turn.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(super) struct SkippedRow {
    pub account: String,
    pub why: String,
}

/// `pools/turn` for a pool: the account that takes the turn.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(super) struct PoolTurn {
    pub pool: String,
    pub account: String,
    pub moved: bool,
    /// `start`, `kept`, `in_turn` or `exhausted`.
    pub why: String,
    pub left: Option<String>,
    pub skipped: Vec<SkippedRow>,
}

/// `pools/turn` for one account, which the host never moves.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(super) struct SingleTurn {
    /// Always null: there is no pool.
    pub pool: Option<String>,
    pub account: String,
    pub moved: bool,
    pub exhausted: bool,
    pub left: Option<String>,
    pub refills_at: Option<i64>,
    /// The entry's other accounts that could take the session, listed only when this one has run out.
    pub alternatives: Vec<String>,
}

/// What `pools/turn` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub(super) enum Turn {
    Pool(PoolTurn),
    Single(SingleTurn),
}
