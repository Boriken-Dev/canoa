//! A CONNECT to a host an identity names: the proxy ends the program's TLS with a certificate of its own authority and makes the
//! service's TLS itself, presenting the identity, then carries the decrypted bytes between the two. Nothing is parsed, changed or
//! kept; the proxy holds the plaintext of these connections for as long as it carries them, which is why only the hosts a person
//! names are ever handled this way.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "sockets, threads and I/O are std's"
)]

use std::io::{self, Cursor, Read as _, Write as _};
use std::net::{IpAddr, Shutdown, TcpStream};
use std::sync::{Arc, Mutex, PoisonError};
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

/// One end of the carried connection: its TLS and the socket its bytes leave by. Writing keeps the lock, so what two threads send
/// is never mixed.
struct Half {
    tls: Connection,
    out: TcpStream,
}

impl Half {
    fn flush(&mut self) -> io::Result<()> {
        while self.tls.wants_write() {
            self.tls.write_tls(&mut self.out)?;
        }
        Ok(())
    }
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
    let program = Arc::new(Mutex::new(Half {
        tls: program,
        out: program_out,
    }));
    let upstream = Arc::new(Mutex::new(Half {
        tls: upstream,
        out: upstream_out,
    }));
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

fn locked(half: &Arc<Mutex<Half>>) -> std::sync::MutexGuard<'_, Half> {
    half.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Reads `input` (the encrypted bytes of `from`'s peer), decrypts them with `from`, and writes the plaintext through `to`.
fn forward(mut input: TcpStream, from: &Arc<Mutex<Half>>, to: &Arc<Mutex<Half>>) {
    let mut wire = vec![0_u8; 16 * 1024];
    let mut clear = vec![0_u8; 16 * 1024];
    let mut first = true;
    loop {
        let mut plain = Vec::new();
        let mut ended = false;
        // The read never holds a lock: the other direction writes through this end meanwhile.
        let read = if first {
            None
        } else {
            match input.read(&mut wire) {
                Ok(0) | Err(_) => break,
                Ok(read) => Some(read),
            }
        };
        {
            let mut half = locked(from);
            match read {
                // What the handshake left decrypted is passed on before anything more is read.
                None => {
                    first = false;
                    ended = drain(&mut half, &mut clear, &mut plain);
                }
                Some(read) => {
                    let mut cursor = Cursor::new(&wire[..read]);
                    while usize::try_from(cursor.position()).is_ok_and(|taken| taken < read) {
                        let before = cursor.position();
                        if half.tls.read_tls(&mut cursor).is_err() {
                            ended = true;
                            break;
                        }
                        if half.tls.process_new_packets().is_err() {
                            let _ = half.flush();
                            ended = true;
                            break;
                        }
                        if drain(&mut half, &mut clear, &mut plain) {
                            ended = true;
                            break;
                        }
                        if cursor.position() == before {
                            break;
                        }
                    }
                    if half.flush().is_err() {
                        ended = true;
                    }
                }
            }
        }
        if !plain.is_empty() {
            let mut half = locked(to);
            if half.tls.writer().write_all(&plain).is_err() || half.flush().is_err() {
                break;
            }
        }
        if ended {
            break;
        }
    }
    let mut half = locked(to);
    half.tls.send_close_notify();
    let _ = half.flush();
    let _ = half.out.shutdown(Shutdown::Write);
    let _ = input.shutdown(Shutdown::Read);
}

/// Moves what `half` has decrypted into `plain`; whether its peer has ended.
fn drain(half: &mut Half, buffer: &mut [u8], plain: &mut Vec<u8>) -> bool {
    loop {
        match half.tls.reader().read(buffer) {
            Ok(0) => return true,
            Ok(read) => plain.extend_from_slice(&buffer[..read]),
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => return false,
            Err(_) => return true,
        }
    }
}
