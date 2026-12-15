//! Runs every case of the shared memory contract's conformance vectors (`tests/vectors/`) against this crate's tools, ranking,
//! summaries block, fence and hidden-character rules, over an in-memory store and a host the vectors' `state` describes.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests read files and keep state in cells"
)]

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs;

use canoa_memory::json::{Json, fence};
use canoa_memory::model::{
    Asked, Asking, Diff, Limits, Memory, MemoryHost, MemoryStore, Proposal, Right, StoreError,
};
use canoa_memory::rank::{Query, rank, summaries_block};
use canoa_memory::text::words;
use canoa_memory::tools::{Reply, Tools, hidden_in};
use serde_json::{Value, json};

/// The cases each file holds, as the contract lists them: a file with fewer or more means a case was left out or added unseen.
const COUNTS: [(&str, usize); 10] = [
    ("exposure.json", 7),
    ("fence.json", 5),
    ("hidden_characters.json", 75),
    ("memory_forget.json", 12),
    ("memory_read.json", 7),
    ("memory_search.json", 13),
    ("memory_versions.json", 4),
    ("memory_write.json", 36),
    ("ranking.json", 22),
    ("summaries_block.json", 19),
];

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// A JSON value as the canonical writer takes it, object members in the order the file lists them.
fn to_json(value: &Value) -> Json {
    match value {
        Value::Null => Json::Null,
        Value::Bool(b) => Json::Bool(*b),
        Value::Number(n) => Json::Int(n.as_u64().expect("the vectors hold whole numbers")),
        Value::String(s) => Json::Str(s.clone()),
        Value::Array(items) => Json::Array(items.iter().map(to_json).collect()),
        Value::Object(members) => Json::Object(
            members
                .iter()
                .map(|(key, value)| (&*Box::leak(key.clone().into_boxed_str()), to_json(value)))
                .collect(),
        ),
    }
}

/// The caller of a case, as `state.caller` gives it.
#[derive(Debug, Clone, Default)]
struct CallerCase {
    by: String,
    in_person: bool,
    reads: Vec<String>,
    cannot_read: Vec<String>,
    writes: BTreeMap<String, String>,
    answer: Option<String>,
    exposed: Vec<String>,
    aliases: BTreeMap<String, String>,
    default_scope: String,
    audit_fails: bool,
}

impl CallerCase {
    fn of(value: &Value) -> Self {
        let map = |key: &str| -> BTreeMap<String, String> {
            value[key]
                .as_object()
                .map(|object| {
                    object
                        .iter()
                        .map(|(k, v)| (k.clone(), v.as_str().unwrap_or_default().to_owned()))
                        .collect()
                })
                .unwrap_or_default()
        };
        Self {
            by: value["by"].as_str().unwrap_or_default().to_owned(),
            in_person: value["in_person"].as_bool().unwrap_or(false),
            reads: strings(&value["reads"]),
            cannot_read: strings(&value["cannot_read"]),
            writes: map("writes"),
            answer: value["answer"].as_str().map(str::to_owned),
            exposed: strings(&value["exposed"]),
            aliases: map("aliases"),
            default_scope: value["default_scope"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
            audit_fails: value["audit_fails"].as_bool().unwrap_or(false),
        }
    }
}

/// What a case's state holds apart from its caller.
#[derive(Debug, Clone)]
struct State {
    now_ms: u64,
    next_ids: Vec<String>,
    next_proposals: Vec<String>,
    memories: Vec<Memory>,
    versions: BTreeMap<String, Vec<Memory>>,
    proposals: Vec<Value>,
    retired: Vec<Memory>,
}

impl State {
    fn of(value: &Value) -> Self {
        let memories = |v: &Value| -> Vec<Memory> {
            v.as_array()
                .map(|items| {
                    items
                        .iter()
                        .map(|m| serde_json::from_value(m.clone()).expect("a memory"))
                        .collect()
                })
                .unwrap_or_default()
        };
        Self {
            now_ms: value["now_ms"].as_u64().unwrap_or(0),
            next_ids: strings(&value["next_ids"]),
            next_proposals: strings(&value["next_proposals"]),
            memories: memories(&value["memories"]),
            versions: value["versions"]
                .as_object()
                .map(|object| {
                    object
                        .iter()
                        .map(|(k, v)| (k.clone(), memories(v)))
                        .collect()
                })
                .unwrap_or_default(),
            proposals: value["proposals"].as_array().cloned().unwrap_or_default(),
            retired: memories(&value["retired"]),
        }
    }

    fn to_value(&self) -> Value {
        json!({
            "now_ms": self.now_ms,
            "next_ids": self.next_ids,
            "next_proposals": self.next_proposals,
            "memories": self.memories,
            "versions": self.versions,
            "proposals": self.proposals,
            "retired": self.retired,
        })
    }
}

/// One case's world: the host's settings, the state and the call's effects. It is both the store and the host.
struct World {
    fence: String,
    kinds: Vec<String>,
    forgets: Vec<String>,
    diff_path: String,
    limits: Limits,
    caller: CallerCase,
    state: RefCell<State>,
    seen: RefCell<Vec<String>>,
    shown: RefCell<Vec<Value>>,
    audit: RefCell<Vec<Value>>,
}

impl World {
    fn new(host: &Value, case_host: &Value, state: &Value) -> Self {
        let mut limits = host["limits"].as_object().cloned().unwrap_or_default();
        if let Some(over) = case_host["limits"].as_object() {
            limits.extend(over.clone());
        }
        let pick = |key: &str| {
            if case_host.get(key).is_some() {
                &case_host[key]
            } else {
                &host[key]
            }
        };
        Self {
            fence: host["fence"].as_str().unwrap_or("memory-data").to_owned(),
            kinds: strings(pick("kinds")),
            forgets: strings(pick("forgets")),
            diff_path: host["diff_path"].as_str().unwrap_or_default().to_owned(),
            limits: serde_json::from_value(Value::Object(limits)).expect("limits"),
            caller: CallerCase::of(&state["caller"]),
            state: RefCell::new(State::of(state)),
            seen: RefCell::new(Vec::new()),
            shown: RefCell::new(Vec::new()),
            audit: RefCell::new(Vec::new()),
        }
    }

    fn exposed_now(&self) -> Vec<String> {
        let mut all = self.caller.exposed.clone();
        all.extend(self.seen.borrow().iter().cloned());
        all.sort();
        all.dedup();
        all
    }
}

impl MemoryStore for World {
    fn candidates(&self, scopes: &[String], _terms: &[String]) -> Result<Vec<Memory>, StoreError> {
        Ok(self
            .state
            .borrow()
            .memories
            .iter()
            .filter(|m| scopes.contains(&m.scope))
            .cloned()
            .collect())
    }

    fn read(&self, id: &str) -> Result<Option<Memory>, StoreError> {
        Ok(self
            .state
            .borrow()
            .memories
            .iter()
            .find(|m| m.id == id)
            .cloned())
    }

    fn new_id(&self) -> Result<String, StoreError> {
        let mut state = self.state.borrow_mut();
        if state.next_ids.is_empty() {
            return Err(StoreError::Failed("the case has no more IDs".to_owned()));
        }
        Ok(state.next_ids.remove(0))
    }

    fn write(&self, memory: &Memory, expected: Option<u64>, keep: usize) -> Result<(), StoreError> {
        let mut state = self.state.borrow_mut();
        let Some(expected) = expected else {
            state.memories.push(memory.clone());
            state
                .memories
                .sort_by(|a, b| a.id.as_bytes().cmp(b.id.as_bytes()));
            return Ok(());
        };
        let at = state
            .memories
            .iter()
            .position(|m| m.id == memory.id)
            .ok_or(StoreError::NotFound)?;
        let current = state.memories[at].clone();
        if current.revision != expected {
            return Err(StoreError::Stale(current.revision));
        }
        let kept = state.versions.entry(memory.id.clone()).or_default();
        kept.insert(0, current);
        kept.truncate(keep);
        if kept.is_empty() {
            state.versions.remove(&memory.id);
        }
        state.memories[at] = memory.clone();
        Ok(())
    }

    fn forget(&self, id: &str, expected: u64) -> Result<(), StoreError> {
        let mut state = self.state.borrow_mut();
        let at = state
            .memories
            .iter()
            .position(|m| m.id == id)
            .ok_or(StoreError::NotFound)?;
        if state.memories[at].revision != expected {
            return Err(StoreError::Stale(state.memories[at].revision));
        }
        state.memories.remove(at);
        state.versions.remove(id);
        Ok(())
    }

    fn retire(&self, id: &str, expected: u64, by: &str, when: u64) -> Result<(), StoreError> {
        let mut state = self.state.borrow_mut();
        let at = state
            .memories
            .iter()
            .position(|m| m.id == id)
            .ok_or(StoreError::NotFound)?;
        if state.memories[at].revision != expected {
            return Err(StoreError::Stale(state.memories[at].revision));
        }
        let mut memory = state.memories.remove(at);
        memory.updated_ms = when;
        memory.updated_by = Some(by.to_owned());
        state.retired.push(memory);
        Ok(())
    }

    fn versions(&self, id: &str) -> Result<Vec<Memory>, StoreError> {
        Ok(self
            .state
            .borrow()
            .versions
            .get(id)
            .cloned()
            .unwrap_or_default())
    }

    fn count(&self, scope: &str) -> Result<usize, StoreError> {
        Ok(self
            .state
            .borrow()
            .memories
            .iter()
            .filter(|m| m.scope == scope)
            .count())
    }
}

impl MemoryHost for World {
    type Caller = ();

    fn readable_scopes(&self, (): &()) -> Vec<String> {
        self.caller.reads.clone()
    }

    fn may_read(&self, (): &(), memory: &Memory) -> bool {
        !self.caller.cannot_read.contains(&memory.id)
    }

    fn right(&self, (): &(), scope: &str) -> Right {
        match self.caller.writes.get(scope).map(String::as_str) {
            Some("write") => Right::Write,
            Some("ask") => Right::Ask,
            Some("propose") => Right::Propose,
            _ => Right::Refused,
        }
    }

    fn ask(&self, (): &(), _asking: &Asking) -> Asked {
        if self.caller.answer.as_deref() == Some("allow") {
            Asked::Allow
        } else {
            Asked::Decline
        }
    }

    fn in_person(&self, (): &()) -> bool {
        self.caller.in_person
    }

    fn exposed(&self, (): &()) -> Vec<String> {
        self.exposed_now()
    }

    fn saw_marked(&self, (): &(), source: &str) {
        let mut seen = self.seen.borrow_mut();
        if !seen.iter().any(|each| each == source) {
            seen.push(source.to_owned());
        }
    }

    fn by(&self, (): &()) -> String {
        self.caller.by.clone()
    }

    fn resolve_scope(&self, (): &(), text: &str) -> Option<String> {
        Some(
            self.caller
                .aliases
                .get(text)
                .map_or(text, String::as_str)
                .to_owned(),
        )
    }

    fn default_scope(&self, (): &()) -> String {
        self.caller.default_scope.clone()
    }

    fn kinds(&self) -> Vec<String> {
        self.kinds.clone()
    }

    fn forgets(&self, kind: &str) -> bool {
        self.forgets.iter().any(|each| each == kind)
    }

    fn audit(&self, (): &(), action: &str, scope: &str, target: &str) -> Result<(), String> {
        if self.caller.audit_fails {
            return Err("the log cannot be written".to_owned());
        }
        self.audit.borrow_mut().push(json!([action, scope, target]));
        Ok(())
    }

    fn proposals_waiting(&self, scope: &str) -> usize {
        self.state
            .borrow()
            .proposals
            .iter()
            .filter(|p| p["scope"] == scope)
            .count()
    }

    fn new_proposal_id(&self) -> Result<String, String> {
        let mut state = self.state.borrow_mut();
        if state.next_proposals.is_empty() {
            return Err("the case has no more proposal IDs".to_owned());
        }
        Ok(state.next_proposals.remove(0))
    }

    fn propose(&self, (): &(), p: Proposal) -> Result<(), String> {
        self.state.borrow_mut().proposals.push(json!({
            "proposal": p.id, "scope": p.scope, "kind": p.kind, "target": p.target,
            "base": p.base, "forget": p.forget, "title": p.title, "summary": p.summary,
            "topics": p.topics, "text": p.text, "exposures": p.exposures, "by": p.by,
            "created_ms": p.created_ms,
        }));
        Ok(())
    }

    fn diff_path(&self, scope: &str, id: &str) -> String {
        self.diff_path.replace("{scope}", scope).replace("{id}", id)
    }

    fn show(&self, (): &(), item: &Diff) {
        self.shown.borrow_mut().push(json!({
            "type": "diff", "path": item.path, "oldText": item.old_text, "newText": item.new_text,
        }));
    }

    fn now_ms(&self) -> u64 {
        self.state.borrow().now_ms
    }

    fn limits(&self) -> Limits {
        self.limits.clone()
    }

    fn fence_name(&self) -> String {
        self.fence.clone()
    }
}

/// The JSON a fenced result holds, once the fence is checked.
fn unfence(text: &str, name: &str, tool: &str) -> Value {
    let head = format!("<{name} tool=\"{tool}\">\n");
    let tail = format!("\n</{name}>");
    let body = text
        .strip_prefix(&head)
        .and_then(|rest| rest.strip_suffix(&tail))
        .unwrap_or_else(|| panic!("not fenced as {name}/{tool}: {text}"));
    serde_json::from_str(body).unwrap_or_else(|why| panic!("{why}: {body}"))
}

fn tool_case(host: &Value, case: &Value) -> Vec<String> {
    let world = World::new(host, &case["host"], &case["state"]);
    let before = world.state.borrow().clone();
    let tool = case["call"]["tool"].as_str().expect("a tool");
    let reply = Tools::new(&world, &world).call(&(), tool, &case["call"]["arguments"]);
    let expect = &case["expect"];
    let mut problems = Vec::new();
    let failed = match &reply {
        Reply::Result(text) => {
            let got = unfence(text, &world.fence, tool);
            if expect.get("result") != Some(&got) {
                problems.push(format!("result {got}"));
            }
            false
        }
        Reply::Refused(text) => {
            let got: Value = serde_json::from_str(text).expect("a refusal is JSON");
            let wanted = expect["error"].as_object();
            if !wanted.is_some_and(|wanted| wanted.iter().all(|(k, v)| got.get(k) == Some(v))) {
                problems.push(format!("error {got}"));
            }
            true
        }
        Reply::Waiting(_) => {
            problems.push("the call waited".to_owned());
            true
        }
    };
    let mut after = world.state.borrow().clone();
    let mut wanted_state = expect
        .get("state")
        .map_or_else(|| before.to_value(), Clone::clone);
    if failed {
        // A refused call may have drawn an ID it did not use; the memories and what is kept of them did not change.
        after.next_ids = before.next_ids.clone();
        after.next_proposals = before.next_proposals.clone();
    }
    if !failed && expect.get("state").is_none() {
        wanted_state = before.to_value();
    }
    if wanted_state != after.to_value() {
        problems.push(format!("state {}", after.to_value()));
    }
    let wanted_exposed = expect.get("caller_exposed").map_or_else(
        || {
            let mut own = world.caller.exposed.clone();
            own.sort();
            json!(own)
        },
        Clone::clone,
    );
    if wanted_exposed != json!(world.exposed_now()) {
        problems.push(format!("caller_exposed {:?}", world.exposed_now()));
    }
    let wanted_content = expect
        .get("tool_call_content")
        .cloned()
        .unwrap_or(json!([]));
    if wanted_content != Value::Array(world.shown.borrow().clone()) {
        problems.push(format!("tool_call_content {:?}", world.shown.borrow()));
    }
    let wanted_audit = expect.get("audit").cloned().unwrap_or(json!([]));
    if wanted_audit != Value::Array(world.audit.borrow().clone()) {
        problems.push(format!("audit {:?}", world.audit.borrow()));
    }
    problems
}

fn memories_of(value: &Value) -> Vec<Memory> {
    value
        .as_array()
        .expect("memories")
        .iter()
        .map(|m| {
            // The ranking cases give only what ranking reads.
            let mut full = json!({
                "revision": 1, "created_ms": 0, "updated_by": null, "exposures": [],
            });
            full.as_object_mut()
                .expect("object")
                .extend(m.as_object().expect("a memory").clone());
            serde_json::from_value(full).expect("a memory")
        })
        .collect()
}

fn pure_case(case: &Value) -> Vec<String> {
    let mut problems = Vec::new();
    let expect = &case["expect"];
    if let Some(query) = case.get("rank") {
        let memories = memories_of(&case["memories"]);
        let query = Query {
            words: query["words"].as_str().map(str::to_owned),
            kind: query["kind"].as_str().map(str::to_owned),
            topics: strings(&query["topics"]),
            title: query["title"].as_str().map(str::to_owned),
            scope: query["scope"].as_str().map(str::to_owned),
        };
        let got: Vec<&str> = rank(&memories, &query)
            .iter()
            .map(|m| m.id.as_str())
            .collect();
        if json!(got) != *expect {
            problems.push(format!("order {got:?}"));
        }
    } else if let Some(text) = case.get("words_of") {
        let got = words(text.as_str().expect("text"));
        if json!(got) != *expect {
            problems.push(format!("words {got:?}"));
        }
    } else if let Some(block) = case.get("block") {
        let memories = memories_of(&case["memories"]);
        let got = summaries_block(
            &memories,
            &strings(&block["scopes"]),
            block["lead"].as_str().unwrap_or_default(),
            block["fence"].as_str().unwrap_or("memory-data"),
            block["budget"]
                .as_u64()
                .map(|n| usize::try_from(n).expect("a size")),
        );
        if got.text.as_deref() != expect["text"].as_str()
            || json!(got.shown) != expect["shown"]
            || json!(got.not_shown) != expect["not_shown"]
            || json!(got.marked_not_shown) != expect["marked_not_shown"]
        {
            problems.push(format!("block {got:?}"));
        }
        if let Some(text) = &got.text
            && json!(text.len()) != expect["bytes"]
        {
            problems.push(format!("bytes {}", text.len()));
        }
    } else if let Some(arguments) = case.get("hidden") {
        let got = hidden_in(arguments.as_object().expect("an object"));
        match (got, expect) {
            (None, Value::Null) => {}
            (Some(refusal), wanted) if wanted.is_object() => {
                let got = refusal.to_json().to_value();
                if !wanted
                    .as_object()
                    .is_some_and(|wanted| wanted.iter().all(|(k, v)| got.get(k) == Some(v)))
                {
                    problems.push(format!("hidden {got}"));
                }
            }
            (got, _) => problems.push(format!("hidden {got:?}")),
        }
    } else if let Some(f) = case.get("fence") {
        let got = fence(
            f["name"].as_str().expect("name"),
            f["tool"].as_str().expect("tool"),
            &to_json(&f["value"]),
            f["result_chars"]
                .as_u64()
                .map(|n| usize::try_from(n).expect("a size")),
        );
        if Some(got.as_str()) != expect.as_str() {
            problems.push(format!("fence {got:?}"));
        }
    } else {
        problems.push("unknown case shape".to_owned());
    }
    problems
}

#[test]
fn every_case_of_every_vector_file_passes() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/vectors");
    let mut total = 0;
    let mut failures = Vec::new();
    for (file, count) in COUNTS {
        let text = fs::read_to_string(format!("{dir}/{file}")).expect("a vector file");
        let doc: Value = serde_json::from_str(&text).expect("JSON");
        let cases = doc["cases"].as_array().expect("cases");
        assert_eq!(
            cases.len(),
            count,
            "{file} has a different number of cases than the contract lists"
        );
        for case in cases {
            total += 1;
            let problems = if case.get("call").is_some() {
                tool_case(&doc["host"], case)
            } else {
                pure_case(case)
            };
            if !problems.is_empty() {
                failures.push(format!("{file} {}: {}", case["name"], problems.join("; ")));
            }
        }
    }
    let files = fs::read_dir(dir)
        .expect("the folder")
        .filter(|entry| {
            entry
                .as_ref()
                .is_ok_and(|entry| entry.path().extension().is_some_and(|ext| ext == "json"))
        })
        .count();
    assert_eq!(files, COUNTS.len(), "a vector file this test does not run");
    assert_eq!(total, 200);
    assert!(
        failures.is_empty(),
        "{} of {total} failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
