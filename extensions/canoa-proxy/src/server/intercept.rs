//! A CONNECT to a host an identity names: the proxy ends the program's TLS with a certificate of its own authority and makes the
//! service's TLS itself, presenting the identity, then carries the decrypted bytes between the two. Nothing is parsed, changed or
//! kept; the proxy holds the plaintext of these connections for as long as it carries them, which is why only the hosts a person
//! names are ever handled this way.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "sockets, threads and I/O are std's"
)]

use std::collections::VecDeque;
use std::io::{self, Cursor, Read as _, Write as _};
use std::net::{IpAddr, Shutdown, TcpStream};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use rustls::pki_types::ServerName;
use rustls::{ClientConfig, ClientConnection, Connection, ServerConnection};

use crate::authority::Authority;
use crate::identity::Identity;

/// How long the program has to finish its TLS handshake.
const HANDSHAKE: Duration = Duration::from_secs(15);

/// The hosts an identity is presented to, and the identity.
#[derive(Clone)]
pub(super) struct Rule {
    pub(super) hosts: Vec<String>,
    /// The identity, or why it cannot be used.
    pub(super) identity: Result<Arc<Identity>, String>,
}

/// Whether `pattern` (a name, `*.name` for the name and what is under it, or an address) names `host`.
pub(super) fn names(pattern: &str, host: &str) -> bool {
    let pattern = pattern.trim_end_matches('.').to_ascii_lowercase();
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    match pattern.strip_prefix("*.") {
        Some(base) => {
            host == base
                || (host.parse::<IpAddr>().is_err()
                    && host
                        .strip_suffix(base)
                        .is_some_and(|front| front.ends_with('.')))
        }
        None => match (pattern.parse::<IpAddr>(), host.parse::<IpAddr>()) {
            (Ok(left), Ok(right)) => left == right,
            _ => pattern == host,
        },
    }
}

/// What a connection that ends here is made of.
pub(super) struct Ending<'a> {
    pub(super) client: TcpStream,
    /// What the program sent after its request's head, which belongs to its TLS.
    pub(super) already: &'a [u8],
    pub(super) remote: TcpStream,
    pub(super) host: &'a str,
    pub(super) service: Arc<ClientConfig>,
    pub(super) authority: &'a Authority,
}

/// Why a connection could not be ended here, for the `502` the program is given.
pub(super) fn end_here(ending: Ending<'_>) -> Result<(), String> {
    let Ending {
        mut client,
        already,
        remote,
        host,
        service,
        authority,
    } = ending;
    let answer = authority.answer(host)?;
    let name = ServerName::try_from(host.to_owned())
        .map_err(|_| format!("{host} is not a name TLS can be made to"))?;
    let mut upstream = Connection::from(
        ClientConnection::new(service, name)
            .map_err(|error| format!("{host}: its TLS could not begin: {error}"))?,
    );
    let mut remote = remote;
    remote
        .set_read_timeout(Some(HANDSHAKE))
        .and_then(|()| remote.set_write_timeout(Some(HANDSHAKE)))
        .map_err(|error| error.to_string())?;
    while upstream.is_handshaking() {
        upstream
            .complete_io(&mut remote)
            .map_err(|error| format!("{host}: its TLS failed: {error}"))?;
    }
    remote
        .set_read_timeout(None)
        .and_then(|()| remote.set_write_timeout(None))
        .map_err(|error| error.to_string())?;

    client
        .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
        .map_err(|error| error.to_string())?;
    let mut program = Connection::from(
        ServerConnection::new(answer)
            .map_err(|error| format!("its TLS could not begin: {error}"))?,
    );
    let mut fed = Cursor::new(already);
    while usize::try_from(fed.position()).is_ok_and(|taken| taken < already.len()) {
        let before = fed.position();
        program
            .read_tls(&mut fed)
            .map_err(|error| error.to_string())?;
        program
            .process_new_packets()
            .map_err(|error| error.to_string())?;
        if fed.position() == before {
            break;
        }
    }
    client
        .set_read_timeout(Some(HANDSHAKE))
        .and_then(|()| client.set_write_timeout(Some(HANDSHAKE)))
        .map_err(|error| error.to_string())?;
    while program.is_handshaking() {
        program
            .complete_io(&mut client)
            .map_err(|error| error.to_string())?;
    }
    client
        .set_read_timeout(None)
        .and_then(|()| client.set_write_timeout(None))
        .map_err(|error| error.to_string())?;
    carry(program, client, upstream, remote);
    Ok(())
}

/// How many encrypted bytes may wait to be written to one end before the direction that feeds it stops reading.
const QUEUED_LIMIT: usize = 16 * 1024 * 1024;

#[derive(Default)]
struct Queue {
    chunks: VecDeque<Vec<u8>>,
    bytes: usize,
    /// Nothing more will be pushed: write what is queued, then end the socket's writing side.
    closed: bool,
    /// A write failed: the socket is gone.
    failed: bool,
}

/// What waits to be written to one socket, in order, and the thread that writes it. No lock of the TLS is held while that thread
/// blocks on the socket, so the direction that reads the socket can always run.
struct Outbox {
    queue: Mutex<Queue>,
    changed: Condvar,
}

impl Outbox {
    fn start(mut socket: TcpStream) -> Arc<Self> {
        let outbox = Arc::new(Self {
            queue: Mutex::new(Queue::default()),
            changed: Condvar::new(),
        });
        let writer = Arc::clone(&outbox);
        let spawned = thread::Builder::new()
            .name("canoa-proxy-writer".to_owned())
            .spawn(move || {
                loop {
                    let chunk = {
                        let mut queue = writer.lock();
                        loop {
                            if let Some(chunk) = queue.chunks.pop_front() {
                                break Some(chunk);
                            }
                            if queue.closed || queue.failed {
                                break None;
                            }
                            queue = writer
                                .changed
                                .wait(queue)
                                .unwrap_or_else(PoisonError::into_inner);
                        }
                    };
                    let Some(chunk) = chunk else { break };
                    let written = socket.write_all(&chunk);
                    let mut queue = writer.lock();
                    queue.bytes = queue.bytes.saturating_sub(chunk.len());
                    if written.is_err() {
                        queue.failed = true;
                        queue.chunks.clear();
                        queue.bytes = 0;
                    }
                    writer.changed.notify_all();
                }
                let _ = socket.shutdown(Shutdown::Write);
            });
        if spawned.is_err() {
            outbox.lock().failed = true;
        }
        outbox
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Queues `bytes`; false when the socket can no longer be written.
    fn push(&self, bytes: Vec<u8>) -> bool {
        let mut queue = self.lock();
        if queue.failed {
            return false;
        }
        queue.bytes += bytes.len();
        queue.chunks.push_back(bytes);
        self.changed.notify_all();
        true
    }

    /// Waits until what is queued is under the limit; false when the socket can no longer be written.
    fn wait_room(&self) -> bool {
        let mut queue = self.lock();
        while queue.bytes > QUEUED_LIMIT && !queue.failed {
            queue = self
                .changed
                .wait(queue)
                .unwrap_or_else(PoisonError::into_inner);
        }
        !queue.failed
    }

    /// No more will be pushed.
    fn close(&self) {
        self.lock().closed = true;
        self.changed.notify_all();
    }
}

/// One end of the carried connection: its TLS, which a lock guards while bytes are put through it, and where its output goes.
struct Half {
    tls: Mutex<Connection>,
    outbox: Arc<Outbox>,
}

/// Puts what `tls` has to send in its half's outbox; false when the socket is gone.
fn flush(tls: &mut Connection, outbox: &Outbox) -> bool {
    let mut bytes = Vec::new();
    while tls.wants_write() {
        if tls.write_tls(&mut bytes).is_err() {
            return false;
        }
    }
    bytes.is_empty() || outbox.push(bytes)
}

/// Carries what each end says, decrypted, to the other until either ends.
fn carry(
    program: Connection,
    program_socket: TcpStream,
    upstream: Connection,
    upstream_socket: TcpStream,
) {
    let (Ok(program_in), Ok(upstream_in), Ok(program_out), Ok(upstream_out)) = (
        program_socket.try_clone(),
        upstream_socket.try_clone(),
        program_socket.try_clone(),
        upstream_socket.try_clone(),
    ) else {
        return;
    };
    let program = Arc::new(Half {
        tls: Mutex::new(program),
        outbox: Outbox::start(program_out),
    });
    let upstream = Arc::new(Half {
        tls: Mutex::new(upstream),
        outbox: Outbox::start(upstream_out),
    });
    let (from_program, to_upstream) = (Arc::clone(&program), Arc::clone(&upstream));
    let spawned = thread::Builder::new()
        .name("canoa-proxy-ended".to_owned())
        .spawn(move || forward(program_in, &from_program, &to_upstream));
    forward(upstream_in, &upstream, &program);
    if let Ok(handle) = spawned {
        let _ = handle.join();
    }
    for socket in [&program_socket, &upstream_socket] {
        let _ = socket.shutdown(Shutdown::Both);
    }
}

fn locked(half: &Half) -> std::sync::MutexGuard<'_, Connection> {
    half.tls.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Reads `input` (the encrypted bytes of `from`'s peer), decrypts them with `from`, and writes the plaintext through `to`. Neither
/// lock is held while a socket is read or written, and the two are never held together.
fn forward(mut input: TcpStream, from: &Half, to: &Half) {
    let mut wire = vec![0_u8; 16 * 1024];
    let mut clear = vec![0_u8; 16 * 1024];
    let mut first = true;
    loop {
        let mut plain = Vec::new();
        let mut ended = false;
        let read = if first {
            None
        } else {
            match input.read(&mut wire) {
                Ok(0) | Err(_) => break,
                Ok(read) => Some(read),
            }
        };
        {
            let mut tls = locked(from);
            match read {
                // What the handshake left decrypted is passed on before anything more is read.
                None => {
                    first = false;
                    ended = drain(&mut tls, &mut clear, &mut plain);
                }
                Some(read) => {
                    let mut cursor = Cursor::new(&wire[..read]);
                    while usize::try_from(cursor.position()).is_ok_and(|taken| taken < read) {
                        let before = cursor.position();
                        if tls.read_tls(&mut cursor).is_err() {
                            ended = true;
                            break;
                        }
                        if tls.process_new_packets().is_err() {
                            let _ = flush(&mut tls, &from.outbox);
                            ended = true;
                            break;
                        }
                        if drain(&mut tls, &mut clear, &mut plain) {
                            ended = true;
                            break;
                        }
                        if cursor.position() == before {
                            break;
                        }
                    }
                    if !flush(&mut tls, &from.outbox) {
                        ended = true;
                    }
                }
            }
        }
        if !plain.is_empty() {
            let mut tls = locked(to);
            if tls.writer().write_all(&plain).is_err() || !flush(&mut tls, &to.outbox) {
                break;
            }
        }
        if ended || !to.outbox.wait_room() {
            break;
        }
    }
    let mut tls = locked(to);
    tls.send_close_notify();
    let _ = flush(&mut tls, &to.outbox);
    to.outbox.close();
    let _ = input.shutdown(Shutdown::Read);
}

/// Moves what `tls` has decrypted into `plain`; whether its peer has ended.
fn drain(tls: &mut Connection, buffer: &mut [u8], plain: &mut Vec<u8>) -> bool {
    loop {
        match tls.reader().read(buffer) {
            Ok(0) => return true,
            Ok(read) => plain.extend_from_slice(&buffer[..read]),
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => return false,
            Err(_) => return true,
        }
    }
}
