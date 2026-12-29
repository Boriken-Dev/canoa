//! The introduction: what the portal asks of a person's host over the link, as one stream of the cabuya link for each request. The
//! portal sends one [`IntroductionRequest`] and reads one [`IntroductionAnswer`], both guatiao values in guatiao's wire format; the
//! host answers from its own state, with no socket in between.

use alloc::string::{String, ToString};
use alloc::sync::Arc;
use core::time::Duration;
use std::io;
use std::time::Instant;

use cabuya::link::{Accepted, Handler};
use cabuya::mux::{CloseReason, LinkStream, Mux, Side};
use canoa::instance_controller::{Activity, MAX_ACTIVITY_BYTES};
use coqui_peer_webcrypto::TrustStore;
use coqui_transport::{Channel, Failure};
use coqui_transport_pipe::Stream;
use guatiao::value::wire;
use guatiao::{FromValue, ToValue};

use super::{INTRODUCTION_PROTOCOL, link_limits, record_length, send_within};
use crate::pipe::PipeChannel;
pub use crate::web::{HostIndex, IndexEntry};

/// The longest request the host reads.
pub const MAX_REQUEST: usize = 4096;
/// The longest answer the portal reads.
pub const MAX_ANSWER: usize = MAX_ACTIVITY_BYTES;
/// How long the host waits for a request to arrive.
const REQUEST_TIME: Duration = Duration::from_secs(5);

/// What the portal asks of a host.
#[derive(ToValue, FromValue, Debug, Clone, PartialEq, Eq)]
#[map(tag = "op", rename_all = "kebab-case")]
#[non_exhaustive]
pub enum IntroductionRequest {
    /// The host's id, method and entries.
    Index,
    /// Accept the key `peer`, which has connected to the host and waits there.
    Accept {
        /// The key's id.
        peer: String,
    },
    /// Remove the key `peer` from the keys the host accepts.
    Revoke {
        /// The key's id.
        peer: String,
    },
    /// What holds the host up, and for how long nothing has. Asking does not count as a use of the host.
    Activity,
}

/// What a host answers.
#[derive(ToValue, FromValue, Debug, Clone, PartialEq, Eq)]
#[map(tag = "answer", rename_all = "kebab-case")]
#[non_exhaustive]
pub enum IntroductionAnswer {
    /// The host's list, with no address on any entry: the portal gives those.
    Index(HostIndex),
    /// The key is accepted.
    Accepted {
        /// The key's id.
        peer: String,
    },
    /// The key was removed, or `found` is false when the host had none by that id.
    Revoked {
        /// Whether the host held the key.
        found: bool,
    },
    /// What the host is doing.
    Activity {
        /// Its report.
        activity: Activity,
    },
    /// The host did not do what was asked.
    Refused {
        /// Why.
        reason: String,
    },
}

impl IntroductionRequest {
    /// The request as guatiao's wire format writes it.
    ///
    /// # Errors
    ///
    /// A message when the value cannot be written.
    pub fn to_bytes(&self) -> Result<alloc::vec::Vec<u8>, String> {
        let value = self.to_value().map_err(|error| error.to_string())?;
        wire::to_bytes(&value).map_err(|error| error.to_string())
    }

    /// The request `bytes` hold.
    ///
    /// # Errors
    ///
    /// A message when they are not a request.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        let value = wire::decode(bytes).map_err(|error| error.to_string())?;
        Self::from_value(&value).map_err(|error| error.to_string())
    }
}

impl IntroductionAnswer {
    /// The answer as guatiao's wire format writes it.
    ///
    /// # Errors
    ///
    /// A message when the value cannot be written.
    pub fn to_bytes(&self) -> Result<alloc::vec::Vec<u8>, String> {
        let value = self.to_value().map_err(|error| error.to_string())?;
        wire::to_bytes(&value).map_err(|error| error.to_string())
    }

    /// The answer `bytes` hold.
    ///
    /// # Errors
    ///
    /// A message when they are not an answer.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        let value = wire::decode(bytes).map_err(|error| error.to_string())?;
        Self::from_value(&value).map_err(|error| error.to_string())
    }

    /// A refusal that says `why`.
    fn refused(why: impl Into<String>) -> Self {
        Self::Refused { reason: why.into() }
    }
}

/// What a host answers the introduction from: its trust store, the keys it marks as the person's own, its list and its ledger.
pub(crate) struct Introduction {
    store: Arc<TrustStore>,
    own: Option<crate::own::OwnKeys>,
    index: HostIndex,
    ledger: Arc<crate::activity::ActivityLedger>,
}

impl Introduction {
    /// An introduction answered from these.
    pub(crate) fn new(
        store: Arc<TrustStore>,
        own: Option<crate::own::OwnKeys>,
        index: HostIndex,
        ledger: Arc<crate::activity::ActivityLedger>,
    ) -> Self {
        Self {
            store,
            own,
            index,
            ledger,
        }
    }

    /// The trust store the host admits keys from.
    pub(crate) fn store(&self) -> &TrustStore {
        &self.store
    }

    /// The keys marked as the person's own.
    pub(crate) fn own(&self) -> Option<&crate::own::OwnKeys> {
        self.own.as_ref()
    }

    /// The answer to `request`. Every request but `activity` counts as a use of the host, so a host the portal has just started
    /// is not idle.
    pub(crate) fn answer(&self, request: IntroductionRequest) -> IntroductionAnswer {
        match request {
            IntroductionRequest::Activity => IntroductionAnswer::Activity {
                activity: self.ledger.activity(),
            },
            IntroductionRequest::Index => {
                self.ledger.touch();
                IntroductionAnswer::Index(self.index.clone())
            }
            IntroductionRequest::Accept { peer } => {
                self.ledger.touch();
                self.accept(&peer)
            }
            IntroductionRequest::Revoke { peer } => {
                self.ledger.touch();
                self.revoke(&peer)
            }
        }
    }

    fn accept(&self, peer: &str) -> IntroductionAnswer {
        match crate::peers::accept(&self.store, peer) {
            Ok(id) => {
                // The portal asks only for a browser whose person signed in to it, and this host is that person's alone.
                if let Some(own) = &self.own
                    && let Err(error) = own.set(&id.to_string(), true)
                {
                    let _ = crate::peers::revoke(&self.store, peer);
                    return IntroductionAnswer::refused(format!(
                        "the key could not be marked as the person's own: {error}"
                    ));
                }
                IntroductionAnswer::Accepted {
                    peer: id.to_string(),
                }
            }
            Err(error) => IntroductionAnswer::refused(error.to_string()),
        }
    }

    fn revoke(&self, peer: &str) -> IntroductionAnswer {
        match crate::peers::revoke(&self.store, peer) {
            Ok(removed) => {
                if let Some(own) = &self.own {
                    let _ = own.revoked_all(peer.trim(), &removed);
                }
                IntroductionAnswer::Revoked {
                    found: !removed.is_empty(),
                }
            }
            Err(error) => IntroductionAnswer::refused(error.to_string()),
        }
    }
}

/// The service of the introduction protocol: one request on the stream, answered with one value, and the stream ends. A message
/// that is not a request, or is too long to be one, is answered `Refused`.
pub(crate) fn handler(
    answer: impl Fn(IntroductionRequest) -> IntroductionAnswer + Send + Sync + 'static,
) -> Handler {
    Box::new(move |stream: &dyn LinkStream, _: &Accepted| {
        let request = match stream.receive(Some(REQUEST_TIME)) {
            Ok(Some(request)) => request,
            _ => {
                stream.close_with(CloseReason::Refused, "no request came");
                return;
            }
        };
        let answered = if request.len() > MAX_REQUEST {
            IntroductionAnswer::refused("the request is too long")
        } else {
            match IntroductionRequest::from_bytes(&request) {
                Ok(request) => answer(request),
                Err(why) => IntroductionAnswer::refused(format!("not a request: {why}")),
            }
        };
        let bytes = answered
            .to_bytes()
            .or_else(|why| IntroductionAnswer::refused(why).to_bytes());
        if let Ok(bytes) = bytes {
            let _ = send_within(stream, &bytes, REQUEST_TIME);
        }
        let _ = stream.finish();
    })
}

fn failed(failure: Failure) -> io::Error {
    match failure {
        Failure::Timeout | Failure::NoProgress => {
            io::Error::new(io::ErrorKind::TimedOut, "the host answered too slowly")
        }
        other => io::Error::other(other.to_string()),
    }
}

/// Sends `request` on `channel`, a stream that opened the introduction protocol, and reads the one answer, all within `within`.
///
/// # Errors
///
/// When the request cannot be sent, the host does not answer in time or ends the stream without an answer, or its answer is too
/// long or not an answer.
pub fn ask_on(
    channel: &dyn Channel,
    request: &IntroductionRequest,
    within: Duration,
) -> io::Result<IntroductionAnswer> {
    let deadline = Instant::now() + within;
    let bytes = request.to_bytes().map_err(io::Error::other)?;
    send_within(channel, &bytes, within).map_err(failed)?;
    let left = deadline.saturating_duration_since(Instant::now());
    match channel.receive(Some(left)).map_err(failed)? {
        None => Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "the host ended the stream without an answer",
        )),
        Some(answer) if answer.len() > MAX_ANSWER => {
            Err(io::Error::other("the host's answer is too long"))
        }
        Some(answer) => IntroductionAnswer::from_bytes(&answer)
            .map_err(|why| io::Error::new(io::ErrorKind::InvalidData, why)),
    }
}

/// Asks `request` of the host that made the socket `stream` is connected to (`link.sock`): a cabuya link with no proof, whose
/// caller the host has already checked by the system's word for who runs it.
///
/// # Errors
///
/// As [`ask_on`], and when the host closed the link as the stream was opened.
pub fn ask_over_socket(
    stream: Stream,
    request: &IntroductionRequest,
    within: Duration,
) -> io::Result<IntroductionAnswer> {
    let limits = link_limits(MAX_ANSWER);
    let channel = PipeChannel::new(stream, record_length(&limits))?;
    let outcome = Mux::run(&channel, Side::Dialed, limits, None, |mux| {
        let opened = mux
            .open_with(INTRODUCTION_PROTOCOL, &[])
            .map_err(|failure| {
                io::Error::new(
                    io::ErrorKind::ConnectionAborted,
                    format!("the host ended the link as the stream was opened: {failure}"),
                )
            })?;
        ask_on(&opened, request, within)
    });
    channel.close();
    outcome
}

#[cfg(test)]
mod tests {
    use canoa::instance_controller::Reason;

    use super::*;

    #[test]
    fn every_request_and_answer_survives_guatiaos_wire_format() {
        let peer = "sha256:00".to_owned();
        for request in [
            IntroductionRequest::Index,
            IntroductionRequest::Accept { peer: peer.clone() },
            IntroductionRequest::Revoke { peer: peer.clone() },
            IntroductionRequest::Activity,
        ] {
            let bytes = request.to_bytes().expect("written");
            assert_eq!(IntroductionRequest::from_bytes(&bytes), Ok(request));
        }
        let mut turn = Reason::new("turn", 1);
        turn.detail = Some("Claude".to_owned());
        let mut entry = IndexEntry::default();
        "Claude".clone_into(&mut entry.name);
        "agent".clone_into(&mut entry.kind);
        entry.missing = Some(vec!["node".to_owned()]);
        let index = HostIndex {
            peer: "p".to_owned(),
            method: "noise".to_owned(),
            os: "linux".to_owned(),
            entries: vec![entry],
            ..HostIndex::default()
        };
        for answer in [
            IntroductionAnswer::Index(index),
            IntroductionAnswer::Index(HostIndex::default()),
            IntroductionAnswer::Accepted { peer },
            IntroductionAnswer::Revoked { found: false },
            IntroductionAnswer::Activity {
                activity: Activity::busy(vec![Reason::new("terminal", 2), turn]),
            },
            IntroductionAnswer::Activity {
                activity: Activity::idle(7),
            },
            IntroductionAnswer::Refused {
                reason: "no".to_owned(),
            },
        ] {
            let bytes = answer.to_bytes().expect("written");
            assert_eq!(IntroductionAnswer::from_bytes(&bytes), Ok(answer));
        }
    }

    #[test]
    fn a_request_names_its_operation_and_a_value_that_is_not_one_is_refused_in_words() {
        let bytes =
            guatiao::value::wire::to_bytes(&"index".to_value().expect("a value")).expect("bytes");
        assert!(IntroductionRequest::from_bytes(&bytes).is_err());
        assert!(IntroductionRequest::from_bytes(b"\xff\xfe").is_err());
    }
}
