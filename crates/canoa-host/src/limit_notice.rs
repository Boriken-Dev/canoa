//! A turn an agent ends as a normal one when a limit stopped it, saying so only in its own reply
//! (`AgentVendor::limit_notice`), made a refused turn that says the limit, where the host receives it: a run, a delegated task
//! and a role's session then read it as they read any other limit.

use core::time::Duration;
use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use coqui_acp_api::{LIMIT_META_KEY, LimitHit};
use coqui_transport::{Channel, Failure};
use serde_json::{Value, json};

/// The longest last message read as a notice; a longer one is a reply.
const MAX_NOTICE: usize = 1024;
/// The most turns watched at once on one connection.
const MAX_TURNS: usize = 64;

/// The client's end of a connection as its agent is served it, for the agent whose vendor reads its replies.
pub(crate) struct LimitNotice<'a, C: Channel + ?Sized> {
    inner: &'a C,
    /// The agent's id in the standard registry of harnesses; with none every message passes as it is.
    agent: Option<&'static str>,
    /// The turns not yet answered, by the request's id.
    turns: Mutex<HashMap<String, Turn>>,
}

/// What a turn has said so far.
#[derive(Default)]
struct Turn {
    session: String,
    /// The text of the last message, and the `messageId` it came under.
    said: String,
    message: Option<String>,
    /// The last message is over: a later chunk starts another.
    over: bool,
    /// The last message is too long, or holds what is not text.
    reply: bool,
    /// The message and thought chunks of the turn, and where the last message's first one stands among them.
    chunks: u32,
    first: u32,
    last: u32,
}

impl Turn {
    /// One update of the turn's session.
    // typed-boundary: free-form the agent's own ACP update, of which only its kind, id and text are read
    fn heard(&mut self, update: &Value) {
        match update.get("sessionUpdate").and_then(Value::as_str) {
            Some("agent_message_chunk") => {
                let message = update.get("messageId").and_then(Value::as_str);
                if self.over || message != self.message.as_deref() {
                    self.said.clear();
                    self.reply = false;
                    self.over = false;
                    self.first = self.chunks;
                    self.message = message.map(str::to_owned);
                }
                match update.pointer("/content/text").and_then(Value::as_str) {
                    Some(text) if self.said.len() + text.len() <= MAX_NOTICE => {
                        self.said.push_str(text);
                    }
                    _ => self.reply = true,
                }
                self.last = self.chunks;
                self.chunks = self.chunks.saturating_add(1);
            }
            Some("agent_thought_chunk") => {
                self.over = true;
                self.chunks = self.chunks.saturating_add(1);
            }
            Some("tool_call" | "tool_call_update" | "plan") => self.over = true,
            _ => {}
        }
    }
}

impl<'a, C: Channel + ?Sized> LimitNotice<'a, C> {
    /// Serves through `inner` for the agent `agent`.
    pub(crate) fn new(inner: &'a C, agent: Option<&'static str>) -> Self {
        Self {
            inner,
            agent,
            turns: Mutex::new(HashMap::new()),
        }
    }

    /// The answer of a turn that ended in the agent's notice of a limit, when `message` is one.
    // typed-boundary: free-form the agent's own ACP messages, passed on as they are but for how such a turn ended
    fn corrected(&self, message: &[u8]) -> Option<Vec<u8>> {
        let agent = self.agent?;
        let mut turns = self.turns.lock().unwrap_or_else(PoisonError::into_inner);
        if turns.is_empty() {
            return None;
        }
        let mut value: Value = serde_json::from_slice(message).ok()?;
        match value.get("method").and_then(Value::as_str) {
            Some("session/update") => {
                let session = value.pointer("/params/sessionId").and_then(Value::as_str)?;
                let update = value.pointer("/params/update")?;
                for turn in turns.values_mut().filter(|turn| turn.session == session) {
                    turn.heard(update);
                }
                None
            }
            Some(_) => None,
            None => {
                let turn = turns.remove(&value.get("id")?.to_string())?;
                drop(turns);
                let result = value.get_mut("result")?.as_object_mut()?;
                if result.get("stopReason").and_then(Value::as_str) != Some("end_turn")
                    || turn.reply
                    || turn.said.is_empty()
                {
                    return None;
                }
                let mut hit = crate::vendors::limit_notice(agent, &turn.said)?;
                hit.observed_at = crate::usage_splice::unix_now();
                // The notice's own words, which a history carried to another agent leaves out.
                match turn.message {
                    Some(id) => hit.text_ids = vec![id],
                    None => hit.text_indexes = (turn.first..=turn.last).collect(),
                }
                refused(result, &hit)?;
                serde_json::to_vec(&value).ok()
            }
        }
    }
}

/// Writes into a turn's answer that it was refused by `hit`.
// typed-boundary: free-form two members of the agent's own answer are written, and the rest is kept
fn refused(result: &mut serde_json::Map<String, Value>, hit: &LimitHit) -> Option<()> {
    let hit = serde_json::to_value(hit).ok()?;
    result
        .entry("_meta")
        .or_insert_with(|| json!({}))
        .as_object_mut()?
        .insert(LIMIT_META_KEY.to_owned(), hit);
    result.insert("stopReason".to_owned(), "refusal".into());
    Some(())
}

impl<C: Channel + ?Sized> Channel for LimitNotice<'_, C> {
    fn send(&self, message: &[u8]) -> Result<(), Failure> {
        match self.corrected(message) {
            Some(corrected) => self.inner.send(&corrected),
            None => self.inner.send(message),
        }
    }

    // typed-boundary: free-form any of the client's messages, of which only a prompt's id and session are read
    fn receive(&self, timeout: Option<Duration>) -> Result<Option<Vec<u8>>, Failure> {
        let message = self.inner.receive(timeout)?;
        if self.agent.is_some()
            && let Some(message) = &message
            && let Ok(value) = serde_json::from_slice::<Value>(message)
            && value.get("method").and_then(Value::as_str) == Some("session/prompt")
            && let Some(id) = value.get("id")
            && let Some(session) = value.pointer("/params/sessionId").and_then(Value::as_str)
        {
            let mut turns = self.turns.lock().unwrap_or_else(PoisonError::into_inner);
            if turns.len() < MAX_TURNS {
                let turn = Turn {
                    session: session.to_owned(),
                    ..Turn::default()
                };
                turns.insert(id.to_string(), turn);
            }
        }
        Ok(message)
    }

    fn close(&self) {
        self.inner.close();
    }

    fn set_max_message(&self, bytes: usize) {
        self.inner.set_max_message(bytes);
    }
}
