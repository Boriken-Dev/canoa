//! A pipe or Unix socket as a [`Channel`]: coqui-transport-web's length-prefixed stream format, a little-endian `u32` length and
//! then the body, over a `coqui-transport-pipe` stream. `coqui-transport`'s `StreamChannel` reads it, so a waiting receive can
//! be woken; a send is written whole on the caller's thread. It proves nobody: `auth::prove` runs on it as on any channel.

use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicUsize, Ordering};
use core::time::Duration;
use std::io::{self, Read, Write};
use std::sync::{Mutex, PoisonError};

use coqui_builder::builder::BuildError;
use coqui_transport::frame::LengthPrefix;
use coqui_transport::{
    Channel, Failure, Halves, Interrupt, Split, StreamChannel, StreamChannelBuilder,
};
use coqui_transport_pipe::{OsIdentity, ReadTimeout};
use coqui_transport_web::frame;

pub use coqui_transport_pipe::{Error, Listener, PipeName, Stream};

/// What the side that answers a proof receives before its session begins: Noise XX's first message and its third. A channel
/// that reads ahead stages the session's bound behind them, since a caller sends its first request right behind its last
/// proof message.
pub(crate) const PROOF_MESSAGES: usize = 2;

/// The stream as the channel's reader thread holds it.
struct Incoming(Arc<Stream>);

impl Read for Incoming {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        (&*self.0).read(buffer)
    }
}

impl Split for Incoming {
    type Reader = Self;
    /// Unused: a send is written on the caller's thread.
    type Writer = io::Sink;

    fn split(self) -> io::Result<Halves<Self, io::Sink>> {
        let ending = Arc::clone(&self.0);
        Ok(
            Halves::new(self, io::sink()).interrupt(Interrupt::new(move || {
                let _ = ending.shutdown();
            })),
        )
    }
}

/// One end of a pipe or Unix socket, speaking whole messages.
#[derive(Debug)]
pub struct PipeChannel {
    stream: Arc<Stream>,
    /// Reads the stream; nothing is sent through it.
    reading: StreamChannel,
    writing: Mutex<()>,
    max_send: AtomicUsize,
}

impl PipeChannel {
    /// Wraps a connected stream, taking messages of at most `max_message` bytes each way.
    ///
    /// # Errors
    ///
    /// When the stream cannot be given to a reader thread.
    pub fn new(stream: Stream, max_message: usize) -> io::Result<Self> {
        // The reader waits for as long as the link lives: an idle link wakes nobody.
        ReadTimeout::set_read_timeout(&stream, None)?;
        let stream = Arc::new(stream);
        let reading = StreamChannelBuilder::new()
            .codec(LengthPrefix::u32_le().refuse_empty())
            .max_message(max_message)
            // Nothing more is read until the last message is taken, so a slow reader holds the peer back.
            .pending(1)
            .linger(Duration::ZERO)
            .stream(Incoming(Arc::clone(&stream)))
            .build()
            .map_err(|error| match error {
                BuildError::Failed(error) => error,
                _ => io::Error::other("the pipe's channel could not be made"),
            })?;
        Ok(Self {
            stream,
            reading,
            writing: Mutex::new(()),
            max_send: AtomicUsize::new(max_message),
        })
    }

    /// Connects to the pipe or socket `name`, taking messages of at most `max_message` bytes each way.
    ///
    /// # Errors
    ///
    /// [`Error::NotListening`] when nothing listens, [`Error::AccessDenied`] when the system refuses this user, and the other
    /// ways a connect fails.
    pub fn connect(name: &PipeName, max_message: usize) -> Result<Self, Error> {
        Ok(Self::new(Stream::connect(name)?, max_message)?)
    }

    /// Who the system says is at the other end of a pipe or socket. Information for a log; the key proof is what admits a peer.
    ///
    /// # Errors
    ///
    /// When the system cannot say.
    pub fn peer(&self) -> io::Result<OsIdentity> {
        self.stream.peer()
    }
}

impl Channel for PipeChannel {
    fn send(&self, message: &[u8]) -> Result<(), Failure> {
        let framed = frame::encode(message, self.max_send.load(Ordering::SeqCst))
            .map_err(|_| Failure::Protocol)?;
        let _writing = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        (&*self.stream).write_all(&framed).map_err(|error| {
            // A write cut short leaves the stream between two frames' bytes, so nothing more can follow it.
            self.close();
            match error.kind() {
                io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => Failure::NoProgress,
                _ => Failure::PathLost,
            }
        })
    }

    fn receive(&self, timeout: Option<Duration>) -> Result<Option<Vec<u8>>, Failure> {
        self.reading.receive(timeout)
    }

    fn close(&self) {
        // First, so a send blocked on a peer that reads nothing returns, and closing never waits for that peer.
        let _ = self.stream.shutdown();
        self.reading.close();
    }

    fn wake(&self) {
        self.reading.wake();
    }

    fn unwake(&self) {
        self.reading.unwake();
    }

    fn can_wake(&self) -> bool {
        self.reading.can_wake()
    }

    fn is_closed(&self) -> bool {
        self.reading.is_closed()
    }

    fn set_max_message(&self, bytes: usize) {
        self.reading.set_max_receive(bytes);
        self.max_send.store(bytes, Ordering::SeqCst);
    }

    fn set_max_receive(&self, bytes: usize) {
        self.reading.set_max_receive(bytes);
    }

    fn set_max_receive_after(&self, messages: usize, bytes: usize) -> Result<(), Failure> {
        self.reading.set_max_receive_after(messages, bytes)
    }

    fn set_pending(&self, messages: usize) -> Result<(), Failure> {
        self.reading.set_pending(messages)
    }

    fn set_max_send(&self, bytes: usize) {
        self.max_send.store(bytes, Ordering::SeqCst);
    }
}
