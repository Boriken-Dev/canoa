//! A connection inside this process: two ends of a queue pair that carry whole messages as a network channel does, with no
//! socket and no proof, since whoever holds an end is already this process.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "queues, locks and threads are std's"
)]

use alloc::collections::VecDeque;
use alloc::sync::Arc;
use alloc::vec::Vec;
use canoa::brand::CONFIG_FILE;
use core::sync::atomic::{AtomicBool, Ordering};
use core::time::Duration;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use coqui_transport::{Channel, Failure};

/// Messages one direction holds unread; past it the sender waits.
const QUEUED: usize = 256;
/// How long a sender waits on a full queue before the reader counts as gone.
const SEND_LIMIT: Duration = Duration::from_secs(30);
/// How often a waiting reader looks up to see whether the host stopped.
const POLL: Duration = Duration::from_millis(50);
/// The longest [`Link::end`] waits for the host's end: its agent's program is ended in far less.
const END_WAIT: Duration = Duration::from_secs(20);

#[derive(Default)]
struct State {
    messages: VecDeque<Vec<u8>>,
    closed: bool,
    writer_finished: bool,
    /// A wake no receive has spent.
    woken: bool,
}

#[derive(Default)]
struct Queue {
    state: Mutex<State>,
    changed: Condvar,
}

impl Queue {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn close(&self) {
        self.lock().closed = true;
        self.changed.notify_all();
    }
}

/// One end of a connection inside this process. Closing either end ends both: the other reads what was already sent, then the
/// end of the stream.
pub struct Link {
    inbox: Arc<Queue>,
    outbox: Arc<Queue>,
    max: usize,
    /// On the host's end: set when the host stops, which closes the link.
    stopped: Option<Arc<AtomicBool>>,
    /// On a served client link, closing waits until the host's connection has finished.
    wait_for_host: bool,
}

impl core::fmt::Debug for Link {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Link").finish_non_exhaustive()
    }
}

/// The two ends of a new connection: the first is the client's, the second the host's, which ends when `stopped` is set.
pub(crate) fn pair(max_message: usize, stopped: Arc<AtomicBool>) -> (Link, Link) {
    let [up, down] = [Arc::new(Queue::default()), Arc::new(Queue::default())];
    (
        Link {
            inbox: Arc::clone(&down),
            outbox: Arc::clone(&up),
            max: max_message,
            stopped: None,
            wait_for_host: false,
        },
        Link {
            inbox: up,
            outbox: down,
            max: max_message,
            stopped: Some(stopped),
            wait_for_host: false,
        },
    )
}

impl Drop for Link {
    fn drop(&mut self) {
        self.shut();
        self.outbox.lock().writer_finished = true;
        self.outbox.changed.notify_all();
    }
}

impl Link {
    /// The client end of a link served on a host thread, whose close waits for that thread to release its end.
    pub(crate) fn waiting_for_host(mut self) -> Self {
        self.wait_for_host = true;
        self
    }

    fn host_stopped(&self) -> bool {
        self.stopped
            .as_ref()
            .is_some_and(|stopped| stopped.load(Ordering::SeqCst))
    }
}

/// Why a [`Link`] gave no message or took none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum LinkError {
    /// The message is longer than a connection carries.
    TooLong {
        /// The most a connection carries, in bytes: `[host] max_message_bytes`.
        limit: usize,
    },
    /// Nothing arrived in time; the link is still usable.
    Timeout,
    /// Either end closed, or the host stopped.
    Ended,
}

impl core::fmt::Display for LinkError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::TooLong { limit } => {
                return write!(
                    f,
                    "the message is longer than the {limit} bytes this host takes: raise max_message_bytes under [host] in {CONFIG_FILE}"
                );
            }
            Self::Timeout => "nothing arrived in time",
            Self::Ended => "the link has ended",
        })
    }
}

impl core::error::Error for LinkError {}

impl Link {
    fn error(&self, failure: Failure) -> LinkError {
        match failure {
            Failure::Timeout => LinkError::Timeout,
            Failure::Protocol => LinkError::TooLong { limit: self.max },
            _ => LinkError::Ended,
        }
    }
}

impl Link {
    /// Queues one message, in order, waiting up to 30 seconds while the other end holds 256 unread.
    ///
    /// # Errors
    ///
    /// [`LinkError::TooLong`] past `[host] max_message_bytes`, which ends nothing; [`LinkError::Ended`] once either end closed.
    pub fn send(&self, message: &[u8]) -> Result<(), LinkError> {
        self.put(message).map_err(|failure| self.error(failure))
    }

    /// The next message, or `None` once the other end closed and everything it sent was read. `None` for `timeout` waits
    /// without limit.
    ///
    /// # Errors
    ///
    /// [`LinkError::Timeout`] when nothing arrived in time, after which the link is still usable.
    pub fn receive(&self, timeout: Option<Duration>) -> Result<Option<Vec<u8>>, LinkError> {
        self.take(timeout).map_err(|failure| self.error(failure))
    }

    /// Ends both ends. For a served harness link, waits for the host to finish serving the connection. An unshared
    /// agent's account is released with its connection. Safe to call more than once.
    pub fn close(&self) {
        self.shut();
        if self.wait_for_host {
            let _finished = self
                .inbox
                .changed
                .wait_while(self.inbox.lock(), |state| !state.writer_finished)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// Ends both ends and waits, on any client link, until the host has finished serving it: whatever starts next in the same
    /// folder or on the same login finds the program gone.
    pub(crate) fn end(&self) {
        self.shut();
        let (state, waited) = self
            .inbox
            .changed
            .wait_timeout_while(self.inbox.lock(), END_WAIT, |state| !state.writer_finished)
            .unwrap_or_else(PoisonError::into_inner);
        drop(state);
        if waited.timed_out() {
            tracing::warn!("a connection was still being served {END_WAIT:?} after it was closed");
        }
    }
}

impl Channel for Link {
    fn send(&self, message: &[u8]) -> Result<(), Failure> {
        self.put(message)
    }

    fn receive(&self, timeout: Option<Duration>) -> Result<Option<Vec<u8>>, Failure> {
        self.take(timeout)
    }

    fn close(&self) {
        Self::close(self);
    }

    fn wake(&self) {
        self.inbox.lock().woken = true;
        self.inbox.changed.notify_all();
    }

    fn unwake(&self) {
        self.inbox.lock().woken = false;
    }

    fn can_wake(&self) -> bool {
        true
    }

    fn is_closed(&self) -> bool {
        let incoming = self.inbox.lock();
        if self.wait_for_host {
            return incoming.writer_finished;
        }
        let incoming_closed = incoming.closed;
        drop(incoming);
        self.host_stopped() || incoming_closed || self.outbox.lock().closed
    }
}

impl Link {
    fn put(&self, message: &[u8]) -> Result<(), Failure> {
        if message.len() > self.max {
            return Err(Failure::Protocol);
        }
        let until = Instant::now() + SEND_LIMIT;
        let mut state = self.outbox.lock();
        loop {
            // Closing either end closes both queues, so this one says it.
            if state.closed {
                return Err(Failure::PathLost);
            }
            if state.messages.len() < QUEUED {
                state.messages.push_back(message.to_vec());
                drop(state);
                self.outbox.changed.notify_all();
                return Ok(());
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(Failure::NoProgress);
            }
            state = self
                .outbox
                .changed
                .wait_timeout(state, left.min(POLL))
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    fn take(&self, timeout: Option<Duration>) -> Result<Option<Vec<u8>>, Failure> {
        let until = timeout.map(|timeout| Instant::now() + timeout);
        let mut state = self.inbox.lock();
        loop {
            if let Some(message) = state.messages.pop_front() {
                state.woken = false;
                drop(state);
                self.inbox.changed.notify_all();
                return Ok(Some(message));
            }
            if state.closed && (!self.wait_for_host || state.writer_finished) {
                return Ok(None);
            }
            if self.host_stopped() {
                drop(state);
                self.shut();
                return Ok(None);
            }
            if core::mem::take(&mut state.woken) {
                return Err(Failure::Timeout);
            }
            let slice = match until {
                Some(until) => {
                    let left = until.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        return Err(Failure::Timeout);
                    }
                    left.min(POLL)
                }
                None => POLL,
            };
            state = self
                .inbox
                .changed
                .wait_timeout(state, slice)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    fn shut(&self) {
        self.inbox.close();
        self.outbox.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ends() -> (Link, Link, Arc<AtomicBool>) {
        let stopped = Arc::new(AtomicBool::new(false));
        let (client, host) = pair(16, Arc::clone(&stopped));
        (client, host, stopped)
    }

    #[test]
    fn messages_arrive_whole_and_in_order_both_ways() {
        let (client, host, _) = ends();
        client.send(b"one").expect("sent");
        client.send(b"two").expect("sent");
        host.send(b"back").expect("sent");
        assert_eq!(host.receive(None), Ok(Some(b"one".to_vec())));
        assert_eq!(host.receive(None), Ok(Some(b"two".to_vec())));
        assert_eq!(client.receive(None), Ok(Some(b"back".to_vec())));
    }

    #[test]
    fn a_read_with_nothing_waiting_times_out_and_the_link_stays_usable() {
        let (client, host, _) = ends();
        assert_eq!(
            host.receive(Some(Duration::from_millis(20))),
            Err(LinkError::Timeout)
        );
        client.send(b"late").expect("sent");
        assert_eq!(host.receive(None), Ok(Some(b"late".to_vec())));
    }

    #[test]
    fn a_woken_read_ends_early_and_the_link_stays_usable() {
        let (client, host, _) = ends();
        assert!(host.can_wake());
        host.wake();
        assert_eq!(host.receive(None), Err(LinkError::Timeout));
        host.wake();
        host.unwake();
        client.send(b"still").expect("sent");
        assert_eq!(host.receive(None), Ok(Some(b"still".to_vec())));
    }

    #[test]
    fn closing_one_end_lets_the_other_read_what_was_sent_then_ends_it() {
        let (client, host, _) = ends();
        client.send(b"last").expect("sent");
        client.close();
        assert_eq!(host.receive(None), Ok(Some(b"last".to_vec())));
        assert_eq!(host.receive(None), Ok(None));
        assert_eq!(host.send(b"x"), Err(LinkError::Ended));
    }

    #[test]
    fn a_served_clients_close_waits_for_the_host_to_finish() {
        let (client, host, _) = ends();
        let client = Arc::new(client.waiting_for_host());
        let closing = {
            let client = Arc::clone(&client);
            std::thread::spawn(move || client.close())
        };
        assert_eq!(host.receive(None), Ok(None));
        assert_eq!(
            client.receive(Some(Duration::ZERO)),
            Err(LinkError::Timeout)
        );
        assert!(!client.is_closed());
        assert!(!closing.is_finished());
        drop(host);
        closing.join().expect("closed");
        assert_eq!(client.receive(None), Ok(None));
        assert!(client.is_closed());
    }

    #[test]
    fn ending_a_link_waits_for_the_host_to_finish_with_it() {
        let (client, host, _) = ends();
        let ending = std::thread::spawn(move || client.end());
        assert_eq!(host.receive(None), Ok(None));
        std::thread::sleep(Duration::from_millis(100));
        assert!(!ending.is_finished(), "the host still has its end");
        drop(host);
        ending.join().expect("ended");
    }

    #[test]
    fn a_message_over_the_limit_is_refused_and_ends_nothing() {
        let (client, host, _) = ends();
        assert_eq!(client.send(&[0; 17]), Err(LinkError::TooLong { limit: 16 }));
        client.send(&[0; 16]).expect("at the limit");
        assert_eq!(host.receive(None), Ok(Some(vec![0; 16])));
    }

    #[test]
    fn the_hosts_end_closes_when_the_host_stops_and_the_clients_does_not_wait_for_it() {
        let (client, host, stopped) = ends();
        let reading = std::thread::spawn(move || host.receive(None));
        stopped.store(true, Ordering::SeqCst);
        assert_eq!(reading.join().expect("no panic"), Ok(None));
        assert_eq!(client.receive(None), Ok(None));
    }

    #[test]
    fn a_full_queue_makes_the_sender_wait_for_the_reader() {
        let (client, host, _) = ends();
        for _ in 0..QUEUED {
            client.send(b"m").expect("room");
        }
        let sending = std::thread::spawn(move || client.send(b"more"));
        std::thread::sleep(Duration::from_millis(100));
        assert!(!sending.is_finished(), "it waits while the queue is full");
        assert_eq!(host.receive(None), Ok(Some(b"m".to_vec())));
        assert_eq!(sending.join().expect("no panic"), Ok(()));
    }
}
