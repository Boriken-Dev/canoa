//! Pairing by PIN, which `canoa pair` and the control channel's `host/pair` both run: a PIN is shown, one client that proves a key
//! and enters it is accepted in the trust store, and a wrong try ends it.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "threads, channels and sockets are std's"
)]

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use cabuya::auth::{self, Identity};
use cabuya::pairing;
use coqui_peer_webcrypto::TrustStore;
use coqui_peer_webcrypto::pair::PairingDesk;
use coqui_transport::Channel as _;
use coqui_transport_web::{Limits, ListenFault};
use serde_json::{Value, json};

/// How long one connection may take to pair.
const PAIRING_RUN: Duration = Duration::from_secs(60);

/// No browser sends this as its `Origin`, so the pairing listener takes only clients that send none: native programs.
const NO_BROWSER: &str = "-";

/// How long the loop waits for a connection before it looks at the clock and the cancel flag again.
const POLL: Duration = Duration::from_millis(100);

/// Where the PIN is dialled.
pub(crate) enum Door {
    /// A plain WebSocket listener on this address. `origin` is the one browser origin that may pair, and the one the key is bound to;
    /// without it a browser is refused before its handshake, so a page cannot spend the PIN.
    Network {
        listen: SocketAddr,
        origin: Option<String>,
    },
    /// The pipe or socket in the home that only the browser extension's native messaging host reaches, for this user.
    Native,
}

/// What a pairing is run with.
pub(crate) struct Run {
    /// The host's own identity: what the other side pins, and the method it pairs by. Over the native door it is the home's
    /// Noise key instead, when this one is of another method.
    pub(crate) identity: Arc<Identity>,
    pub(crate) store: Arc<TrustStore>,
    /// The host's home, where an origin a key is bound to is recorded and the native door's name comes from.
    pub(crate) home: PathBuf,
    /// How long to wait for the PIN to be used.
    pub(crate) timeout: Duration,
    /// Raised to end the pairing with the PIN unused.
    pub(crate) cancelled: Arc<AtomicBool>,
    /// The policy that judges where the door listens.
    pub(crate) policy: Arc<canoa::policy::Policy>,
}

/// Why a pairing did not end in a key.
pub(crate) enum Fail {
    /// The request was wrong.
    Usage(String),
    /// The pairing could not be done, or ended without a key.
    Run(String),
}

impl Fail {
    fn run(why: impl ToString) -> Self {
        Self::Run(why.to_string())
    }
}

/// Reports a door at `bound`, which is beyond loopback, or refuses it when a rule of `policy` says so.
fn judge_beyond_loopback(bound: SocketAddr, policy: &canoa::policy::Policy) -> Result<(), Fail> {
    let said = policy.judge(
        canoa::policy::Fact::PlainWebsocket,
        true,
        &format!(
            "pair --listen is {bound}, default loopback: any machine that reaches it may try the PIN"
        ),
    );
    match said {
        canoa::policy::Verdict::Refused(why) => return Err(Fail::Usage(why)),
        canoa::policy::Verdict::Reported(note) => tracing::info!("non-default: {note}"),
        _ => {}
    }
    Ok(())
}

/// Takes back the PIN when the run ends, however it ends: a connection still pairing runs on a thread of its own, which in an
/// application's process goes on after the command has ended.
struct ClearPin<'a>(&'a PairingDesk);

impl Drop for ClearPin<'_> {
    fn drop(&mut self) {
        self.0.clear_pin();
    }
}

/// Waits a moment for a connection at the door: the job that pairs it, or none yet.
type Accept = Box<dyn FnMut() -> Result<Option<pairing::Job<String>>, String>>;

/// Shows a PIN (`shown` gets `{pin, peer, method, url | native}`) and waits for the key that uses it: its peer id.
///
/// # Errors
///
/// [`Fail::Usage`] for a bad origin; [`Fail::Run`] when the door cannot be opened, the PIN is used up or expires, nobody pairs in
/// time, or `run.cancelled` is raised.
pub(crate) fn run(
    door: Door,
    run: &Run,
    shown: &mut dyn FnMut(&Value) -> Result<(), String>,
) -> Result<String, Fail> {
    let identity = match &door {
        Door::Native => {
            Arc::new(crate::native::door_identity(&run.home, &run.identity).map_err(Fail::run)?)
        }
        Door::Network { .. } => Arc::clone(&run.identity),
    };
    let identity = &identity;
    let store = &run.store;
    let desk = pairing::desk().map_err(Fail::run)?;
    let (mut announce, accept): (Value, Accept) = match door {
        Door::Network { listen, origin } => {
            if origin
                .as_deref()
                .is_some_and(|origin| !coqui_acp_bridge::valid_origin(origin))
            {
                return Err(Fail::Usage(
                    "an origin is scheme://host or scheme://host:port with no path, and never null"
                        .to_owned(),
                ));
            }
            // The PIN exchange runs inside the method's own session and takes one guess, so where the socket sits is the
            // person's to choose. A page could run its own PIN exchange and spend the one try, so a browser is refused before
            // the handshake unless its origin is named.
            let mut limits = Limits::default();
            limits.max_message = auth::MAX_PROOF_MESSAGE;
            limits.pending = 8;
            let origins = vec![origin.clone().unwrap_or_else(|| NO_BROWSER.to_owned())];
            let listener =
                crate::serve::plain_listener(listen, limits, origins).map_err(Fail::run)?;
            let bound = listener.local_addr().map_err(Fail::run)?;
            if listener.plain_beyond_loopback() {
                judge_beyond_loopback(bound, &run.policy)?;
            }
            let (identity, store, desk, dir) = (
                Arc::clone(identity),
                Arc::clone(store),
                desk.clone(),
                run.home.clone(),
            );
            (
                json!({"url": format!("ws://{bound}")}),
                Box::new(move || {
                    let pending = match listener.next(Some(POLL)) {
                        Ok(Some(pending)) => pending,
                        Err(error) if error.fault == ListenFault::Listener => {
                            return Err(error.failure.to_string());
                        }
                        Ok(None) | Err(_) => return Ok(None),
                    };
                    let (identity, store, desk, dir, origin) = (
                        Arc::clone(&identity),
                        Arc::clone(&store),
                        desk.clone(),
                        dir.clone(),
                        origin.clone(),
                    );
                    Ok(Some(Box::new(move || {
                        pending
                            .handshake()
                            .map_err(|failure| failure.to_string())
                            .and_then(|channel| {
                                let paired = pairing::respond(
                                    &channel, &identity, &store, &desk, None, PAIRING_RUN,
                                );
                                channel.close();
                                paired.map_err(|error| error.to_string())
                            })
                            .and_then(|paired| {
                                let peer = paired.peer.id();
                                // The one origin that may pair is the one the key is bound to, as a key paired through the
                                // door is.
                                match &origin {
                                    Some(origin) => crate::native::record_origin(
                                        &dir,
                                        &peer.to_string(),
                                        origin,
                                    )
                                    .map(|()| peer.to_string())
                                    .map_err(|error| {
                                        let _ = store.remove(&peer);
                                        format!(
                                            "the origin could not be recorded, so the key was not kept: {error}"
                                        )
                                    }),
                                    None => Ok(peer.to_string()),
                                }
                            })
                    }) as pairing::Job<String>))
                }),
            )
        }
        Door::Native => {
            let name = crate::native::pair_door_name(&run.home).map_err(Fail::run)?;
            let listener = crate::pipe::Listener::bind(&name).map_err(Fail::run)?;
            let (identity, store, desk, dir) = (
                Arc::clone(identity),
                Arc::clone(store),
                desk.clone(),
                run.home.clone(),
            );
            (
                json!({"native": true}),
                Box::new(move || {
                    let stream = match listener.accept_timeout(Some(POLL)) {
                        Ok(stream) => stream,
                        Err(crate::pipe::Error::TimedOut) => return Ok(None),
                        Err(error) => return Err(error.to_string()),
                    };
                    let (identity, store, desk, dir) = (
                        Arc::clone(&identity),
                        Arc::clone(&store),
                        desk.clone(),
                        dir.clone(),
                    );
                    Ok(Some(Box::new(move || {
                        let channel =
                            crate::pipe::PipeChannel::new(stream, crate::native::MAX_PREAMBLE)
                                .map_err(|error| error.to_string())?;
                        let result = crate::native::accept_pairing(&channel)
                            .ok_or_else(|| "a connection did not ask to pair".to_owned())
                            .and_then(|origin| {
                                pairing::respond(
                                    &channel, &identity, &store, &desk, None, PAIRING_RUN,
                                )
                                .map_err(|error| error.to_string())
                                .map(|paired| (paired.peer.id(), origin))
                            })
                            .and_then(|(peer, origin)| {
                                crate::native::record_origin(&dir, &peer.to_string(), &origin)
                                    .map(|()| peer.to_string())
                                    .map_err(|error| {
                                        // A key no extension is bound to is served to any: take it back out rather than leave it.
                                        let _ = store.remove(&peer);
                                        format!(
                                            "the extension could not be recorded, so its key was not kept: {error}"
                                        )
                                    })
                            });
                        channel.close();
                        result
                    }) as pairing::Job<String>))
                }),
            )
        }
    };
    let shown_pin = desk.show_pin().map_err(Fail::run)?;
    let _clear = ClearPin(&desk);
    announce["pin"] = json!(shown_pin.pin.as_str());
    announce["peer"] = json!(identity.peer_id().to_string());
    announce["method"] = json!(identity.method().name());
    shown(&announce).map_err(Fail::run)?;
    let mut waiting = pairing::Waiting::default();
    waiting.timeout = run.timeout;
    waiting.cancelled = Some(Arc::clone(&run.cancelled));
    pairing::wait_for_pairing(&desk, &waiting, accept, |why| {
        tracing::info!("a pairing attempt failed: {why}");
    })
    .map_err(|ended| Fail::Run(ended.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use canoa::policy::{Fact, Policy};

    /// Judged at an address kept for documentation, with no listener.
    #[test]
    fn a_door_beyond_loopback_is_reported_by_the_shipped_policy_and_stopped_by_a_rule_that_refuses()
    {
        let bound = "192.0.2.1:7800".parse().expect("an address");
        assert!(judge_beyond_loopback(bound, &Policy::shipped()).is_ok());
        let refusing = Policy::shipped().with(
            Fact::PlainWebsocket,
            coqui_builder::Rule::new(coqui_builder::Expect::Equal("false".into())).refusing(),
        );
        let Err(Fail::Usage(why)) = judge_beyond_loopback(bound, &refusing) else {
            panic!("the rule refuses a door beyond loopback");
        };
        assert!(why.contains("pair --listen is 192.0.2.1:7800"), "{why}");
    }
}
