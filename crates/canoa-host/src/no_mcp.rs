//! The `initialize` answer of an agent whose vendor says it starts none of the MCP servers a session gives it
//! (`AgentVendor::mcp_not_taken`), corrected where the host receives it, so that every layer of the connection and the client
//! read that it takes none. Its adapter may answer as if it took servers over standard streams, which version 1 requires of
//! every agent, and then refuse the session that brings the host's.

use core::time::Duration;
use std::sync::{Mutex, PoisonError};

use coqui_transport::{Channel, Failure};
use serde_json::{Map, Value, json};

/// The client's end of a connection as its agent is served it: the outermost of the host's layers.
pub(crate) struct NoMcp<'a, C: Channel + ?Sized> {
    inner: &'a C,
    /// The agent takes no MCP server.
    none: bool,
    /// The id of the client's `initialize`, until it is answered.
    asked: Mutex<Option<Value>>,
}

impl<'a, C: Channel + ?Sized> NoMcp<'a, C> {
    /// Serves through `inner`; `none` says that the agent takes no MCP server, and with it false every message passes as it is.
    pub(crate) fn new(inner: &'a C, none: bool) -> Self {
        Self {
            inner,
            none,
            asked: Mutex::new(None),
        }
    }

    /// The agent's answer to `initialize` saying it takes no server, when `message` is that answer.
    // typed-boundary: free-form the agent's own ACP message, passed on as it is but for what it takes
    fn corrected(&self, message: &[u8]) -> Option<Vec<u8>> {
        let mut asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        let id = asked.as_ref()?;
        let mut value: Value = serde_json::from_slice(message).ok()?;
        if value.get("method").is_some() || value.get("id") != Some(id) {
            return None;
        }
        *asked = None;
        takes_none(value.get_mut("result")?.as_object_mut()?);
        serde_json::to_vec(&value).ok()
    }
}

/// Writes into an `initialize` answer that the agent takes no MCP server.
// typed-boundary: free-form one member of the agent's own answer is rewritten, and the rest is kept
fn takes_none(result: &mut Map<String, Value>) {
    let version = result
        .get("protocolVersion")
        .and_then(Value::as_u64)
        .unwrap_or(1);
    if version < 2 {
        // Stdio is in version 1's baseline, so its refusal is said.
        if let Some(agent) = result
            .entry("agentCapabilities")
            .or_insert_with(|| json!({}))
            .as_object_mut()
        {
            agent.insert(
                "mcpCapabilities".to_owned(),
                json!({"http": false, "sse": false, "stdio": false}),
            );
        }
    } else if let Some(session) = result
        .get_mut("capabilities")
        .and_then(|capabilities| capabilities.get_mut("session"))
        .and_then(Value::as_object_mut)
    {
        session.remove("mcp");
    }
}

impl<C: Channel + ?Sized> Channel for NoMcp<'_, C> {
    fn send(&self, message: &[u8]) -> Result<(), Failure> {
        match self.corrected(message) {
            Some(corrected) => self.inner.send(&corrected),
            None => self.inner.send(message),
        }
    }

    // typed-boundary: free-form any of the client's messages, of which only `initialize` and its id are read
    fn receive(&self, timeout: Option<Duration>) -> Result<Option<Vec<u8>>, Failure> {
        let message = self.inner.receive(timeout)?;
        if self.none
            && let Some(message) = &message
            && let Ok(value) = serde_json::from_slice::<Value>(message)
            && value.get("method").and_then(Value::as_str) == Some("initialize")
        {
            *self.asked.lock().unwrap_or_else(PoisonError::into_inner) = value.get("id").cloned();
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

#[cfg(test)]
mod tests;
