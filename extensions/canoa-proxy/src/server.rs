//! The proxy itself: a small HTTP CONNECT proxy on loopback.
//!
//! It answers `CONNECT host:port` with a tunnel to that address, or through an upstream proxy it is given, and only to a request that
//! carries the credential (`Proxy-Authorization: Basic`, the user `canoa`), so another program of this computer that finds the port
//! cannot use it. It reads no certificate, changes no bytes and keeps no log of what it carries.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "sockets and threads are std's"
)]

use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs as _};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

/// The user name a client gives with the credential.
pub const USER: &str = "canoa";

/// The longest request head read, in bytes.
const MAX_HEAD: usize = 16 * 1024;

/// How long a tunnel is made for.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

/// An upstream proxy the tunnels go through.
#[derive(Clone)]
#[non_exhaustive]
pub struct Upstream {
    /// Its address, `host:port`.
    pub address: String,
    /// The login it is given: a user and a password.
    pub login: Option<(String, String)>,
}

impl core::fmt::Debug for Upstream {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Upstream")
            .field("address", &self.address)
            .field("login", &self.login.as_ref().map(|(user, _)| user))
            .finish()
    }
}

impl Upstream {
    /// The proxy at `address`, with no login.
    #[must_use]
    pub fn at(address: impl Into<String>) -> Self {
        Self {
            address: address.into(),
            login: None,
        }
    }

    /// This proxy, with a login.
    #[must_use]
    pub fn logging_in(mut self, user: impl Into<String>, password: impl Into<String>) -> Self {
        self.login = Some((user.into(), password.into()));
        self
    }
}

/// What a proxy is set up with.
#[derive(Clone)]
#[non_exhaustive]
pub struct Settings {
    /// The credential a client must give as its password; none lets any program of this computer use the proxy.
    pub credential: Option<String>,
    /// The proxy the tunnels go through, when they do not go straight out.
    pub upstream: Option<Upstream>,
}

impl core::fmt::Debug for Settings {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Settings")
            .field("credential", &self.credential.as_ref().map(|_| ".."))
            .field("upstream", &self.upstream)
            .finish()
    }
}

impl Settings {
    /// A proxy that goes straight out and asks for `credential`.
    #[must_use]
    pub fn new(credential: Option<String>) -> Self {
        Self {
            credential,
            upstream: None,
        }
    }

    /// This proxy, with the tunnels going through `upstream`.
    #[must_use]
    pub fn through(mut self, upstream: Upstream) -> Self {
        self.upstream = Some(upstream);
        self
    }
}

/// A proxy listening on loopback, ended when it is dropped.
#[derive(Debug)]
pub struct Server {
    address: SocketAddr,
    stopped: Arc<AtomicBool>,
}

impl Server {
    /// Listens on `127.0.0.1:port` (0 is any free port) and serves each connection on a thread of its own.
    ///
    /// # Errors
    ///
    /// The address could not be bound.
    pub fn start(port: u16, settings: Settings) -> std::io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", port))?;
        let address = listener.local_addr()?;
        let stopped = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stopped);
        let settings = Arc::new(settings);
        thread::Builder::new()
            .name("canoa-proxy-accept".to_owned())
            .spawn(move || {
                for connection in listener.incoming() {
                    if flag.load(Ordering::SeqCst) {
                        return;
                    }
                    let Ok(client) = connection else { continue };
                    let settings = Arc::clone(&settings);
                    let _ = thread::Builder::new()
                        .name("canoa-proxy-tunnel".to_owned())
                        .spawn(move || serve(client, &settings));
                }
            })?;
        Ok(Self { address, stopped })
    }

    /// The port it listens on.
    #[must_use]
    pub fn port(&self) -> u16 {
        self.address.port()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::SeqCst);
        // Wakes the accept loop, which then sees the flag.
        let _ = TcpStream::connect_timeout(&self.address, Duration::from_millis(200));
    }
}

/// The head of a request: its first line and its headers, as read.
struct Head {
    line: String,
    proxy_authorization: Option<String>,
}

fn read_head(reader: &mut BufReader<TcpStream>) -> Option<Head> {
    let mut line = String::new();
    let mut taken = reader.by_ref().take(MAX_HEAD as u64);
    taken.read_line(&mut line).ok()?;
    let mut proxy_authorization = None;
    let mut used = line.len();
    loop {
        let mut header = String::new();
        let read = taken.read_line(&mut header).ok()?;
        used += read;
        if read == 0 || used >= MAX_HEAD {
            return None;
        }
        let header = header.trim_end();
        if header.is_empty() {
            break;
        }
        if let Some((name, value)) = header.split_once(':')
            && name.trim().eq_ignore_ascii_case("proxy-authorization")
        {
            proxy_authorization = Some(value.trim().to_owned());
        }
    }
    Some(Head {
        line: line.trim_end().to_owned(),
        proxy_authorization,
    })
}

/// Whether two texts are equal, taking as long whatever they hold.
fn same(a: &[u8], b: &[u8]) -> bool {
    let mut difference = a.len() ^ b.len();
    for at in 0..a.len().max(b.len()) {
        difference |=
            usize::from(a.get(at).copied().unwrap_or(0) ^ b.get(at).copied().unwrap_or(0));
    }
    difference == 0
}

fn basic(user: &str, password: &str) -> String {
    format!(
        "Basic {}",
        data_encoding::BASE64.encode(format!("{user}:{password}").as_bytes())
    )
}

fn refuse(client: &mut TcpStream, status: &str, extra: &str) {
    let _ = write!(
        client,
        "HTTP/1.1 {status}\r\n{extra}Content-Length: 0\r\nConnection: close\r\n\r\n"
    );
}

fn serve(client: TcpStream, settings: &Settings) {
    let _ = client.set_read_timeout(Some(CONNECT_TIMEOUT));
    let Ok(read_half) = client.try_clone() else {
        return;
    };
    let mut client = client;
    let mut reader = BufReader::new(read_half);
    let Some(head) = read_head(&mut reader) else {
        return;
    };
    if let Some(credential) = &settings.credential {
        let given = head.proxy_authorization.as_deref().unwrap_or_default();
        if !same(given.as_bytes(), basic(USER, credential).as_bytes()) {
            refuse(
                &mut client,
                "407 Proxy Authentication Required",
                "Proxy-Authenticate: Basic realm=\"canoa\"\r\n",
            );
            return;
        }
    }
    let mut words = head.line.split_whitespace();
    let (Some("CONNECT"), Some(target)) = (words.next(), words.next()) else {
        refuse(&mut client, "405 Method Not Allowed", "Allow: CONNECT\r\n");
        return;
    };
    let tunnel = match &settings.upstream {
        Some(upstream) => through_upstream(upstream, target),
        None => direct(target),
    };
    let mut remote = match tunnel {
        Ok(remote) => remote,
        Err(_) => {
            refuse(&mut client, "502 Bad Gateway", "");
            return;
        }
    };
    if client
        .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
        .is_err()
    {
        return;
    }
    let _ = client.set_read_timeout(None);
    // What the reader took past the head belongs to the tunnel.
    let buffered = reader.buffer().to_vec();
    if !buffered.is_empty() && remote.write_all(&buffered).is_err() {
        return;
    }
    relay(client, remote);
}

fn direct(target: &str) -> std::io::Result<TcpStream> {
    let address = target
        .to_socket_addrs()?
        .next()
        .ok_or_else(|| std::io::Error::other("no address"))?;
    TcpStream::connect_timeout(&address, CONNECT_TIMEOUT)
}

fn through_upstream(upstream: &Upstream, target: &str) -> std::io::Result<TcpStream> {
    let mut remote = direct(&upstream.address)?;
    let login = upstream
        .login
        .as_ref()
        .map(|(user, password)| format!("Proxy-Authorization: {}\r\n", basic(user, password)))
        .unwrap_or_default();
    write!(
        remote,
        "CONNECT {target} HTTP/1.1\r\nHost: {target}\r\n{login}\r\n"
    )?;
    remote.set_read_timeout(Some(CONNECT_TIMEOUT))?;
    let mut reader = BufReader::new(remote.try_clone()?);
    let mut status = String::new();
    reader.read_line(&mut status)?;
    let accepted = status
        .split_whitespace()
        .nth(1)
        .is_some_and(|code| code == "200");
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header)? == 0 || header.trim_end().is_empty() {
            break;
        }
    }
    if !accepted {
        return Err(std::io::Error::other(
            "the upstream proxy refused the tunnel",
        ));
    }
    remote.set_read_timeout(None)?;
    Ok(remote)
}

/// Copies both ways until either side ends.
fn relay(client: TcpStream, remote: TcpStream) {
    let (Ok(client_in), Ok(remote_in)) = (client.try_clone(), remote.try_clone()) else {
        return;
    };
    let forward = thread::spawn(move || copy(client_in, remote));
    copy(remote_in, client);
    let _ = forward.join();
}

fn copy(mut from: TcpStream, mut to: TcpStream) {
    let _ = std::io::copy(&mut from, &mut to);
    let _ = to.shutdown(Shutdown::Write);
    let _ = from.shutdown(Shutdown::Read);
}

#[cfg(test)]
mod tests;
