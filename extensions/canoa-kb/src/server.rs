//! The knowledge tools' server: the bearers of a [`Hub`]'s connections on the loopback server of `canoa::loopback`.

use alloc::sync::{Arc, Weak};
use std::sync::atomic::AtomicUsize;

use canoa::loopback::{self, Answer, Caller, Listener, Service};
use serde_json::Value;

use crate::hub::{Access, Hub, SERVER_NAME, Tokens};
use crate::tools;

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
    const NAME: &'static str = canoa::brand::KB_SERVER;
    const MAX_PER_CALLER: usize = 4;

    fn caller(&self, token: &str) -> Option<Arc<Access>> {
        self.tokens.find(&loopback::digest(token))
    }

    /// A tool call's few short arguments.
    fn body_limit(&self) -> usize {
        16 * 1024
    }

    // typed-boundary: free-form the loopback server hands over the client's JSON-RPC message as it came
    fn answer(self: &Arc<Self>, access: &Arc<Access>, message: &Value) -> Answer {
        // The host went away while the request was read.
        if self.hub.upgrade().is_none() {
            return Answer::Unavailable;
        }
        loopback::rpc(
            SERVER_NAME,
            message,
            || tools::list(access),
            |call| Ok(tools::call(access, call)),
        )
        .map_or(Answer::Accepted, Answer::Json)
    }
}

/// Starts the server for `hub`'s connections.
pub(crate) fn start(hub: &Arc<Hub>) -> std::io::Result<Listener> {
    Listener::start(&Arc::new(Served {
        hub: Arc::downgrade(hub),
        tokens: Arc::clone(&hub.tokens),
    }))
}
