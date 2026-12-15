//! The five tools (`memory_search`, `memory_read`, `memory_write`, `memory_forget`, `memory_versions`) with the contract's checks
//! in its order, over a [`MemoryStore`] and a [`MemoryHost`]. Nothing else in the crate decides what a call may do.

#![allow(
    clippy::result_large_err,
    reason = "a refusal is built once, for a call that ends"
)]

use serde_json::Value;

use crate::json::{Json, fence};
use crate::model::{
    Asked, Asking, Diff, Memory, MemoryHost, MemoryStore, Proposal, Right, StoreError,
};
use crate::rank::{Query, rank};
use crate::text::{blank, cut_bytes, first_hidden, is_name};

/// The tools' names, in the order they are listed.
pub const TOOLS: [&str; 5] = [
    "memory_search",
    "memory_read",
    "memory_write",
    "memory_forget",
    "memory_versions",
];

/// A refusal: an error code, the members it carries and a sentence for the agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    /// `invalid`, `hidden_character`, `not_found`, `forbidden`, `stale`, `full`, `declined` or `failed`.
    pub error: &'static str,
    /// Where the input is wrong (`invalid`, `hidden_character`).
    pub at: Option<String>,
    /// The hidden character found (`hidden_character`).
    pub code_point: Option<String>,
    /// The revision the memory is at (`stale`).
    pub revision: Option<u64>,
    /// A sentence for the agent.
    pub message: String,
}

impl Refusal {
    fn new(error: &'static str, message: impl Into<String>) -> Self {
        Self {
            error,
            at: None,
            code_point: None,
            revision: None,
            message: message.into(),
        }
    }

    fn invalid(message: impl Into<String>) -> Self {
        Self::new("invalid", message)
    }

    fn not_found() -> Self {
        Self::new("not_found", "There is no such memory.")
    }

    fn failed(why: &str) -> Self {
        Self::new(
            "failed",
            format!("The store failed, so nothing was done: {why}"),
        )
    }

    /// The refusal as the canonical JSON the tool answers with.
    #[must_use]
    pub fn to_json(&self) -> Json {
        let mut members = vec![("error", Json::str(self.error))];
        if let Some(at) = &self.at {
            members.push(("at", Json::str(at)));
        }
        if let Some(code) = &self.code_point {
            members.push(("code_point", Json::str(code)));
        }
        if let Some(revision) = self.revision {
            members.push(("revision", Json::Int(revision)));
        }
        members.push(("message", Json::str(&self.message)));
        Json::Object(members)
    }
}

/// How a call ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reply {
    /// The fenced result.
    Result(String),
    /// A refusal: one canonical JSON object, not fenced, for a result with `isError`.
    Refused(String),
    /// The change waits for the person: the host could not ask inside the call. Nothing was audited or stored.
    Waiting(Asking),
}

/// A call's refusal or the point it waits at.
enum Stop {
    Refused(Refusal),
    Waiting(Asking),
}

impl From<Refusal> for Stop {
    fn from(refusal: Refusal) -> Self {
        Self::Refused(refusal)
    }
}

type Done = Result<Json, Stop>;

fn from_store(error: StoreError) -> Refusal {
    match error {
        StoreError::Stale(revision) => stale(revision, "saved"),
        StoreError::NotFound => Refusal::not_found(),
        StoreError::Full => Refusal::new(
            "full",
            "This scope is full, so nothing was kept: forget something first.",
        ),
        StoreError::Failed(why) => Refusal::failed(&why),
    }
}

fn stale(revision: u64, what: &str) -> Refusal {
    let mut refusal = Refusal::new(
        "stale",
        format!(
            "The memory changed since it was read, so nothing was {what}: it is at revision {revision}. Read it again and make the \
             change from what it holds now."
        ),
    );
    refusal.revision = Some(revision);
    refusal
}

/// The kind of value a property of a tool's input may hold.
#[derive(Clone, Copy)]
enum Kind {
    Text,
    TextOrNull,
    Texts,
    Revision,
}

/// A tool's input properties: `(name, kind, required)`.
fn schema(tool: &str) -> &'static [(&'static str, Kind, bool)] {
    use Kind::{Revision, Text, TextOrNull, Texts};
    match tool {
        "memory_search" => &[
            ("words", Text, false),
            ("kind", Text, false),
            ("topics", Texts, false),
            ("title", Text, false),
            ("scope", Text, false),
        ],
        "memory_read" | "memory_versions" => &[("id", Text, true)],
        "memory_write" => &[
            ("id", Text, false),
            ("revision", Revision, false),
            ("scope", Text, false),
            ("kind", Text, false),
            ("title", Text, true),
            ("summary", TextOrNull, false),
            ("topics", Texts, false),
            ("text", Text, true),
        ],
        _ => &[("id", Text, true), ("revision", Revision, true)],
    }
}

// typed-boundary: free-form an agent's tool arguments are checked member by member against the tool's schema, so each refusal names its input
fn fits(kind: Kind, value: &Value) -> bool {
    match kind {
        Kind::Text => value.is_string(),
        Kind::TextOrNull => value.is_string() || value.is_null(),
        Kind::Texts => value
            .as_array()
            .is_some_and(|items| items.iter().all(Value::is_string)),
        Kind::Revision => value.as_u64().is_some_and(|n| n >= 1),
    }
}

// typed-boundary: free-form an agent's tool arguments are checked member by member against the tool's schema, so each refusal names its input
/// The input against its schema: an object that names only the tool's properties, each of its type, with every required one.
fn check_input<'a>(
    tool: &str,
    args: &'a Value,
) -> Result<&'a serde_json::Map<String, Value>, Refusal> {
    let Some(object) = args.as_object() else {
        return Err(Refusal::invalid("The input is an object."));
    };
    let properties = schema(tool);
    for key in object.keys() {
        if !properties.iter().any(|(name, _, _)| name == key) {
            let mut refusal = Refusal::invalid(format!("input.{key} is not a property of {tool}."));
            refusal.at = Some(format!("input.{key}"));
            return Err(refusal);
        }
    }
    for (name, _, required) in properties {
        if *required && !object.contains_key(*name) {
            let mut refusal = Refusal::invalid(format!("input.{name} is required."));
            refusal.at = Some(format!("input.{name}"));
            return Err(refusal);
        }
    }
    for (name, kind, _) in properties {
        if let Some(value) = object.get(*name)
            && !fits(*kind, value)
        {
            let mut refusal = Refusal::invalid(format!("input.{name} has the wrong type."));
            refusal.at = Some(format!("input.{name}"));
            return Err(refusal);
        }
    }
    Ok(object)
}

// typed-boundary: free-form an agent's tool arguments are checked member by member against the tool's schema, so each refusal names its input
fn text_of<'a>(object: &'a serde_json::Map<String, Value>, key: &str) -> Option<&'a str> {
    object.get(key).and_then(Value::as_str)
}

// typed-boundary: free-form an agent's tool arguments are checked member by member against the tool's schema, so each refusal names its input
fn texts_of(object: &serde_json::Map<String, Value>, key: &str) -> Vec<String> {
    object
        .get(key)
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

// typed-boundary: free-form an agent's tool arguments are checked member by member against the tool's schema, so each refusal names its input
/// The first hidden character of a `memory_write` input, fields in the contract's order whatever order the object lists them in.
#[must_use]
pub fn hidden_in(object: &serde_json::Map<String, Value>) -> Option<Refusal> {
    let mut fields: Vec<(String, &str)> = Vec::new();
    for key in ["id", "scope", "kind", "title", "summary"] {
        if let Some(text) = text_of(object, key) {
            fields.push((format!("input.{key}"), text));
        }
    }
    if let Some(topics) = object.get("topics").and_then(Value::as_array) {
        for (index, topic) in topics.iter().enumerate() {
            if let Some(text) = topic.as_str() {
                fields.push((format!("input.topics[{index}]"), text));
            }
        }
    }
    if let Some(text) = text_of(object, "text") {
        fields.push(("input.text".to_owned(), text));
    }
    for (at, text) in fields {
        if let Some(code) = first_hidden(text) {
            let point = format!("U+{code:04X}");
            let mut refusal = Refusal::new(
                "hidden_character",
                format!("{at} holds a hidden character ({point}); write it without one"),
            );
            refusal.at = Some(at);
            refusal.code_point = Some(point);
            return Some(refusal);
        }
    }
    None
}

/// The tools over a store and a host.
#[derive(Debug)]
pub struct Tools<'a, S, H> {
    store: &'a S,
    host: &'a H,
}

impl<'a, S: MemoryStore, H: MemoryHost> Tools<'a, S, H> {
    /// The tools over `store`, deciding by `host`.
    #[must_use]
    pub fn new(store: &'a S, host: &'a H) -> Self {
        Self { store, host }
    }

    // typed-boundary: free-form an agent's tool arguments are checked member by member against the tool's schema, so each refusal names its input
    /// Runs the tool `tool` with `arguments` for `caller`.
    pub fn call(&self, caller: &H::Caller, tool: &str, arguments: &Value) -> Reply {
        let done = if TOOLS.contains(&tool) {
            check_input(tool, arguments)
                .map_err(Stop::from)
                .and_then(|object| match tool {
                    "memory_search" => self.search(caller, object),
                    "memory_read" => self.read(caller, object),
                    "memory_write" => self.write(caller, object),
                    "memory_forget" => self.forget(caller, object),
                    _ => self.versions(caller, object),
                })
        } else {
            Err(Stop::Refused(Refusal::invalid(format!(
                "There is no tool {tool}."
            ))))
        };
        match done {
            Ok(value) => Reply::Result(fence(
                &self.host.fence_name(),
                tool,
                &value,
                self.host.limits().result_chars,
            )),
            Err(Stop::Refused(refusal)) => Reply::Refused(refusal.to_json().canonical()),
            Err(Stop::Waiting(asking)) => Reply::Waiting(asking),
        }
    }

    /// The source a caller is exposed to by having been shown memory `id`, cut to the limit.
    fn source(&self, id: &str) -> String {
        cut_bytes(&self.host.source_of(id), self.host.limits().source_bytes).to_owned()
    }

    /// Exposes the caller to each marked memory among `shown`.
    fn saw<'m>(&self, caller: &H::Caller, shown: impl IntoIterator<Item = &'m Memory>) {
        for memory in shown {
            if memory.exposed() {
                self.host.saw_marked(caller, &self.source(&memory.id));
            }
        }
    }

    fn readable(&self, caller: &H::Caller, memory: &Memory) -> bool {
        self.host.readable_scopes(caller).contains(&memory.scope)
            && self.host.may_read(caller, memory)
    }

    /// The current memory `id` as `memory_read` finds it: absent, not current and unreadable all answer `not_found`.
    fn find(&self, caller: &H::Caller, id: &str) -> Result<Memory, Refusal> {
        match self.store.read(id).map_err(from_store)? {
            Some(memory) if self.readable(caller, &memory) => Ok(memory),
            _ => Err(Refusal::not_found()),
        }
    }

    // typed-boundary: free-form an agent's tool arguments are checked member by member against the tool's schema, so each refusal names its input
    fn search(&self, caller: &H::Caller, object: &serde_json::Map<String, Value>) -> Done {
        let limits = self.host.limits();
        let words = text_of(object, "words");
        if words.is_some_and(|words| words.len() > limits.query_bytes) {
            return Err(Refusal::invalid(format!(
                "A search asks for at most {} bytes.",
                limits.query_bytes
            ))
            .into());
        }
        let mut query = Query {
            words: words.map(str::to_owned),
            kind: text_of(object, "kind").map(str::to_owned),
            topics: texts_of(object, "topics"),
            title: text_of(object, "title").map(str::to_owned),
            scope: None,
        };
        if let Some(scope) = text_of(object, "scope") {
            let resolved = self
                .host
                .resolve_scope(caller, scope)
                .ok_or_else(|| Refusal::invalid("There is no such scope."))?;
            query.scope = Some(resolved);
        }
        let mut scopes = self.host.readable_scopes(caller);
        if let Some(scope) = &query.scope {
            scopes.retain(|each| each == scope);
        }
        let candidates: Vec<Memory> = self
            .store
            .candidates(&scopes, &query.terms())
            .map_err(from_store)?
            .into_iter()
            .filter(|memory| scopes.contains(&memory.scope) && self.host.may_read(caller, memory))
            .collect();
        let ranked = rank(&candidates, &query);
        let hits = &ranked[..ranked.len().min(limits.search_results)];
        self.saw(caller, hits.iter().copied());
        let rows = hits
            .iter()
            .map(|m| {
                Json::Object(vec![
                    ("id", Json::str(&m.id)),
                    ("scope", Json::str(&m.scope)),
                    ("kind", Json::str(&m.kind)),
                    ("title", Json::str(&m.title)),
                    ("summary", Json::opt(m.summary.as_deref())),
                    ("topics", Json::strings(&m.topics)),
                    ("revision", Json::Int(m.revision)),
                    ("updated_ms", Json::Int(m.updated_ms)),
                    ("exposed", Json::Bool(m.exposed())),
                ])
            })
            .collect();
        Ok(Json::Object(vec![
            ("memories", Json::Array(rows)),
            ("total", Json::Int(ranked.len() as u64)),
        ]))
    }

    // typed-boundary: free-form an agent's tool arguments are checked member by member against the tool's schema, so each refusal names its input
    fn read(&self, caller: &H::Caller, object: &serde_json::Map<String, Value>) -> Done {
        let memory = self.find(caller, text_of(object, "id").unwrap_or_default())?;
        self.saw(caller, [&memory]);
        Ok(record_json(&memory))
    }

    // typed-boundary: free-form an agent's tool arguments are checked member by member against the tool's schema, so each refusal names its input
    fn versions(&self, caller: &H::Caller, object: &serde_json::Map<String, Value>) -> Done {
        let memory = self.find(caller, text_of(object, "id").unwrap_or_default())?;
        let prior = self.store.versions(&memory.id).map_err(from_store)?;
        self.saw(caller, [&memory]);
        self.saw(caller, &prior);
        let rows = prior
            .iter()
            .map(|v| {
                Json::Object(vec![
                    ("revision", Json::Int(v.revision)),
                    ("title", Json::str(&v.title)),
                    ("summary", Json::opt(v.summary.as_deref())),
                    ("topics", Json::strings(&v.topics)),
                    ("text", Json::str(&v.text)),
                    ("updated_ms", Json::Int(v.updated_ms)),
                    ("updated_by", Json::opt(v.updated_by.as_deref())),
                    ("exposed", Json::Bool(v.exposed())),
                    ("exposures", Json::strings(&v.exposures)),
                ])
            })
            .collect();
        Ok(Json::Object(vec![
            ("id", Json::str(&memory.id)),
            ("revision", Json::Int(memory.revision)),
            ("versions", Json::Array(rows)),
        ]))
    }

    /// The marks a change by the caller carries: the caller's sources, and, unless a person acts for themselves, those the memory
    /// already held. Sorted by UTF-8 bytes and distinct.
    fn marks(&self, caller: &H::Caller, held: &[String]) -> Vec<String> {
        let mut marks = self.host.exposed(caller);
        if !self.host.in_person(caller) {
            marks.extend(held.iter().cloned());
        }
        marks.sort();
        marks.dedup();
        marks
    }

    fn check_record(
        &self,
        kind: &str,
        title: &str,
        summary: Option<&str>,
        topics: &[String],
        text: &str,
    ) -> Result<(), Refusal> {
        let limits = self.host.limits();
        let kinds = self.host.kinds();
        if !kinds.iter().any(|each| each == kind) {
            return Err(Refusal::invalid(format!(
                "A kind is one of {}.",
                kinds.join(", ")
            )));
        }
        if !is_name(title, limits.name_bytes) {
            return Err(Refusal::invalid(format!(
                "A title is one line of 1 to {} bytes.",
                limits.name_bytes
            )));
        }
        if summary.is_some_and(|summary| !is_name(summary, limits.summary_bytes)) {
            return Err(Refusal::invalid(format!(
                "A summary is one line of 1 to {} bytes.",
                limits.summary_bytes
            )));
        }
        if topics.len() > limits.topics || !topics.iter().all(|t| is_name(t, limits.name_bytes)) {
            return Err(Refusal::invalid("Topics are names in bounds."));
        }
        if blank(text) || text.len() > limits.text_bytes || text.contains('\0') {
            return Err(Refusal::invalid(format!(
                "A text is 1 to {} bytes.",
                limits.text_bytes
            )));
        }
        Ok(())
    }

    fn audit(
        &self,
        caller: &H::Caller,
        action: &str,
        scope: &str,
        target: &str,
    ) -> Result<(), Refusal> {
        self.host
            .audit(caller, action, scope, target)
            .map_err(|why| {
                Refusal::new(
                    "failed",
                    format!("The change could not be audited, so it was not made: {why}"),
                )
            })
    }

    /// With the right `ask`: shows the change and asks the person, who may answer now or later.
    fn ask(&self, caller: &H::Caller, asking: Asking) -> Result<(), Stop> {
        if let Some(item) = &asking.diff {
            self.host.show(caller, item);
        }
        match self.host.ask(caller, &asking) {
            Asked::Allow => Ok(()),
            Asked::Decline => Err(Refusal::new(
                "declined",
                "The person declined the change; nothing was done.",
            )
            .into()),
            Asked::Wait => Err(Stop::Waiting(asking)),
        }
    }

    fn room_for_proposal(&self, scope: &str) -> Result<(), Refusal> {
        if self.host.proposals_waiting(scope) >= self.host.limits().proposals {
            return Err(Refusal::new(
                "full",
                "Too many proposals wait in this scope.",
            ));
        }
        Ok(())
    }

    fn diff(&self, scope: &str, id: &str, old: Option<&str>, new: &str) -> Diff {
        Diff {
            path: self.host.diff_path(scope, id),
            old_text: old.map(str::to_owned),
            new_text: new.to_owned(),
        }
    }

    // typed-boundary: free-form an agent's tool arguments are checked member by member against the tool's schema, so each refusal names its input
    #[allow(clippy::too_many_lines)]
    fn write(&self, caller: &H::Caller, object: &serde_json::Map<String, Value>) -> Done {
        if let Some(refusal) = hidden_in(object) {
            return Err(refusal.into());
        }
        let limits = self.host.limits();
        let id = text_of(object, "id");
        let revision = object.get("revision").and_then(Value::as_u64);
        if id.is_some() && revision.is_none() {
            return Err(Refusal::invalid("input.revision is required with input.id.").into());
        }
        if revision.is_some() && id.is_none() {
            return Err(
                Refusal::invalid("input.revision is only for a change to input.id.").into(),
            );
        }
        let title = text_of(object, "title").unwrap_or_default();
        let text = text_of(object, "text").unwrap_or_default();
        let summary = text_of(object, "summary");
        let topics = texts_of(object, "topics");
        let resolved = |scope: &str| {
            self.host
                .resolve_scope(caller, scope)
                .ok_or_else(|| Refusal::invalid("There is no such scope."))
        };
        let (current, scope, kind) = if let Some(id) = id {
            let current = self.find(caller, id)?;
            if let Some(scope) = text_of(object, "scope")
                && resolved(scope)? != current.scope
            {
                return Err(Refusal::invalid("A memory keeps its scope.").into());
            }
            if let Some(kind) = text_of(object, "kind")
                && kind != current.kind
            {
                return Err(Refusal::invalid("A memory keeps its kind.").into());
            }
            let (scope, kind) = (current.scope.clone(), current.kind.clone());
            (Some(current), scope, kind)
        } else {
            let scope = match text_of(object, "scope") {
                Some(scope) => resolved(scope)?,
                None => self.host.default_scope(caller),
            };
            let kind = text_of(object, "kind").unwrap_or("memory").to_owned();
            (None, scope, kind)
        };
        let right = self.host.right(caller, &scope);
        if right == Right::Refused {
            return Err(Refusal::new(
                "forbidden",
                format!("You may not change what is kept in {scope}."),
            )
            .into());
        }
        if let (Some(current), Some(revision)) = (&current, revision)
            && revision != current.revision
        {
            return Err(stale(current.revision, "saved").into());
        }
        self.check_record(&kind, title, summary, &topics, text)?;
        let held: &[String] = current.as_ref().map_or(&[], |c| &c.exposures);
        let marks = self.marks(caller, held);
        let now = self.host.now_ms();
        let by = self.host.by(caller);
        if right == Right::Propose {
            self.room_for_proposal(&scope)?;
            let proposal_id = self
                .host
                .new_proposal_id()
                .map_err(|why| Refusal::failed(&why))?;
            self.audit(caller, "memory.proposed", &scope, &proposal_id)?;
            let target = current.as_ref().map(|c| c.id.clone());
            self.host
                .propose(
                    caller,
                    Proposal {
                        id: proposal_id.clone(),
                        scope: scope.clone(),
                        kind,
                        target: target.clone(),
                        base: current.as_ref().map(|c| c.revision),
                        forget: false,
                        title: title.to_owned(),
                        summary: summary.map(str::to_owned),
                        topics,
                        text: text.to_owned(),
                        exposures: marks,
                        by,
                        created_ms: now,
                    },
                )
                .map_err(|why| Refusal::failed(&why))?;
            let item = self.diff(
                &scope,
                target.as_deref().unwrap_or(&proposal_id),
                current.as_ref().map(|c| c.text.as_str()),
                text,
            );
            self.host.show(caller, &item);
            return Ok(Json::Object(vec![
                ("outcome", Json::str("proposed")),
                ("proposal", Json::str(&proposal_id)),
                ("id", Json::opt(target.as_deref())),
                ("scope", Json::str(&scope)),
            ]));
        }
        let Some(current) = current else {
            if self.store.count(&scope).map_err(from_store)? >= limits.scope_entries {
                return Err(from_store(StoreError::Full).into());
            }
            let memory_id = self.store.new_id().map_err(from_store)?;
            let item = self.diff(&scope, &memory_id, None, text);
            if right == Right::Ask {
                self.ask(
                    caller,
                    Asking {
                        tool: "memory_write",
                        scope: scope.clone(),
                        id: None,
                        title: title.to_owned(),
                        diff: Some(item.clone()),
                    },
                )?;
            }
            self.audit(caller, "memory.write", &scope, &memory_id)?;
            let record = Memory {
                id: memory_id.clone(),
                scope: scope.clone(),
                kind,
                title: title.to_owned(),
                summary: summary.map(str::to_owned),
                topics,
                text: text.to_owned(),
                revision: 1,
                created_ms: now,
                updated_ms: now,
                updated_by: Some(by),
                exposures: marks,
            };
            self.store
                .write(&record, None, limits.versions)
                .map_err(from_store)?;
            if right == Right::Write {
                self.host.show(caller, &item);
            }
            return Ok(kept(&memory_id, &scope, 1));
        };
        let item = self.diff(&scope, &current.id, Some(&current.text), text);
        if right == Right::Ask {
            self.ask(
                caller,
                Asking {
                    tool: "memory_write",
                    scope: scope.clone(),
                    id: Some(current.id.clone()),
                    title: title.to_owned(),
                    diff: Some(item.clone()),
                },
            )?;
        }
        self.audit(caller, "memory.write", &scope, &current.id)?;
        if current.exposed() && marks.is_empty() {
            self.audit(caller, "memory.mark_cleared", &scope, &current.id)?;
        }
        let next = Memory {
            title: title.to_owned(),
            summary: summary.map(str::to_owned),
            topics,
            text: text.to_owned(),
            revision: current.revision + 1,
            updated_ms: now,
            updated_by: Some(by),
            exposures: marks,
            ..current.clone()
        };
        self.store
            .write(&next, Some(current.revision), limits.versions)
            .map_err(from_store)?;
        if right == Right::Write {
            self.host.show(caller, &item);
        }
        Ok(kept(&next.id, &scope, next.revision))
    }

    // typed-boundary: free-form an agent's tool arguments are checked member by member against the tool's schema, so each refusal names its input
    fn forget(&self, caller: &H::Caller, object: &serde_json::Map<String, Value>) -> Done {
        let current = self.find(caller, text_of(object, "id").unwrap_or_default())?;
        let scope = current.scope.clone();
        let right = self.host.right(caller, &scope);
        if right == Right::Refused {
            return Err(Refusal::new(
                "forbidden",
                format!("You may not change what is kept in {scope}."),
            )
            .into());
        }
        let revision = object.get("revision").and_then(Value::as_u64).unwrap_or(0);
        if revision != current.revision {
            return Err(stale(current.revision, "forgotten").into());
        }
        let forgets = self.host.forgets(&current.kind);
        let item = forgets.then(|| self.diff(&scope, &current.id, Some(&current.text), ""));
        let by = self.host.by(caller);
        let now = self.host.now_ms();
        if right == Right::Propose {
            self.room_for_proposal(&scope)?;
            let proposal_id = self
                .host
                .new_proposal_id()
                .map_err(|why| Refusal::failed(&why))?;
            self.audit(caller, "memory.proposed", &scope, &proposal_id)?;
            self.host
                .propose(
                    caller,
                    Proposal {
                        id: proposal_id.clone(),
                        scope: scope.clone(),
                        kind: current.kind.clone(),
                        target: Some(current.id.clone()),
                        base: Some(current.revision),
                        forget: true,
                        title: current.title.clone(),
                        summary: current.summary.clone(),
                        topics: Vec::new(),
                        text: String::new(),
                        exposures: self.marks(caller, &[]),
                        by,
                        created_ms: now,
                    },
                )
                .map_err(|why| Refusal::failed(&why))?;
            if let Some(item) = &item {
                self.host.show(caller, item);
            }
            return Ok(Json::Object(vec![
                ("outcome", Json::str("proposed")),
                ("proposal", Json::str(&proposal_id)),
                ("id", Json::str(&current.id)),
                ("scope", Json::str(&scope)),
            ]));
        }
        if right == Right::Ask {
            self.ask(
                caller,
                Asking {
                    tool: "memory_forget",
                    scope: scope.clone(),
                    id: Some(current.id.clone()),
                    title: current.title.clone(),
                    diff: item.clone(),
                },
            )?;
        }
        self.audit(caller, "memory.forget", &scope, &current.id)?;
        if forgets {
            self.store
                .forget(&current.id, current.revision)
                .map_err(from_store)?;
            if right == Right::Write
                && let Some(item) = &item
            {
                self.host.show(caller, item);
            }
            return Ok(Json::Object(vec![
                ("outcome", Json::str("forgotten")),
                ("id", Json::str(&current.id)),
            ]));
        }
        self.store
            .retire(&current.id, current.revision, &by, now)
            .map_err(from_store)?;
        Ok(Json::Object(vec![
            ("outcome", Json::str("retired")),
            ("id", Json::str(&current.id)),
        ]))
    }
}

fn kept(id: &str, scope: &str, revision: u64) -> Json {
    Json::Object(vec![
        ("outcome", Json::str("kept")),
        ("id", Json::str(id)),
        ("scope", Json::str(scope)),
        ("revision", Json::Int(revision)),
    ])
}

/// The whole record, as `memory_read` answers it.
#[must_use]
pub fn record_json(m: &Memory) -> Json {
    Json::Object(vec![
        ("id", Json::str(&m.id)),
        ("scope", Json::str(&m.scope)),
        ("kind", Json::str(&m.kind)),
        ("title", Json::str(&m.title)),
        ("summary", Json::opt(m.summary.as_deref())),
        ("topics", Json::strings(&m.topics)),
        ("text", Json::str(&m.text)),
        ("revision", Json::Int(m.revision)),
        ("created_ms", Json::Int(m.created_ms)),
        ("updated_ms", Json::Int(m.updated_ms)),
        ("updated_by", Json::opt(m.updated_by.as_deref())),
        ("exposed", Json::Bool(m.exposed())),
        ("exposures", Json::strings(&m.exposures)),
    ])
}
