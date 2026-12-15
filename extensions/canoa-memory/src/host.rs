//! What this service decides as a [`MemoryHost`]: the one scope (`person`), the right the agent has in it, who the caller is, what
//! exposes it, the audit log, and what a change shows. The rules of the tools are not here: they are in [`crate::tools`].
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "the clock and locks are std's"
)]

use std::sync::{Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Deserialize;

use crate::files::FileStore;
use crate::model::{Asked, Asking, Diff, Limits, Memory, MemoryHost, Right};

/// The one scope the host is: the person's, in this host's home. One host serves one person.
pub const SCOPE: &str = "person";

/// The source a call whose session the host does not know carries, so what such a call writes is marked.
pub const UNKNOWN_SESSION: &str = "session:unknown";

/// What `[host.services.memory]` holds.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// `false` gives sessions no tools while the memories stay; left out is true.
    pub tools: Option<bool>,
    /// What the agent may do to the person's memories: `write` (applied at once, shown in the session), `ask` (applied once the
    /// person allows it) or `read`. Left out is `write`.
    pub agent: Option<String>,
    /// The limits that differ from their defaults.
    pub limits: Option<Limits>,
}

impl Config {
    /// The configuration `text` (the table as JSON) holds.
    ///
    /// # Errors
    ///
    /// The member that does not fit, or an agent right that is none of the three.
    pub fn parse(text: &str) -> Result<Self, String> {
        let config: Self =
            serde_json::from_str(text).map_err(|why| format!("[host.services.memory]: {why}"))?;
        config.agent_right()?;
        Ok(config)
    }

    /// Whether the service gives sessions its tools.
    #[must_use]
    pub fn offers_tools(&self) -> bool {
        self.tools != Some(false)
    }

    /// The agent's right in the person's scope.
    ///
    /// # Errors
    ///
    /// When `agent` is none of `write`, `ask` and `read`.
    pub fn agent_right(&self) -> Result<Right, String> {
        match self.agent.as_deref() {
            None | Some("write") => Ok(Right::Write),
            Some("ask") => Ok(Right::Ask),
            Some("read") => Ok(Right::Refused),
            Some(other) => Err(format!(
                "[host.services.memory] agent is write, ask or read, not {other:?}"
            )),
        }
    }
}

/// Who calls.
#[derive(Debug, Clone)]
pub enum Caller {
    /// An agent, in the session the host named (none while it does not know it), already exposed to `exposed`; `answer` is the
    /// person's answer to the question this call put, once it has one.
    Agent {
        /// The session.
        session: Option<String>,
        /// What the session has been exposed to.
        exposed: Vec<String>,
        /// The person's answer, when the call is run again after the question.
        answer: Option<Asked>,
    },
    /// The person, acting for themselves.
    Person,
}

/// The host of one call.
#[derive(Debug)]
pub struct ServiceHost {
    store: FileStore,
    right: Right,
    limits: Limits,
    seen: Mutex<Vec<String>>,
    shown: Mutex<Vec<Diff>>,
}

impl ServiceHost {
    /// The host over `store`, as `config` says.
    ///
    /// # Errors
    ///
    /// When the configuration's agent right is not one of the three.
    pub fn new(store: FileStore, config: &Config) -> Result<Self, String> {
        Ok(Self {
            store,
            right: config.agent_right()?,
            limits: config.limits.clone().unwrap_or_default(),
            seen: Mutex::new(Vec::new()),
            shown: Mutex::new(Vec::new()),
        })
    }

    /// The sources this call exposed its caller to, beyond what it already had.
    #[must_use]
    pub fn new_sources(&self) -> Vec<String> {
        self.seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// The changes this call showed.
    #[must_use]
    pub fn shown(&self) -> Vec<Diff> {
        self.shown
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl MemoryHost for ServiceHost {
    type Caller = Caller;

    fn readable_scopes(&self, _caller: &Caller) -> Vec<String> {
        vec![SCOPE.to_owned()]
    }

    fn may_read(&self, _caller: &Caller, _memory: &Memory) -> bool {
        true
    }

    fn right(&self, caller: &Caller, scope: &str) -> Right {
        match (caller, scope) {
            (_, scope) if scope != SCOPE => Right::Refused,
            (Caller::Person, _) => Right::Write,
            (Caller::Agent { .. }, _) => self.right,
        }
    }

    fn ask(&self, caller: &Caller, _asking: &Asking) -> Asked {
        match caller {
            Caller::Agent {
                answer: Some(answer),
                ..
            } => *answer,
            Caller::Agent { answer: None, .. } => Asked::Wait,
            Caller::Person => Asked::Allow,
        }
    }

    fn in_person(&self, caller: &Caller) -> bool {
        matches!(caller, Caller::Person)
    }

    fn exposed(&self, caller: &Caller) -> Vec<String> {
        let mut sources = match caller {
            Caller::Agent {
                session, exposed, ..
            } => {
                let mut all = exposed.clone();
                if session.is_none() {
                    all.push(UNKNOWN_SESSION.to_owned());
                }
                all
            }
            Caller::Person => Vec::new(),
        };
        sources.extend(self.new_sources());
        sources.sort();
        sources.dedup();
        sources
    }

    fn saw_marked(&self, _caller: &Caller, source: &str) {
        let mut seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        if !seen.iter().any(|each| each == source) {
            seen.push(source.to_owned());
        }
    }

    fn by(&self, caller: &Caller) -> String {
        match caller {
            Caller::Agent {
                session: Some(session),
                ..
            } => format!("agent:{session}"),
            Caller::Agent { session: None, .. } => "agent".to_owned(),
            Caller::Person => "person".to_owned(),
        }
    }

    fn resolve_scope(&self, _caller: &Caller, text: &str) -> Option<String> {
        (text == SCOPE).then(|| SCOPE.to_owned())
    }

    fn default_scope(&self, _caller: &Caller) -> String {
        SCOPE.to_owned()
    }

    fn kinds(&self) -> Vec<String> {
        vec!["memory".to_owned()]
    }

    fn forgets(&self, kind: &str) -> bool {
        kind == "memory"
    }

    fn audit(
        &self,
        caller: &Caller,
        action: &str,
        scope: &str,
        target: &str,
    ) -> Result<(), String> {
        let line = serde_json::json!({
            "at_ms": self.now_ms(),
            "action": action,
            "scope": scope,
            "target": target,
            "by": self.by(caller),
        });
        self.store.append_audit(&line.to_string())
    }

    fn diff_path(&self, scope: &str, id: &str) -> String {
        let _ = scope;
        self.store
            .dir()
            .join("current")
            .join(format!("{id}.md"))
            .to_string_lossy()
            .into_owned()
    }

    fn show(&self, _caller: &Caller, item: &Diff) {
        self.shown
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(item.clone());
    }

    fn now_ms(&self) -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| {
                u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
            })
    }

    fn limits(&self) -> Limits {
        self.limits.clone()
    }
}
