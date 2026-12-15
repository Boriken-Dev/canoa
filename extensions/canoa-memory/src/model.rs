//! The records the tools work on, the limits, and the two interfaces a host implements: [`MemoryStore`] (where memories are kept)
//! and [`MemoryHost`] (who is asking and what the host decides). The tools' rules are written once, over these two.

use serde::{Deserialize, Serialize};

/// One memory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Memory {
    /// Assigned by the store, never reused.
    pub id: String,
    /// The host's canonical scope.
    pub scope: String,
    /// What it is: `memory` unless the host keeps other kinds.
    pub kind: String,
    /// One line.
    pub title: String,
    /// One line saying what it is for.
    pub summary: Option<String>,
    /// Free words a search uses.
    pub topics: Vec<String>,
    /// What is remembered.
    pub text: String,
    /// 1 for a new memory and one more for each kept change.
    pub revision: u64,
    /// Unix time in milliseconds.
    pub created_ms: u64,
    /// Unix time in milliseconds of the current revision.
    pub updated_ms: u64,
    /// Who made the current revision, as the host names callers.
    pub updated_by: Option<String>,
    /// Its marks: what exposed the writer, sorted by UTF-8 bytes and distinct.
    pub exposures: Vec<String>,
}

impl Memory {
    /// Whether the memory holds any mark.
    #[must_use]
    pub fn exposed(&self) -> bool {
        !self.exposures.is_empty()
    }
}

/// The host's limits; each is its own to raise or lower.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Limits {
    /// Bytes of a kind, title or topic.
    pub name_bytes: usize,
    /// Bytes of a summary.
    pub summary_bytes: usize,
    /// Bytes of a text.
    pub text_bytes: usize,
    /// Topics of one memory.
    pub topics: usize,
    /// Current memories in one scope.
    pub scope_entries: usize,
    /// Prior revisions kept of one memory.
    pub versions: usize,
    /// Proposals waiting in one scope.
    pub proposals: usize,
    /// Memories one search answers.
    pub search_results: usize,
    /// Bytes of a search's `words`.
    pub query_bytes: usize,
    /// Bytes of one mark.
    pub source_bytes: usize,
    /// Bytes of the starting summaries block.
    pub context_bytes: usize,
    /// Characters of a result's JSON before it is cut; none for no bound.
    pub result_chars: Option<usize>,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            name_bytes: 256,
            summary_bytes: 1024,
            text_bytes: 262_144,
            topics: 16,
            scope_entries: 1024,
            versions: 8,
            proposals: 64,
            search_results: 50,
            query_bytes: 4096,
            source_bytes: 128,
            context_bytes: 8192,
            result_chars: None,
        }
    }
}

/// What a caller may do to a scope, as the host decides per call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Right {
    /// Applied at once.
    Write,
    /// Applied once the person allows it, during the call.
    Ask,
    /// Kept for a person to decide later.
    Propose,
    /// Refused as `forbidden`.
    Refused,
}

/// The change a `memory_write` or `memory_forget` shows on the tool call: the memory's `text` only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diff {
    /// The host's path of the memory.
    pub path: String,
    /// The text it replaces; none for a new memory.
    pub old_text: Option<String>,
    /// The new text; empty for a forget.
    pub new_text: String,
}

/// What the person is asked to allow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asking {
    /// The tool: `memory_write` or `memory_forget`.
    pub tool: &'static str,
    /// The memory's scope.
    pub scope: String,
    /// The memory changed or forgotten; none for a new one.
    pub id: Option<String>,
    /// The memory's title (the new one for a write).
    pub title: String,
    /// What is shown: none for a retirement, which changes no text.
    pub diff: Option<Diff>,
}

/// The person's answer to an `ask`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asked {
    /// The person allowed the change.
    Allow,
    /// The person did not (rejected, cancelled, or no answer in time).
    Decline,
    /// The host cannot wait for the answer inside the call: the call is put to the person and run again with their answer.
    Wait,
}

/// A write or forget a host keeps for a person to accept instead of applying it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proposal {
    /// The ID the host assigned.
    pub id: String,
    /// The scope.
    pub scope: String,
    /// The kind.
    pub kind: String,
    /// The memory changed or forgotten; none for a new one.
    pub target: Option<String>,
    /// The revision the change is made from.
    pub base: Option<u64>,
    /// Whether it forgets.
    pub forget: bool,
    /// The title.
    pub title: String,
    /// The summary.
    pub summary: Option<String>,
    /// The topics.
    pub topics: Vec<String>,
    /// The text.
    pub text: String,
    /// The marks its write would have.
    pub exposures: Vec<String>,
    /// Who proposed it.
    pub by: String,
    /// When, in Unix milliseconds.
    pub created_ms: u64,
}

/// Why a store could not do what it was asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreError {
    /// The memory is no longer at the revision named; the revision it is at.
    Stale(u64),
    /// There is no such current memory.
    NotFound,
    /// A bound of the store is reached.
    Full,
    /// The store failed; nothing was done.
    Failed(String),
}

impl core::fmt::Display for StoreError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Stale(revision) => write!(f, "the memory is at revision {revision}"),
            Self::NotFound => f.write_str("there is no such memory"),
            Self::Full => f.write_str("the store is full"),
            Self::Failed(why) => f.write_str(why),
        }
    }
}

impl core::error::Error for StoreError {}

/// Where memories are kept. Every operation reads what it needs afresh and fails closed.
pub trait MemoryStore {
    /// Every current memory of `scopes` that may hold one of `terms` (all of them when there are none): a superset is fine, the
    /// tools filter and rank.
    ///
    /// # Errors
    ///
    /// When the store cannot be read.
    fn candidates(&self, scopes: &[String], terms: &[String]) -> Result<Vec<Memory>, StoreError>;

    /// The current memory `id`, or none.
    ///
    /// # Errors
    ///
    /// When the store cannot be read.
    fn read(&self, id: &str) -> Result<Option<Memory>, StoreError>;

    /// An ID no memory has had.
    ///
    /// # Errors
    ///
    /// When the store cannot make one.
    fn new_id(&self) -> Result<String, StoreError>;

    /// With `expected` none, creates `memory` at revision 1 (refused if its ID exists). With `expected` `r`, replaces the memory
    /// only while it is at `r`, as one atomic step, keeping the replaced revision and dropping the oldest of more than `keep`.
    ///
    /// # Errors
    ///
    /// [`StoreError::Stale`], [`StoreError::NotFound`], [`StoreError::Full`] or a failure.
    fn write(&self, memory: &Memory, expected: Option<u64>, keep: usize) -> Result<(), StoreError>;

    /// Removes the memory and every prior revision while it is at `expected`.
    ///
    /// # Errors
    ///
    /// [`StoreError::Stale`], [`StoreError::NotFound`] or a failure.
    fn forget(&self, id: &str, expected: u64) -> Result<(), StoreError>;

    /// Takes the memory out of the current memories while it is at `expected` and keeps it on record, as `by` and `when` say.
    ///
    /// # Errors
    ///
    /// [`StoreError::Stale`], [`StoreError::NotFound`] or a failure.
    fn retire(&self, id: &str, expected: u64, by: &str, when: u64) -> Result<(), StoreError>;

    /// The prior revisions of the memory, newest first.
    ///
    /// # Errors
    ///
    /// When the store cannot be read.
    fn versions(&self, id: &str) -> Result<Vec<Memory>, StoreError>;

    /// How many current memories `scope` holds.
    ///
    /// # Errors
    ///
    /// When the store cannot be read.
    fn count(&self, scope: &str) -> Result<usize, StoreError>;
}

/// Who is asking, and what the host decides.
pub trait MemoryHost {
    /// Who calls a tool, as the host knows them.
    type Caller;

    /// The scopes the caller reads.
    fn readable_scopes(&self, caller: &Self::Caller) -> Vec<String>;

    /// Whether the caller reads this memory within those scopes (finer rules: compartments, sharing).
    fn may_read(&self, caller: &Self::Caller, memory: &Memory) -> bool;

    /// What the caller may do to `scope`.
    fn right(&self, caller: &Self::Caller, scope: &str) -> Right;

    /// Asks the person to allow the change `asking` describes, or says it cannot wait for them.
    fn ask(&self, caller: &Self::Caller, asking: &Asking) -> Asked;

    /// Whether a person is acting for themselves, so a change clears marks. Never true for an agent.
    fn in_person(&self, caller: &Self::Caller) -> bool;

    /// The caller's exposure sources now.
    fn exposed(&self, caller: &Self::Caller) -> Vec<String>;

    /// Keeps a new source on the caller, for its later writes.
    fn saw_marked(&self, caller: &Self::Caller, source: &str);

    /// The source for having seen memory `id`.
    fn source_of(&self, id: &str) -> String {
        format!("memory:{id}")
    }

    /// How a record names the caller.
    fn by(&self, caller: &Self::Caller) -> String;

    /// The canonical scope of an input, or none for one the host does not know.
    fn resolve_scope(&self, caller: &Self::Caller, text: &str) -> Option<String>;

    /// Where a new memory goes when no scope is given.
    fn default_scope(&self, caller: &Self::Caller) -> String;

    /// The kinds the host keeps; `memory` is always one.
    fn kinds(&self) -> Vec<String>;

    /// Whether a memory of `kind` is forgotten for good (else it is retired).
    fn forgets(&self, kind: &str) -> bool;

    /// Records `action` (`memory.write`, `memory.forget`, `memory.proposed`, `memory.mark_cleared`) on `target` before the act.
    ///
    /// # Errors
    ///
    /// Why it could not be recorded; the call is then refused `failed` and nothing is done.
    fn audit(
        &self,
        caller: &Self::Caller,
        action: &str,
        scope: &str,
        target: &str,
    ) -> Result<(), String>;

    /// How many proposals wait in `scope`; a host that keeps none answers 0.
    fn proposals_waiting(&self, _scope: &str) -> usize {
        0
    }

    /// A new proposal ID. Needed only by a host that answers [`Right::Propose`].
    ///
    /// # Errors
    ///
    /// When the host keeps no proposals.
    fn new_proposal_id(&self) -> Result<String, String> {
        Err("this host keeps no proposals".to_owned())
    }

    /// Keeps a proposal. Needed only by a host that answers [`Right::Propose`].
    ///
    /// # Errors
    ///
    /// Why it could not be kept.
    fn propose(&self, _caller: &Self::Caller, _proposal: Proposal) -> Result<(), String> {
        Err("this host keeps no proposals".to_owned())
    }

    /// The diff item's path for memory `id` of `scope`.
    fn diff_path(&self, scope: &str, id: &str) -> String;

    /// Attaches the diff item to the tool call.
    fn show(&self, caller: &Self::Caller, item: &Diff);

    /// The time, in Unix milliseconds.
    fn now_ms(&self) -> u64;

    /// The limits.
    fn limits(&self) -> Limits;

    /// The fence's element name (`[a-z][a-z0-9-]*`).
    fn fence_name(&self) -> String {
        "memory-data".to_owned()
    }
}
