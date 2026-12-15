//! Ranking and the starting summaries block: pure functions of the memories and the query, so a search answers the same on every
//! store.

use alloc::collections::BTreeSet;

use crate::json::{Json, fence};
use crate::model::Memory;
use crate::text::{terms_of, words};

/// What a search asks for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Query {
    /// Words to look for; none lists the newest.
    pub words: Option<String>,
    /// Only this kind.
    pub kind: Option<String>,
    /// Only memories on each of these topics, whatever their case.
    pub topics: Vec<String>,
    /// Only memories whose title holds each of these words.
    pub title: Option<String>,
    /// Only this scope, already resolved.
    pub scope: Option<String>,
}

impl Query {
    /// The distinct words of `words`, in the order first written.
    #[must_use]
    pub fn terms(&self) -> Vec<String> {
        terms_of(self.words.as_deref().unwrap_or_default())
    }
}

fn admits(memory: &Memory, query: &Query) -> bool {
    if query
        .scope
        .as_ref()
        .is_some_and(|scope| *scope != memory.scope)
    {
        return false;
    }
    if query.kind.as_ref().is_some_and(|kind| *kind != memory.kind) {
        return false;
    }
    let held: BTreeSet<String> = memory.topics.iter().map(|t| t.to_lowercase()).collect();
    if query
        .topics
        .iter()
        .any(|t| !held.contains(&t.to_lowercase()))
    {
        return false;
    }
    let titled: BTreeSet<String> = words(&memory.title).into_iter().collect();
    terms_of(query.title.as_deref().unwrap_or_default())
        .iter()
        .all(|word| titled.contains(word))
}

/// The memories that match `query`, best first: by how many terms are anywhere, then how many are in the title, summary or
/// topics, then newest, then by ID in UTF-8 byte order. With no terms every admitted memory is kept, newest first.
#[must_use]
pub fn rank<'a>(memories: &'a [Memory], query: &Query) -> Vec<&'a Memory> {
    let terms = query.terms();
    let mut ranked: Vec<(usize, usize, &Memory)> = Vec::new();
    for memory in memories {
        if !admits(memory, query) {
            continue;
        }
        let mut head: BTreeSet<String> = words(&memory.title).into_iter().collect();
        head.extend(words(memory.summary.as_deref().unwrap_or_default()));
        for topic in &memory.topics {
            head.extend(words(topic));
        }
        let body: BTreeSet<String> = words(&memory.text).into_iter().collect();
        let in_head = terms.iter().filter(|t| head.contains(*t)).count();
        let anywhere = terms
            .iter()
            .filter(|t| head.contains(*t) || body.contains(*t))
            .count();
        if !terms.is_empty() && anywhere == 0 {
            continue;
        }
        ranked.push((anywhere, in_head, memory));
    }
    ranked.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then(b.1.cmp(&a.1))
            .then(b.2.updated_ms.cmp(&a.2.updated_ms))
            .then(a.2.id.as_bytes().cmp(b.2.id.as_bytes()))
    });
    ranked.into_iter().map(|(_, _, memory)| memory).collect()
}

/// The starting summaries block of a conversation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    /// The block's text; none when there is no block.
    pub text: Option<String>,
    /// The IDs shown, in order.
    pub shown: Vec<String>,
    /// How many unmarked memories the block leaves out.
    pub not_shown: usize,
    /// How many marked memories it leaves out: counted, never named.
    pub marked_not_shown: usize,
}

impl Block {
    fn none() -> Self {
        Self {
            text: None,
            shown: Vec::new(),
            not_shown: 0,
            marked_not_shown: 0,
        }
    }
}

/// The block of the newest summaries of `memories`: those whose scope is in `scopes`, ordered by the scope's place there, then
/// newest, then ID. A marked memory is left out and only counted. The block is the lead and a line feed, then the fenced value of
/// `memory_search`'s tool, and is the largest that fits in `budget` bytes (none for no bound): the first block that is too long
/// ends the search, a later and smaller entry is not tried.
#[must_use]
pub fn summaries_block(
    memories: &[Memory],
    scopes: &[String],
    lead: &str,
    fence_name: &str,
    budget: Option<usize>,
) -> Block {
    let listed: Vec<&Memory> = memories
        .iter()
        .filter(|memory| scopes.contains(&memory.scope))
        .collect();
    let marked = listed.iter().filter(|memory| memory.exposed()).count();
    let mut pool: Vec<&Memory> = listed.iter().copied().filter(|m| !m.exposed()).collect();
    let place = |memory: &Memory| scopes.iter().position(|scope| *scope == memory.scope);
    pool.sort_by(|a, b| {
        place(a)
            .cmp(&place(b))
            .then(b.updated_ms.cmp(&a.updated_ms))
            .then(a.id.as_bytes().cmp(b.id.as_bytes()))
    });
    if listed.is_empty() || budget == Some(0) {
        return Block::none();
    }
    let prefix = if lead.is_empty() {
        String::new()
    } else {
        format!("{lead}\n")
    };
    let block_of = |k: usize| -> Option<Block> {
        let entries = pool[..k]
            .iter()
            .map(|m| {
                Json::Object(vec![
                    ("id", Json::str(&m.id)),
                    ("scope", Json::str(&m.scope)),
                    ("kind", Json::str(&m.kind)),
                    ("title", Json::str(&m.title)),
                    ("summary", Json::opt(m.summary.as_deref())),
                    ("revision", Json::Int(m.revision)),
                ])
            })
            .collect();
        let value = Json::Object(vec![
            ("memories", Json::Array(entries)),
            ("not_shown", Json::Int((pool.len() - k) as u64)),
            ("marked_not_shown", Json::Int(marked as u64)),
        ]);
        let text = format!(
            "{prefix}{}",
            fence(fence_name, "memory_search", &value, None)
        );
        if budget.is_some_and(|budget| text.len() > budget) {
            return None;
        }
        Some(Block {
            text: Some(text),
            shown: pool[..k].iter().map(|m| m.id.clone()).collect(),
            not_shown: pool.len() - k,
            marked_not_shown: marked,
        })
    };
    if pool.is_empty() {
        return block_of(0).unwrap_or_else(Block::none);
    }
    let mut best = Block::none();
    for k in 1..=pool.len() {
        match block_of(k) {
            Some(block) => best = block,
            None => break,
        }
    }
    best
}
