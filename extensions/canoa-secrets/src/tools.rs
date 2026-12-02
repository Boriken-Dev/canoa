//! The secret tools' server: the bearers of [`Tokens`] on a loopback server of this library's own, behind a bearer minted for one
//! session. What a bearer opens is the session's tools, once its agent has named the session.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "locks, sockets and the clock are std's"
)]

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use canoa::connection_layer::{LayerHost, Vault};
use canoa::loopback::{self, Answer, Caller, Listener, Service};
use coqui_acp_api::jsonrpc::{Request, Response};
use coqui_acp_api::mcp::ToolResult;
use coqui_acp_secrets::SessionTools;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Mints a random 32-byte bearer token as lowercase hex together with its SHA-256 digest.
pub(crate) fn mint_bearer() -> Option<(String, [u8; 32])> {
    let mut secret = [0_u8; 32];
    getrandom::fill(&mut secret).ok()?;
    let token = data_encoding::HEXLOWER.encode(&secret);
    let digest = loopback::digest(&token);
    Some((token, digest))
}

/// What a bearer opens: one session's tools, once the agent has named the session.
pub(crate) struct Grant {
    pub(crate) tools: Mutex<Option<SessionTools>>,
    /// Calls this bearer has under way.
    calls: AtomicUsize,
    /// The connection of the person's app ended while the agent's session went on: the agent is answered that no one is there.
    pub(crate) detached: AtomicBool,
}

/// How many detached bearers are kept to answer an agent whose person has gone, and for how long.
const MAX_DETACHED: usize = 256;
const DETACHED_FOR: Duration = Duration::from_secs(60 * 60);

/// The bearers the tool server accepts, by their digest: a token is never kept.
#[derive(Default)]
pub(crate) struct Tokens {
    grants: Mutex<HashMap<[u8; 32], Arc<Grant>>>,
    /// The bearers whose connection ended, oldest first.
    detached: Mutex<VecDeque<([u8; 32], Instant)>>,
}

impl Tokens {
    pub(crate) fn find(&self, digest: &[u8; 32]) -> Option<Arc<Grant>> {
        lock(&self.grants).get(digest).cloned()
    }

    pub(crate) fn add(&self, digest: [u8; 32]) -> Arc<Grant> {
        let grant = Arc::new(Grant {
            tools: Mutex::new(None),
            calls: AtomicUsize::new(0),
            detached: AtomicBool::new(false),
        });
        lock(&self.grants).insert(digest, Arc::clone(&grant));
        grant
    }

    pub(crate) fn remove(&self, digest: &[u8; 32]) {
        lock(&self.grants).remove(digest);
    }

    /// Ends what the bearer opens but keeps it long enough to tell an agent that goes on calling that no one is there.
    pub(crate) fn detach(&self, digest: &[u8; 32]) {
        let Some(grant) = self.find(digest) else {
            return;
        };
        *lock(&grant.tools) = None;
        grant.detached.store(true, Ordering::SeqCst);
        let mut kept = lock(&self.detached);
        kept.push_back((*digest, Instant::now()));
        while kept
            .front()
            .is_some_and(|(_, since)| since.elapsed() > DETACHED_FOR || kept.len() > MAX_DETACHED)
        {
            if let Some((old, _)) = kept.pop_front() {
                self.remove(&old);
            }
        }
    }
}

/// What every connection of one host shares: the host, its vault, the bearers and the server that takes them.
pub(crate) struct Shared {
    pub(crate) host: Arc<dyn LayerHost>,
    /// The secrets the person has given and the providers that hold more: what an agent's request is answered from.
    pub(crate) vault: Arc<dyn Vault>,
    pub(crate) tokens: Arc<Tokens>,
    server: Mutex<Option<Listener>>,
}

impl Shared {
    pub(crate) fn new(host: Arc<dyn LayerHost>, vault: Arc<dyn Vault>) -> Arc<Self> {
        Arc::new(Self {
            host,
            vault,
            tokens: Arc::new(Tokens::default()),
            server: Mutex::new(None),
        })
    }

    /// The address of the tool server, started on first use.
    pub(crate) fn url(&self) -> Option<String> {
        let mut server = lock(&self.server);
        if server.is_none() {
            match Listener::start(&self.tokens) {
                Ok(started) => *server = Some(started),
                Err(error) => {
                    tracing::warn!("the secret tools' server could not start: {error}");
                    return None;
                }
            }
        }
        server
            .as_ref()
            .map(|server| format!("http://127.0.0.1:{}/mcp", server.addr().port()))
    }
}

impl Caller for Grant {
    fn calls(&self) -> &AtomicUsize {
        &self.calls
    }
}

impl Service for Tokens {
    type Caller = Grant;
    const NAME: &'static str = canoa::brand::SECRETS_SERVER;
    const MAX_PER_CALLER: usize = 4;

    fn caller(&self, token: &str) -> Option<Arc<Grant>> {
        self.find(&loopback::digest(token))
    }

    /// A form's schema and a command, which the tools limit further.
    fn body_limit(&self) -> usize {
        256 * 1024
    }

    fn answer(self: &Arc<Self>, grant: &Arc<Grant>, message: &Value) -> Answer {
        if grant.detached.load(Ordering::SeqCst) {
            return unattended(message);
        }
        let tools = crate::link::tools_of(grant);
        let Some(tools) = tools else {
            return Answer::Unavailable;
        };
        tools
            .handle_message(message)
            .map_or(Answer::Accepted, Answer::Json)
    }
}

/// What a `tools/call` carries that the answer to a gone person needs: which tool is called.
#[derive(Deserialize)]
struct CalledTool {
    name: Option<String>,
}

/// What `secret_request` is answered when no one is at the screen.
#[derive(Serialize)]
struct NoOnePresent<'a> {
    status: &'a str,
    message: &'a str,
}

/// What any other tool is answered when no one is at the screen.
#[derive(Serialize)]
struct NoOneError<'a> {
    error: &'a str,
}

/// What an agent is told when it calls a tool after the connection of its person ended: for a request, the status that says no one
/// is there; any other tool says so as an error. Anything else of the protocol is refused as for any bearer that is gone.
fn unattended(message: &Value) -> Answer {
    let Ok(request) = serde_json::from_value::<Request<CalledTool>>(message.clone()) else {
        return Answer::Unavailable;
    };
    if request.method != "tools/call" {
        return Answer::Unavailable;
    }
    let said = "No one is at the screen to answer: the person's app has gone. Go on without it, or ask again when they are back.";
    let requested = request
        .params
        .and_then(|called| called.name)
        .is_some_and(|name| name == "secret_request");
    let result = if requested {
        let text = serde_json::to_string(&NoOnePresent {
            status: "no_one_present",
            message: said,
        });
        ToolResult::text(text.unwrap_or_default())
    } else {
        let text = serde_json::to_string(&NoOneError { error: said });
        ToolResult::refused(text.unwrap_or_default())
    };
    match serde_json::to_value(Response::<ToolResult>::ok(request.id, result)) {
        Ok(json) => Answer::Json(json),
        Err(_) => Answer::Unavailable,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn answered(message: &Value) -> Value {
        match unattended(message) {
            Answer::Json(value) => value,
            other => panic!("{other:?}"),
        }
    }

    fn text_of(answer: &Value) -> Value {
        serde_json::from_str(
            answer["result"]["content"][0]["text"]
                .as_str()
                .expect("text"),
        )
        .expect("JSON")
    }

    #[test]
    fn a_request_is_told_no_one_is_present_and_any_other_tool_gets_an_error() {
        let asked = answered(&json!({
            "jsonrpc": "2.0", "id": 7, "method": "tools/call",
            "params": {"name": "secret_request", "arguments": {}},
        }));
        assert_eq!(
            (&asked["jsonrpc"], &asked["id"]),
            (&json!("2.0"), &json!(7))
        );
        assert_eq!(asked["result"]["isError"], false);
        assert_eq!(text_of(&asked)["status"], "no_one_present");
        let other = answered(&json!({
            "jsonrpc": "2.0", "id": "a", "method": "tools/call",
            "params": {"name": "secret_use"},
        }));
        assert_eq!(other["id"], "a");
        assert_eq!(other["result"]["isError"], true);
        assert!(
            text_of(&other)["error"]
                .as_str()
                .is_some_and(|said| said.contains("No one is at the screen"))
        );
    }

    #[test]
    fn anything_else_of_the_protocol_is_unavailable() {
        for message in [
            json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}),
            json!({"jsonrpc": "2.0", "method": "tools/call", "params": {"name": "secret_request"}}),
            json!({"hello": "there"}),
        ] {
            assert!(
                matches!(unattended(&message), Answer::Unavailable),
                "{message}"
            );
        }
    }
}
