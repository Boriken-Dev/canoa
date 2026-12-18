//! A pipe or Unix socket as a [`Channel`]: coqui-transport-web's length-prefixed stream format, a little-endian `u32` length and
//! then the body, over a `coqui-transport-pipe` stream. It proves nobody: `auth::prove` runs on it as on any channel.

use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use core::time::Duration;
use std::io::{self, Read, Write};
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

use coqui_transport::{Channel, Failure};
use coqui_transport_pipe::{OsIdentity, ReadTimeout, WriteTimeout};
use coqui_transport_web::frame;

use crate::link_seal::Sealed;

pub use coqui_transport_pipe::{Error, Listener, PipeName, Stream};

/// The size of a frame's length prefix.
const PREFIX: usize = 4;
/// The most one read asks the system for.
const READ_CHUNK: usize = 64 * 1024;

/// What a receive has read of the frame in progress. It never holds bytes of a later frame: a read asks for no more than
/// the frame still needs.
#[derive(Debug, Default)]
struct Reading {
    buffer: Vec<u8>,
}

/// What a channel is carried on: a pipe or Unix socket, or a TCP stream that has proved its end (`link_proof`) and carries
/// its bytes in sealed records (`link_seal`).
#[derive(Debug)]
pub enum Wire {
    /// A pipe or Unix socket.
    Pipe(Stream),
    /// A TCP stream, proved and sealed.
    Sealed(Box<Sealed>),
}

impl From<Stream> for Wire {
    fn from(stream: Stream) -> Self {
        Self::Pipe(stream)
    }
}

impl From<Sealed> for Wire {
    fn from(stream: Sealed) -> Self {
        Self::Sealed(Box::new(stream))
    }
}

impl Wire {
    /// How long a read may wait, or for ever when `None`.
    ///
    /// # Errors
    ///
    /// When the system refuses the setting.
    pub fn set_read_timeout(&self, wait: Option<Duration>) -> io::Result<()> {
        match self {
            Self::Pipe(stream) => ReadTimeout::set_read_timeout(stream, wait),
            Self::Sealed(stream) => stream.set_read_timeout(wait),
        }
    }

    /// How long a write may make no progress, or for ever when `None`.
    ///
    /// # Errors
    ///
    /// When the system refuses the setting.
    pub fn set_write_timeout(&self, wait: Option<Duration>) -> io::Result<()> {
        match self {
            Self::Pipe(stream) => WriteTimeout::set_write_timeout(stream, wait),
            Self::Sealed(stream) => stream.set_write_timeout(wait),
        }
    }

    /// Ends both directions, which wakes a reader that waits.
    ///
    /// # Errors
    ///
    /// When the system refuses.
    pub fn shutdown(&self) -> io::Result<()> {
        match self {
            Self::Pipe(stream) => stream.shutdown(),
            Self::Sealed(stream) => stream.shutdown(),
        }
    }

    /// Says nothing more will be written, so the other end reads the rest and then the end of the stream. A pipe or socket has no
    /// half to end and goes on until [`Wire::shutdown`].
    pub fn finish(&self) {
        if let Self::Sealed(stream) = self {
            stream.finish();
        }
    }

    /// Who the system says is at the other end of a pipe or socket; a TCP stream has no such identity.
    ///
    /// # Errors
    ///
    /// When the system cannot say, and always for TCP.
    pub fn peer(&self) -> io::Result<OsIdentity> {
        match self {
            Self::Pipe(stream) => stream.peer(),
            Self::Sealed(_) => Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "a TCP stream has no operating-system peer",
            )),
        }
    }
}

impl Read for &Wire {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        match self {
            Wire::Pipe(stream) => (&*stream).read(buffer),
            Wire::Sealed(stream) => (&**stream).read(buffer),
        }
    }
}

impl Write for &Wire {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        match self {
            Wire::Pipe(stream) => (&*stream).write(buffer),
            Wire::Sealed(stream) => (&**stream).write(buffer),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            Wire::Pipe(stream) => (&*stream).flush(),
            Wire::Sealed(stream) => (&**stream).flush(),
        }
    }
}

/// One end of a pipe or Unix socket, speaking whole messages.
#[derive(Debug)]
pub struct PipeChannel {
    stream: Arc<Wire>,
    reading: Mutex<Reading>,
    writing: Mutex<()>,
    max_receive: AtomicUsize,
    max_send: AtomicUsize,
    closed: AtomicBool,
}

impl PipeChannel {
    /// Wraps a connected stream, taking messages of at most `max_message` bytes each way.
    #[must_use]
    pub fn new(stream: Stream, max_message: usize) -> Self {
        Self::over(Wire::Pipe(stream), max_message)
    }

    /// Wraps a connected stream of either kind, taking messages of at most `max_message` bytes each way.
    #[must_use]
    pub fn over(wire: Wire, max_message: usize) -> Self {
        Self {
            stream: Arc::new(wire),
            reading: Mutex::new(Reading::default()),
            writing: Mutex::new(()),
            max_receive: AtomicUsize::new(max_message),
            max_send: AtomicUsize::new(max_message),
            closed: AtomicBool::new(false),
        }
    }

    /// Connects to the pipe or socket `name`, taking messages of at most `max_message` bytes each way.
    ///
    /// # Errors
    ///
    /// [`Error::NotListening`] when nothing listens, [`Error::AccessDenied`] when the system refuses this user, and the other
    /// ways a connect fails.
    pub fn connect(name: &PipeName, max_message: usize) -> Result<Self, Error> {
        Stream::connect(name).map(|stream| Self::new(stream, max_message))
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

fn failure_of(error: &io::Error) -> Failure {
    match error.kind() {
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => Failure::Timeout,
        _ => Failure::PathLost,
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
            if failure_of(&error) == Failure::Timeout {
                Failure::NoProgress
            } else {
                Failure::PathLost
            }
        })
    }

    fn receive(&self, timeout: Option<Duration>) -> Result<Option<Vec<u8>>, Failure> {
        let deadline = timeout.and_then(|limit| Instant::now().checked_add(limit));
        let mut reading = self.reading.lock().unwrap_or_else(PoisonError::into_inner);
        let buffer = &mut reading.buffer;
        loop {
            let wanted = if buffer.len() < PREFIX {
                PREFIX - buffer.len()
            } else {
                let mut prefix = [0_u8; PREFIX];
                prefix.copy_from_slice(&buffer[..PREFIX]);
                let size = usize::try_from(u32::from_le_bytes(prefix)).unwrap_or(usize::MAX);
                if size == 0 || size > self.max_receive.load(Ordering::SeqCst) {
                    buffer.clear();
                    self.close();
                    return Err(Failure::Protocol);
                }
                let missing = PREFIX + size - buffer.len();
                if missing == 0 {
                    let body = buffer.split_off(PREFIX);
                    buffer.clear();
                    return Ok(Some(body));
                }
                missing
            };
            let wait = match deadline {
                None => None,
                Some(at) => {
                    let left = at.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        return Err(Failure::Timeout);
                    }
                    Some(left)
                }
            };
            if self.stream.set_read_timeout(wait).is_err() {
                self.close();
                return Err(Failure::PathLost);
            }
            let have = buffer.len();
            buffer.resize(have + wanted.min(READ_CHUNK), 0);
            match (&*self.stream).read(&mut buffer[have..]) {
                Ok(0) => {
                    buffer.truncate(have);
                    return if have == 0 {
                        Ok(None)
                    } else {
                        // The peer left in the middle of a message.
                        self.close();
                        Err(Failure::PathLost)
                    };
                }
                Ok(read) => buffer.truncate(have + read),
                Err(error) => {
                    buffer.truncate(have);
                    match error.kind() {
                        io::ErrorKind::Interrupted => {}
                        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => {
                            return Err(Failure::Timeout);
                        }
                        _ => {
                            self.close();
                            return Err(Failure::PathLost);
                        }
                    }
                }
            }
        }
    }

    fn close(&self) {
        if !self.closed.swap(true, Ordering::SeqCst) {
            let _ = self.stream.shutdown();
        }
    }

    fn is_closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }

    fn set_max_message(&self, bytes: usize) {
        self.max_receive.store(bytes, Ordering::SeqCst);
        self.max_send.store(bytes, Ordering::SeqCst);
    }

    fn set_max_receive(&self, bytes: usize) {
        self.max_receive.store(bytes, Ordering::SeqCst);
    }

    fn set_max_send(&self, bytes: usize) {
        self.max_send.store(bytes, Ordering::SeqCst);
    }
}
