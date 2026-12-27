//! A browser's tools for a program of this user that runs outside any session (an agent in a terminal, reached as `canoa
//! browser-mcp`): one connection of the door is one stream at the browser's extension, as a session's is, so each program has tabs
//! of its own and they end with it. The door is this user's own, so the program proves nothing; what it may do is the extension's
//! to say.
//!
//! Wire: the program's first message is [`Hello`], and from there each message is one MCP message either way.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "threads and the clock are std's"
)]

use core::time::Duration;
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, PoisonError};
use std::time::Instant;

use coqui_acp_api::guatiao::{FromValue, Schema};
use coqui_acp_api::jsonrpc::{Carried, Message, Request, Response, RpcError, RpcId, code};
use coqui_acp_api::mcp::{ToolCall, ToolInfo, ToolList, ToolResult};
use coqui_transport::{Channel, Failure};
use serde::{Deserialize, Serialize};

use super::{
    Access, Hub, MAX_WAITING, Note, OFFICE_PROVIDERS, REGISTER_WAIT, Via, Who, lock, plain_name,
};

/// The tool a program is given while its browser is not connected.
pub(crate) const CONNECT: &str = "browser_connect";
/// How long a list of tools waits for a browser that is not connected.
const LIST_WAIT: Duration = Duration::from_secs(5);
/// How long a call does: a paired extension looks for this host every 30 seconds.
const CALL_WAIT: Duration = Duration::from_secs(40);
/// How often those waits, and the wait for the program's next message, look up.
const LOOK: Duration = Duration::from_millis(100);
/// The longest name of a program the person is shown.
const MAX_CLIENT: usize = 64;

/// The first message of a program: what it calls itself, which the person is shown as its claim.
#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct Hello {
    pub(crate) client: String,
}

/// [`CONNECT`] takes nothing.
#[derive(FromValue, Schema, Debug)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct Connect {}

/// Whether `name` may be a browser's: a provider's name, and none of the Office applications'.
pub(crate) fn is_browser(name: &str) -> bool {
    plain_name(name) && !OFFICE_PROVIDERS.contains(&name)
}

/// The browser's name as a person writes it (`Edge`).
pub(crate) fn title(browser: &str) -> String {
    let mut chars = browser.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// The tools while the browser is not connected: the one that connects it, or says what is missing.
pub(crate) fn unconnected(browser: &str) -> ToolList {
    let tool = ToolInfo::taking::<Connect>(
        CONNECT,
        format!(
            "Connect to the person's {}, which is not connected now, or learn what is missing. Its other tools are listed once \
             it is connected.",
            title(browser)
        ),
    );
    ToolList::new(tool.into_iter().collect())
}

/// What [`CONNECT`] answers once the browser is there.
fn connected(browser: &str) -> ToolResult {
    ToolResult::text(format!(
        "{} is connected, and the list of tools has changed. If {CONNECT} is still the only one you see, your client does not \
         read a changed list: start your session again.",
        title(browser)
    ))
}

fn ok<R: Serialize>(id: &RpcId, result: &R) -> Option<Vec<u8>> {
    serde_json::to_vec(&Response::<&R, Carried>::ok(id.clone(), result)).ok()
}

fn failed(id: &RpcId, code: i64, why: &str) -> Option<Vec<u8>> {
    let error = RpcError::new(code, why);
    serde_json::to_vec(&Response::<(), Carried>::failed(id.clone(), error)).ok()
}

/// The tool a request calls.
fn called(request: &Request) -> Option<String> {
    let params = serde_json::to_value(request.params.as_ref()?).ok()?;
    serde_json::from_value::<ToolCall>(params)
        .ok()
        .map(|call| call.name)
}

/// One request being answered, counted against the program's [`MAX_WAITING`].
struct Running(Arc<Access>);

impl Running {
    fn enter(access: &Arc<Access>) -> Option<Self> {
        let before = access.calls.fetch_add(1, Ordering::SeqCst);
        let running = Self(Arc::clone(access));
        (before < MAX_WAITING).then_some(running)
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.0.calls.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Hub {
    /// Serves one program the tools of `browser` until it leaves or the host stops.
    pub(crate) fn serve_program<C: Channel + Send + Sync + 'static>(
        self: &Arc<Self>,
        browser: &str,
        channel: &Arc<C>,
        stopped: &AtomicBool,
    ) {
        let Some(hello) = channel
            .receive(Some(REGISTER_WAIT))
            .ok()
            .flatten()
            .and_then(|first| serde_json::from_slice::<Hello>(&first).ok())
        else {
            return;
        };
        let client: String = hello
            .client
            .chars()
            .filter(|c| !c.is_control())
            .take(MAX_CLIENT)
            .collect();
        let who = Who {
            agent: client,
            via: Via::Program,
            extension: false,
            pane: false,
        };
        let Some(access) = Access::new(self, browser, None, who, None) else {
            return;
        };
        lock(&self.watching).push(Arc::downgrade(&access));
        tracing::info!(browser, client = %access.who.agent, "a program reached a browser's tools");
        let (told, sink) = (Arc::clone(&access), Arc::clone(channel));
        let notes = std::thread::Builder::new()
            .name("canoa-browser-notes".to_owned())
            .spawn(move || {
                loop {
                    match told.next_note() {
                        Note::Message(message) => {
                            if sink.send(message.as_bytes()).is_err() {
                                return;
                            }
                        }
                        Note::Idle => {}
                        Note::Closed => return,
                    }
                }
            });
        while notes.is_ok() && !stopped.load(Ordering::SeqCst) {
            match channel.receive(Some(LOOK)) {
                Ok(Some(bytes)) => {
                    if let Ok(Message::Request(request)) = serde_json::from_slice::<Message>(&bytes)
                    {
                        self.take(&access, channel, request);
                    }
                }
                Err(Failure::Timeout) => {}
                Ok(None) | Err(_) => break,
            }
        }
        // The extension hears the stream end, and gives back what the program held.
        access.close();
        channel.close();
    }

    /// Answers a request on a thread of its own: one call may wait minutes for the page, or for the person.
    fn take<C: Channel + Send + Sync + 'static>(
        self: &Arc<Self>,
        access: &Arc<Access>,
        channel: &Arc<C>,
        request: Request,
    ) {
        let send = |answer: Option<Vec<u8>>| {
            if let Some(answer) = answer {
                let _ = channel.send(&answer);
            }
        };
        let Some(running) = Running::enter(access) else {
            return send(failed(&request.id, -32000, "too many calls at once"));
        };
        let id = request.id.clone();
        let (hub, sink) = (Arc::clone(self), Arc::clone(channel));
        let started = std::thread::Builder::new()
            .name("canoa-browser-call".to_owned())
            .spawn(move || {
                if let Some(answer) = hub.answer_program(&running.0, &request) {
                    let _ = sink.send(&answer);
                }
            });
        if started.is_err() {
            send(failed(
                &id,
                code::INTERNAL,
                "the call could not be answered",
            ));
        }
    }

    fn answer_program(
        self: &Arc<Self>,
        access: &Arc<Access>,
        request: &Request,
    ) -> Option<Vec<u8>> {
        let browser = access.provider.as_str();
        let listing = request.method == "tools/list";
        if listing || request.method == "tools/call" {
            let wait = if listing { LIST_WAIT } else { CALL_WAIT };
            let there = self.wait_for(access, wait);
            if listing && !there {
                return ok(&request.id, &unconnected(browser));
            }
            if !there {
                return ok(&request.id, &ToolResult::refused(self.missing(browser)));
            }
            if !listing && called(request).as_deref() == Some(CONNECT) {
                return ok(&request.id, &connected(browser));
            }
        }
        let message = serde_json::to_value(request).ok()?;
        serde_json::to_vec(&self.answer(access, &message)?).ok()
    }

    /// Whether the access's browser is connected, now or within `wait`.
    fn wait_for(&self, access: &Access, wait: Duration) -> bool {
        let until = Instant::now() + wait;
        loop {
            if self.live(&access.provider).is_some() {
                return true;
            }
            if access.is_closed() || Instant::now() >= until {
                return false;
            }
            std::thread::sleep(LOOK);
        }
    }

    /// What the person is to do for a browser that does not connect.
    fn missing(&self, browser: &str) -> String {
        let (name, title) = (canoa::brand::NAME, title(browser));
        let others: Vec<String> = self
            .providers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .live
            .keys()
            .filter(|other| is_browser(other))
            .cloned()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let mut said = format!(
            "{title} is not connected to {name} on this computer. Ask the person to open {title} and, on the page of its {name} \
             extension, to see that it is paired with {name} on this computer; then call this again."
        );
        if !others.is_empty() {
            said.push_str(&format!(" Connected now: {}.", others.join(", ")));
        }
        said
    }
}
