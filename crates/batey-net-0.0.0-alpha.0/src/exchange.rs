//! One request whose body goes out as the caller writes it and whose reply is read as it comes. A thread of its own sends the
//! request and pumps the reply into a short queue, so a slow reader holds that one thread and no more.

use core::fmt;
use core::time::Duration;
use std::io::{self, Cursor, Read};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;

use guatiao::library::ProviderError;
use url::Url;

use crate::client::{self, Gate, Outgoing};
use crate::http::{HttpHead, HttpRequest, READ_TIMEOUT_MS, ReachExchange, failure, word};
use crate::network::Network;

/// How many pieces of a request's body, or of a reply's, wait for the other side.
const QUEUED: usize = 8;
/// How much of a reply one read of the connection takes.
const PIECE: usize = 16 * 1024;

/// What the reply's thread sends.
enum Piece {
    Data(Vec<u8>),
    End,
    Failed(ProviderError),
}

/// The request's body, as the provider writes it: the part the request carried, then what `write` gives.
struct Upload {
    first: Cursor<Vec<u8>>,
    current: Cursor<Vec<u8>>,
    pieces: Receiver<Vec<u8>>,
    wait: Option<Duration>,
    cancelled: Arc<AtomicBool>,
}

impl Read for Upload {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        loop {
            for part in [&mut self.first, &mut self.current] {
                let read = part.read(buffer)?;
                if read > 0 {
                    return Ok(read);
                }
            }
            if self.cancelled.load(Ordering::SeqCst) {
                return Err(io::Error::new(
                    io::ErrorKind::ConnectionAborted,
                    "cancelled",
                ));
            }
            let next = match self.wait {
                Some(wait) => match self.pieces.recv_timeout(wait) {
                    Ok(piece) => piece,
                    Err(RecvTimeoutError::Timeout) => {
                        return Err(io::Error::new(
                            io::ErrorKind::TimedOut,
                            "the body was not written in time",
                        ));
                    }
                    Err(RecvTimeoutError::Disconnected) => return Ok(0),
                },
                None => match self.pieces.recv() {
                    Ok(piece) => piece,
                    Err(_) => return Ok(0),
                },
            };
            self.current = Cursor::new(next);
        }
    }
}

/// What the caller holds, and what cancelling ends.
struct Core {
    /// The request body's way in; gone once the body is ended.
    upload: Mutex<Option<SyncSender<Vec<u8>>>>,
    /// Whether the request has a body to write.
    writable: bool,
    head: Mutex<Waiting>,
    reply: Mutex<Incoming>,
    cancelled: Arc<AtomicBool>,
    ended: AtomicBool,
}

/// The reply's head: still to come, or here.
enum Waiting {
    Coming(Receiver<Result<HttpHead, ProviderError>>),
    Here(HttpHead),
    Failed,
}

/// The reply's body as it has come.
struct Incoming {
    pieces: Receiver<Piece>,
    left: Vec<u8>,
    at: usize,
    over: bool,
}

impl Core {
    fn cancel_now(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        self.ended.store(true, Ordering::SeqCst);
        self.upload
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
    }
}

/// A request under way. Dropping it cancels it.
pub struct Exchange {
    core: Core,
    read_wait: Duration,
}

impl fmt::Debug for Exchange {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Exchange")
            .field("over", &self.is_over())
            .finish_non_exhaustive()
    }
}

impl Drop for Exchange {
    fn drop(&mut self) {
        self.core.cancel_now();
    }
}

/// Says whether an address may be asked, on the thread that sends the request: [`Gate`] for an exchange.
pub type OwnGate = Arc<dyn Fn(&Url) -> Result<(), ProviderError> + Send + Sync>;

/// Starts `request` on a thread of its own and gives the means to write its body and read its reply.
///
/// # Errors
///
/// The thread cannot be made. What the request meets comes from [`Exchange::finish`](ReachExchange::finish).
pub fn begin(
    network: Arc<Network>,
    mut request: HttpRequest,
    gate: Option<OwnGate>,
) -> Result<Exchange, ProviderError> {
    let cancelled = Arc::new(AtomicBool::new(false));
    let method = request.method.to_ascii_uppercase();
    let bodyless = request.body.is_none()
        && request.body_length.is_none()
        && matches!(method.as_str(), "GET" | "HEAD" | "OPTIONS");
    let wait = match request.read_timeout_ms {
        None => Some(Duration::from_millis(READ_TIMEOUT_MS)),
        Some(0) => None,
        Some(ms) => Some(Duration::from_millis(ms)),
    };
    let (upload, outgoing) = if bodyless {
        (None, Outgoing::Nothing)
    } else {
        let (send, pieces) = mpsc::sync_channel::<Vec<u8>>(QUEUED);
        let first = request.body.take().map(|bytes| bytes.0).unwrap_or_default();
        (
            Some(send),
            Outgoing::Stream(Box::new(Upload {
                first: Cursor::new(first),
                current: Cursor::new(Vec::new()),
                pieces,
                wait,
                cancelled: Arc::clone(&cancelled),
            })),
        )
    };
    let (head_send, head_receive) = mpsc::channel();
    let (piece_send, piece_receive) = mpsc::sync_channel::<Piece>(QUEUED);
    let stopped = Arc::clone(&cancelled);
    thread::Builder::new()
        .name("batey-net-http".to_owned())
        .spawn(move || {
            run(
                &network,
                &request,
                outgoing,
                &head_send,
                &piece_send,
                &stopped,
                gate.as_ref().map(|gate| &**gate as Gate<'_>),
            )
        })
        .map_err(|_| failure(word::IO, "a thread for the request cannot be made"))?;
    let core = Core {
        upload: Mutex::new(upload),
        writable: !bodyless,
        head: Mutex::new(Waiting::Coming(head_receive)),
        reply: Mutex::new(Incoming {
            pieces: piece_receive,
            left: Vec::new(),
            at: 0,
            over: false,
        }),
        cancelled,
        ended: AtomicBool::new(false),
    };
    Ok(Exchange {
        core,
        read_wait: wait.unwrap_or(Duration::MAX),
    })
}

/// The request's thread: sends it, gives the head, then the body in pieces until it ends or is cancelled.
fn run(
    network: &Network,
    request: &HttpRequest,
    outgoing: Outgoing,
    head: &mpsc::Sender<Result<HttpHead, ProviderError>>,
    pieces: &SyncSender<Piece>,
    cancelled: &AtomicBool,
    gate: Option<Gate<'_>>,
) {
    let mut reply = match client::send(network, request, outgoing, gate) {
        Ok(reply) => reply,
        Err(error) => {
            let _ = head.send(Err(error));
            return;
        }
    };
    if head.send(Ok(reply.head.clone())).is_err() {
        return;
    }
    let mut buffer = vec![0_u8; PIECE];
    while !cancelled.load(Ordering::SeqCst) {
        let piece = match reply.body.read(&mut buffer) {
            Ok(0) => Piece::End,
            Ok(read) => Piece::Data(buffer[..read].to_vec()),
            Err(error) => {
                let why = if error.kind() == io::ErrorKind::TimedOut {
                    failure(word::TIMEOUT, "the reply took longer than it was given")
                } else {
                    failure(word::CONNECT, "the reply did not finish arriving")
                };
                Piece::Failed(why)
            }
        };
        let last = !matches!(piece, Piece::Data(_));
        if pieces.send(piece).is_err() || last {
            return;
        }
    }
}

impl Exchange {
    /// Whether the reply has ended, or the request was cancelled.
    #[must_use]
    pub fn is_over(&self) -> bool {
        self.core.ended.load(Ordering::SeqCst)
    }

    fn usable(&self) -> Result<(), ProviderError> {
        if self.core.cancelled.load(Ordering::SeqCst) {
            return Err(failure(word::INVALID, "the request was cancelled"));
        }
        Ok(())
    }
}

impl ReachExchange for Exchange {
    fn write(&self, data: &[u8]) -> Result<u64, ProviderError> {
        self.usable()?;
        if !self.core.writable {
            return Err(failure(
                word::INVALID,
                "a request of this method with no length or body has none to write",
            ));
        }
        let sender = self
            .core
            .upload
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .ok_or_else(|| failure(word::INVALID, "the body is ended"))?;
        sender
            .send(data.to_vec())
            .map_err(|_| failure(word::IO, "the request ended before its body did"))?;
        Ok(data.len() as u64)
    }

    fn finish(&self) -> Result<HttpHead, ProviderError> {
        self.usable()?;
        self.core
            .upload
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        let mut head = self
            .core
            .head
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        match &*head {
            Waiting::Here(here) => return Ok(here.clone()),
            Waiting::Failed => {
                return Err(failure(word::IO, "the request had no reply"));
            }
            Waiting::Coming(_) => {}
        }
        let Waiting::Coming(coming) = core::mem::replace(&mut *head, Waiting::Failed) else {
            unreachable!("matched above");
        };
        match coming.recv() {
            Ok(Ok(here)) => {
                *head = Waiting::Here(here.clone());
                Ok(here)
            }
            Ok(Err(error)) => Err(error),
            Err(_) => Err(failure(word::IO, "the request ended with no reply")),
        }
    }

    fn read(&self, dst: &mut [u8], wait_ms: u64) -> Result<i64, ProviderError> {
        self.usable()?;
        if !matches!(
            *self
                .core
                .head
                .lock()
                .unwrap_or_else(PoisonError::into_inner),
            Waiting::Here(_)
        ) {
            return Err(failure(
                word::INVALID,
                "finish the request before reading its reply",
            ));
        }
        let mut reply = self
            .core
            .reply
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if reply.at >= reply.left.len() {
            if reply.over {
                return Ok(-1);
            }
            let wait = Duration::from_millis(wait_ms).min(self.read_wait);
            match reply.pieces.recv_timeout(wait) {
                Ok(Piece::Data(data)) => {
                    reply.left = data;
                    reply.at = 0;
                }
                Ok(Piece::End) | Err(RecvTimeoutError::Disconnected) => {
                    reply.over = true;
                    self.core.ended.store(true, Ordering::SeqCst);
                    return Ok(-1);
                }
                Ok(Piece::Failed(error)) => {
                    reply.over = true;
                    self.core.ended.store(true, Ordering::SeqCst);
                    return Err(error);
                }
                Err(RecvTimeoutError::Timeout) => return Ok(0),
            }
        }
        let count = dst.len().min(reply.left.len() - reply.at);
        dst[..count].copy_from_slice(&reply.left[reply.at..reply.at + count]);
        reply.at += count;
        Ok(i64::try_from(count).unwrap_or(i64::MAX))
    }

    fn cancel(&self) -> Result<(), ProviderError> {
        self.core.cancel_now();
        Ok(())
    }
}
