//! A session that is loaded or resumed in a folder that is no longer there is refused at the connection, where the host knows
//! whether the agent runs on this computer or in an environment: the folder is looked for there, so a path of another computer is
//! never judged by this one's files.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a channel's timeout is a std duration"
)]

use core::time::Duration;
use std::path::Path;
use std::sync::Arc;

use agentic_host::files::{failure_kind, word};
use coqui_acp_env::{Env, Part};
use coqui_transport::{Channel, Failure};
use serde::{Deserialize, Serialize};

/// JSON-RPC's "invalid params".
const INVALID_PARAMS: i64 = -32602;

/// A JSON-RPC request id: a number or a string.
#[derive(Deserialize, Serialize)]
#[serde(untagged)]
enum RequestId {
    Number(i64),
    Text(String),
}

/// The parts of a request this layer reads: which method, its id and the folder it names.
#[derive(Deserialize)]
struct Request {
    method: String,
    id: Option<RequestId>,
    #[serde(default)]
    params: Params,
}

#[derive(Deserialize, Default)]
struct Params {
    cwd: Option<String>,
}

/// The answer that refuses a request, with the folder and the environment it was looked for in as data.
#[derive(Serialize)]
struct Refusal<'a> {
    jsonrpc: &'static str,
    id: &'a RequestId,
    error: RefusalError<'a>,
}

#[derive(Serialize)]
struct RefusalError<'a> {
    code: i64,
    message: String,
    data: Where<'a>,
}

#[derive(Serialize)]
struct Where<'a> {
    cwd: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    environment: Option<&'a str>,
}

/// A channel that answers a `session/load` or `session/resume` whose `cwd` is gone, and passes on everything else.
pub(crate) struct Folders<'a, C: Channel + ?Sized> {
    inner: &'a C,
    run: Option<Arc<Env>>,
}

impl<'a, C: Channel + ?Sized> Folders<'a, C> {
    /// `inner`, with the folders of its sessions looked for in `run` when the agent runs in an environment, and on this computer
    /// otherwise.
    pub(crate) fn new(inner: &'a C, run: Option<&Arc<Env>>) -> Self {
        Self {
            inner,
            run: run.map(Arc::clone),
        }
    }

    /// The answer that refuses `message`, when it reopens a session in a folder known to be gone.
    fn refusal(&self, message: &[u8]) -> Option<Vec<u8>> {
        let contains = |needle: &[u8]| message.windows(needle.len()).any(|each| each == needle);
        if !(contains(b"session/load") || contains(b"session/resume") || message.contains(&b'\\')) {
            return None;
        }
        let request = serde_json::from_slice::<Request>(message).ok()?;
        if !matches!(request.method.as_str(), "session/load" | "session/resume") {
            return None;
        }
        let id = request.id.as_ref()?;
        let cwd = request.params.cwd.as_deref()?;
        let gone = gone(self.run.as_deref(), cwd)?;
        let environment = self.run.as_deref().map(Env::name);
        let place = environment
            .map(|name| format!(" in the environment {name}"))
            .unwrap_or_default();
        let reply = Refusal {
            jsonrpc: "2.0",
            id,
            error: RefusalError {
                code: INVALID_PARAMS,
                message: format!(
                    "the session's folder {cwd} {gone}{place}: name a folder that exists to continue the session"
                ),
                data: Where { cwd, environment },
            },
        };
        serde_json::to_vec(&reply).ok()
    }
}

/// Why `cwd` is no folder, when it is known not to be one: looked for where the agent runs, in `run` or on this computer. `None`
/// when it is a folder, and when that cannot be told (the environment's file service is unavailable, or a path is not absolute),
/// so that what cannot be asked is never refused.
fn gone(run: Option<&Env>, cwd: &str) -> Option<&'static str> {
    const MISSING: &str = "no longer exists";
    const NOT_A_FOLDER: &str = "is no longer a folder";
    match run {
        None => {
            if !Path::new(cwd).is_absolute() {
                return None;
            }
            match std::fs::metadata(cwd) {
                Ok(found) if found.is_dir() => None,
                Ok(_) => Some(NOT_A_FOLDER),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Some(MISSING),
                Err(_) => None,
            }
        }
        Some(env) => {
            env.needs(Part::Read).ok()?;
            match env.provider().open_dir(cwd) {
                Ok(_) => None,
                Err(error) => match failure_kind(&error) {
                    Some(word::NOT_FOUND) => Some(MISSING),
                    Some(word::NOT_A_DIRECTORY) => Some(NOT_A_FOLDER),
                    _ => None,
                },
            }
        }
    }
}

impl<C: Channel + ?Sized> Channel for Folders<'_, C> {
    fn send(&self, message: &[u8]) -> Result<(), Failure> {
        self.inner.send(message)
    }

    /// A refused request reads as a timeout, after which the channel is still usable.
    fn receive(&self, timeout: Option<Duration>) -> Result<Option<Vec<u8>>, Failure> {
        let received = self.inner.receive(timeout)?;
        if let Some(message) = &received
            && let Some(refusal) = self.refusal(message)
        {
            self.inner.send(&refusal)?;
            return Err(Failure::Timeout);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_of_this_computer_is_told_gone_only_when_it_is_missing_or_is_a_file() {
        let here = env!("CARGO_MANIFEST_DIR");
        assert_eq!(gone(None, here), None);
        let missing = format!("{here}/no-such-folder-{}", std::process::id());
        assert_eq!(gone(None, &missing), Some("no longer exists"));
        let file = format!("{here}/Cargo.toml");
        assert_eq!(gone(None, &file), Some("is no longer a folder"));
        assert_eq!(
            gone(None, "relative/folder"),
            None,
            "only an absolute path is judged"
        );
    }
}
