//! What the host reads of the client's stream that `coqui-acp-env`'s link does not show its policy: the person's own answer to the
//! agent's request to leave plan mode, and the MCP servers a session request starts by a command, which start on this computer.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a channel's timeout is a std duration"
)]

use core::time::Duration;
use std::sync::Arc;

use coqui_acp_env::Link;
use coqui_acp_env::mcp::SERVER_PREFIX;
use coqui_transport::{Channel, Failure};
use serde_json::Value;

use super::hub::Envs;

/// A channel that reads what the client sends before the connection's link does, and changes nothing.
pub(crate) struct Observing<'a, C: Channel + ?Sized> {
    inner: &'a C,
    envs: Option<Arc<Envs>>,
}

impl<'a, C: Channel + ?Sized> Observing<'a, C> {
    /// `inner`, read for what `envs` learns of it; where the agent's tools are served from an environment, the servers a session
    /// request starts by a command are told to its agent.
    pub(crate) fn new(inner: &'a C, envs: Option<&Arc<Envs>>) -> Self {
        Self {
            inner,
            envs: envs.map(Arc::clone),
        }
    }

    fn read(&self, message: &[u8]) {
        let contains = |needle: &[u8]| message.windows(needle.len()).any(|each| each == needle);
        let Some(envs) = &self.envs else {
            return;
        };
        let answer = contains(b"outcome");
        let servers = envs.serves && contains(b"mcpServers");
        if !(answer || servers) && !message.contains(&b'\\') {
            return;
        }
        let Ok(value) = serde_json::from_slice::<Value>(message) else {
            return;
        };
        match value.get("method").and_then(Value::as_str) {
            None => {
                envs.policy.client_answered(&value);
            }
            Some("session/new" | "session/load" | "session/resume") => {
                if envs.serves {
                    note_local_servers(&envs.link, &value);
                }
            }
            Some(_) => {}
        }
    }
}

/// Tells the agent of the MCP servers `value`, a session request, starts by a command: they start where the agent's program runs.
fn note_local_servers(link: &Link, value: &Value) {
    let servers = value
        .pointer("/params/mcpServers")
        .and_then(Value::as_array)
        .into_iter()
        .flatten();
    for server in servers {
        let name = server
            .get("name")
            .and_then(Value::as_str)
            .filter(|name| !name.starts_with(SERVER_PREFIX));
        if let Some(name) = name
            && server.get("command").is_some()
        {
            link.note(format!(
                "The MCP server {name} starts by a command, so it starts on this computer and acts here, not in the environment."
            ));
        }
    }
}

impl<C: Channel + ?Sized> Channel for Observing<'_, C> {
    fn send(&self, message: &[u8]) -> Result<(), Failure> {
        self.inner.send(message)
    }

    fn receive(&self, timeout: Option<Duration>) -> Result<Option<Vec<u8>>, Failure> {
        let received = self.inner.receive(timeout)?;
        if let Some(message) = &received {
            self.read(message);
        }
        Ok(received)
    }

    fn close(&self) {
        self.inner.close();
    }

    fn set_max_message(&self, bytes: usize) {
        self.inner.set_max_message(bytes);
    }
}
