//! The store tools' server: the bearers of a [`Hub`]'s connections on the host's shared loopback server.

use core::cell::RefCell;
use std::sync::atomic::AtomicUsize;
use std::sync::{Arc, Weak};

use serde_json::Value;

use super::{Access, Hub, SERVER_NAME, Tokens, tools};
use crate::loopback::{self, Answer, Caller, Reply, Request, Service};

pub(super) use crate::loopback::Listener;

impl Caller for Access {
    fn calls(&self) -> &AtomicUsize {
        &self.calls
    }
}

/// What the server holds of the hub: not the hub itself, which holds the server.
struct Served {
    hub: Weak<Hub>,
    tokens: Arc<Tokens>,
}

impl Service for Served {
    type Caller = Access;
    const NAME: &'static str = canoa::brand::STORE_SERVER;
    const MAX_PER_CALLER: usize = 4;

    fn caller(&self, token: &str) -> Option<Arc<Access>> {
        self.tokens.find(&loopback::digest(token))
    }

    /// A tool call's few short arguments.
    fn body_limit(&self) -> usize {
        16 * 1024
    }

    /// An extra server's call may want to hear whether its answer was written; every other request is answered as by default.
    fn respond(self: &Arc<Self>, access: &Arc<Access>, request: &Request<'_>) -> Reply {
        // typed-boundary: free-form the JSON-RPC message `loopback::rpc` reads and answers
        let Ok(message) = serde_json::from_slice::<Value>(request.body) else {
            return Reply::Answer(Answer::Json(loopback::error(
                &Value::Null,
                -32700,
                "the body is not JSON",
            )));
        };
        let Some(extra) = access
            .extra
            .as_ref()
            .filter(|_| self.hub.strong_count() > 0)
        else {
            return Reply::Answer(self.answer(access, &message));
        };
        let written = RefCell::new(None);
        let answer = loopback::rpc(
            extra.server(),
            &message,
            || extra.list(),
            |call| {
                let (result, told) = extra.call_noted(access, call);
                *written.borrow_mut() = told;
                Ok(result)
            },
        );
        match (answer, written.into_inner()) {
            (Some(answer), Some(written)) => Reply::Noted { answer, written },
            (Some(answer), None) => Reply::Answer(Answer::Json(answer)),
            (None, told) => {
                if let Some(told) = told {
                    told(false);
                }
                Reply::Answer(Answer::Accepted)
            }
        }
    }

    fn answer(self: &Arc<Self>, access: &Arc<Access>, message: &Value) -> Answer {
        // The host went away while the request was read.
        let Some(hub) = self.hub.upgrade() else {
            return Answer::Unavailable;
        };
        if let Some(extra) = &access.extra {
            return loopback::rpc(
                extra.server(),
                message,
                || extra.list(),
                |call| Ok(extra.call(access, call)),
            )
            .map_or(Answer::Accepted, Answer::Json);
        }
        loopback::rpc(SERVER_NAME, message, tools::list, |call| {
            let backend = hub.backend().ok_or("the store is not ready")?;
            Ok(tools::call(&*backend, access, call))
        })
        .map_or(Answer::Accepted, Answer::Json)
    }
}

/// Starts the server for `hub`'s connections.
pub(super) fn start(hub: &Arc<Hub>) -> std::io::Result<Listener> {
    Listener::start(&Arc::new(Served {
        hub: Arc::downgrade(hub),
        tokens: Arc::clone(&hub.tokens),
    }))
}
