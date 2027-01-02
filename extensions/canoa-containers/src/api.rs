//! The container engine's HTTP API, which Docker and Podman both serve: one blocking client over a Unix socket, a Windows named
//! pipe, plain TCP or TLS. Every call is one request on one connection, so nothing is kept between calls and an engine that
//! restarted is simply reached again.
//!
//! The plain transports speak HTTP/1.1 themselves (`Content-Length` and chunked bodies, no upgrade); an `https` address goes through
//! the host's own [`Network`], which verifies the engine with the system's trust and sends the system's
//! client certificate.

use alloc::sync::Arc;
use core::fmt;
use core::time::Duration;
use std::io::{self, Read, Write};
use std::net::{TcpStream, ToSocketAddrs as _};
use std::path::PathBuf;
use std::time::Instant;

use batey_net::network::Network;

use serde_json::Value;

/// The longest answer read, which an image listing or a long pull is far below.
const MAX_ANSWER: usize = 32 * 1024 * 1024;

/// The longest the head of an answer may be.
const MAX_HEAD: usize = 64 * 1024;

/// Where an engine is reached.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Endpoint {
    /// A Unix socket.
    Unix(PathBuf),
    /// A Windows named pipe, by its full name (`\\.\pipe\docker_engine`).
    Pipe(String),
    /// Plain HTTP at `host:port`.
    Http(String),
    /// HTTP over TLS at this address.
    Https(String),
}

impl Endpoint {
    /// What an engine's own tooling reaches when told nothing: the Unix socket of Docker, or its named pipe on Windows.
    #[must_use]
    pub fn local() -> Self {
        if cfg!(windows) {
            Self::Pipe(String::from(r"\\.\pipe\docker_engine"))
        } else {
            Self::Unix(PathBuf::from("/var/run/docker.sock"))
        }
    }

    /// Reads an address in the form engines use: `unix:///path`, `npipe:////./pipe/NAME`, `tcp://HOST:PORT` or `http://HOST:PORT`
    /// (plain), `https://HOST:PORT`, or a bare absolute path (a Unix socket).
    ///
    /// # Errors
    ///
    /// Why the text is not an address of one of these forms.
    pub fn parse(text: &str) -> Result<Self, String> {
        struct Opaque;
        impl guamo::Dialect for Opaque {
            fn owns_rest(&self, _rest: &str) -> bool {
                true
            }
        }
        let text = text.trim();
        if text.is_empty() {
            return Err(String::from("the address is empty"));
        }
        if text.starts_with('/') {
            return Ok(Self::Unix(PathBuf::from(text)));
        }
        let dialects: [(&str, &dyn guamo::Dialect); 5] = [
            ("unix", &Opaque),
            ("npipe", &Opaque),
            ("tcp", &guamo::Standard),
            ("http", &guamo::Standard),
            ("https", &guamo::Standard),
        ];
        let parsed =
            guamo::ConnectionString::parse_with(text, &dialects[..]).map_err(
                |error| match error {
                    guamo::Error::NoScheme { .. } | guamo::Error::UnknownScheme { .. } => {
                        format!("`{text}` is not a unix, npipe, tcp, http or https address")
                    }
                    _ => format!("`{text}` is not an address"),
                },
            )?;
        let scheme = parsed.scheme().to_ascii_lowercase();
        if scheme == "unix" {
            let path = parsed
                .rest()
                .strip_prefix("//")
                .filter(|path| path.starts_with('/'))
                .ok_or_else(|| String::from("a unix address names an absolute path"))?;
            return Ok(Self::Unix(PathBuf::from(path)));
        }
        if scheme == "npipe" {
            let name = parsed
                .rest()
                .strip_prefix("//")
                .map(|rest| rest.replace('/', "\\"))
                .filter(|name| name.starts_with("\\\\") && name.len() > 2)
                .ok_or_else(|| {
                    String::from("a named pipe address looks like npipe:////./pipe/docker_engine")
                })?;
            return Ok(Self::Pipe(name));
        }
        let path = parsed.path_as_written();
        if !parsed.has_authority()
            || parsed.user().is_some()
            || parsed.password().is_some()
            || parsed.query().is_some()
            || parsed.fragment().is_some()
            || (!path.is_empty() && path != "/")
        {
            return Err(format!(
                "`{text}` is not a host and port: no login, path, query or fragment"
            ));
        }
        let host = parsed
            .host()
            .filter(|host| !host.name().is_empty())
            .ok_or_else(|| {
                format!("`{text}` is not a host and port: no login, path, query or fragment")
            })?;
        if host.port().is_none() {
            return Err(format!(
                "`{text}` names no port (engines listen on 2375, or 2376 over TLS)"
            ));
        }
        let hostport = host.as_written().to_ascii_lowercase();
        Ok(if scheme == "https" {
            Self::Https(hostport)
        } else {
            Self::Http(hostport)
        })
    }
}

/// Why a call did not give an answer.
#[derive(Debug)]
#[non_exhaustive]
pub enum ApiError {
    /// The engine cannot be reached, or went quiet: what the transport said.
    Unreachable(String),
    /// What came back is not an HTTP answer, or is too long.
    Protocol(String),
    /// The engine answered with a status the caller did not accept, and its message.
    Status {
        /// The HTTP status.
        status: u16,
        /// The engine's own words (its `message`), or the status' reason.
        message: String,
    },
}

impl ApiError {
    /// The HTTP status when the engine answered one.
    #[must_use]
    pub const fn status(&self) -> Option<u16> {
        match self {
            Self::Status { status, .. } => Some(*status),
            _ => None,
        }
    }

    /// Whether the engine was not reached at all, as against refusing a request.
    #[must_use]
    pub const fn is_unreachable(&self) -> bool {
        matches!(self, Self::Unreachable(_) | Self::Protocol(_))
    }
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreachable(why) => write!(f, "the engine cannot be reached: {why}"),
            Self::Protocol(why) => write!(f, "the engine's answer is not HTTP: {why}"),
            Self::Status { status, message } => {
                write!(f, "the engine answered {status}: {message}")
            }
        }
    }
}

impl core::error::Error for ApiError {}

/// An engine's answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reply {
    /// The HTTP status.
    pub status: u16,
    /// The body, whole.
    pub body: Vec<u8>,
}

impl Reply {
    /// The body as JSON.
    ///
    /// # Errors
    ///
    /// [`ApiError::Protocol`] when it is not.
    pub fn json(&self) -> Result<Value, ApiError> {
        serde_json::from_slice(&self.body)
            .map_err(|error| ApiError::Protocol(format!("the body is not JSON: {error}")))
    }

    /// This reply when its status is one of `accepted`, else the engine's refusal.
    ///
    /// # Errors
    ///
    /// [`ApiError::Status`] with the engine's `message`.
    pub fn accept(self, accepted: &[u16]) -> Result<Self, ApiError> {
        if accepted.contains(&self.status) {
            return Ok(self);
        }
        let text = String::from_utf8_lossy(&self.body);
        let message = serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|value| {
                value
                    .get("message")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            })
            .unwrap_or_else(|| text.trim().chars().take(300).collect());
        Err(ApiError::Status {
            status: self.status,
            message,
        })
    }
}

/// Where the bearer token of a request comes from. A file is read again for every request, since a cluster's projected service
/// account token is rotated while the program runs.
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Bearer {
    /// This token.
    Token(String),
    /// The token in this file.
    File(PathBuf),
    /// The token in this environment variable.
    Env(String),
}

impl fmt::Debug for Bearer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Token(_) => f.write_str("Bearer::Token(..)"),
            Self::File(path) => write!(f, "Bearer::File({})", path.display()),
            Self::Env(name) => write!(f, "Bearer::Env({name})"),
        }
    }
}

impl Bearer {
    /// The token as it is now.
    fn read(&self) -> Result<String, ApiError> {
        let token = match self {
            Self::Token(token) => token.clone(),
            Self::File(path) => std::fs::read_to_string(path).map_err(|error| {
                ApiError::Unreachable(format!("the token file {}: {error}", path.display()))
            })?,
            Self::Env(name) => std::env::var(name).map_err(|_| {
                ApiError::Unreachable(format!("the environment variable {name} holds no token"))
            })?,
        };
        let token = token.trim();
        if token.is_empty() || token.chars().any(|c| c.is_control() || c.is_whitespace()) {
            return Err(ApiError::Unreachable(String::from(
                "the token is empty or holds a space or a control character",
            )));
        }
        Ok(token.to_owned())
    }
}

/// A client of one engine.
#[derive(Clone, Debug)]
pub struct Api {
    endpoint: Endpoint,
    timeout: Duration,
    /// A path every request is under (an API server that sits behind a proxy path), without a trailing `/`.
    base: String,
    bearer: Option<Bearer>,
    network: Option<Arc<Network>>,
}

type Wire = Box<dyn ReadWrite>;

trait ReadWrite: Read + Write + Send {}

impl<T: Read + Write + Send> ReadWrite for T {}

impl Api {
    /// A client of the engine at `endpoint` that gives each call `timeout`.
    #[must_use]
    pub const fn new(endpoint: Endpoint, timeout: Duration) -> Self {
        Self {
            endpoint,
            timeout,
            base: String::new(),
            bearer: None,
            network: None,
        }
    }

    /// This client, with another time allowed for each call: a pull of an image takes minutes.
    #[must_use]
    pub fn with_timeout(&self, timeout: Duration) -> Self {
        Self {
            timeout,
            ..self.clone()
        }
    }

    /// This client, reaching an `https` address through `network` (its trust and its client certificate) rather than the host's own.
    #[must_use]
    pub fn with_network(mut self, network: Arc<Network>) -> Self {
        self.network = Some(network);
        self
    }

    /// This client, sending a bearer token with every request. A token is sent only over TLS or to a loopback address.
    #[must_use]
    pub fn with_bearer(mut self, bearer: Bearer) -> Self {
        self.bearer = Some(bearer);
        self
    }

    /// This client, with every path under `base` (`/k8s/clusters/c-1`).
    #[must_use]
    pub fn with_base(mut self, base: &str) -> Self {
        self.base = base.trim_end_matches('/').to_owned();
        self
    }

    /// The engine this client reaches.
    #[must_use]
    pub const fn endpoint(&self) -> &Endpoint {
        &self.endpoint
    }

    /// `GET path?query`.
    ///
    /// # Errors
    ///
    /// When the engine cannot be reached or does not answer in HTTP.
    pub fn get(&self, path: &str, query: &[(&str, &str)]) -> Result<Reply, ApiError> {
        self.call("GET", path, query, None)
    }

    /// `POST path?query` with no body.
    ///
    /// # Errors
    ///
    /// As [`Api::get`].
    pub fn post(&self, path: &str, query: &[(&str, &str)]) -> Result<Reply, ApiError> {
        self.call("POST", path, query, None)
    }

    /// `POST path?query` with `body` as JSON.
    ///
    /// # Errors
    ///
    /// As [`Api::get`].
    pub fn post_json(
        &self,
        path: &str,
        query: &[(&str, &str)],
        body: &Value,
    ) -> Result<Reply, ApiError> {
        let bytes = serde_json::to_vec(body)
            .map_err(|error| ApiError::Protocol(format!("the request is not JSON: {error}")))?;
        self.call("POST", path, query, Some(("application/json", bytes)))
    }

    /// `PUT path?query` with `body` as a tar archive.
    ///
    /// # Errors
    ///
    /// As [`Api::get`].
    pub fn put_tar(
        &self,
        path: &str,
        query: &[(&str, &str)],
        body: Vec<u8>,
    ) -> Result<Reply, ApiError> {
        self.call("PUT", path, query, Some(("application/x-tar", body)))
    }

    /// `DELETE path?query`.
    ///
    /// # Errors
    ///
    /// As [`Api::get`].
    pub fn delete(&self, path: &str, query: &[(&str, &str)]) -> Result<Reply, ApiError> {
        self.call("DELETE", path, query, None)
    }

    /// `DELETE path?query` with `body` as JSON (a cluster's delete options).
    ///
    /// # Errors
    ///
    /// As [`Api::get`].
    pub fn delete_json(
        &self,
        path: &str,
        query: &[(&str, &str)],
        body: &Value,
    ) -> Result<Reply, ApiError> {
        let bytes = serde_json::to_vec(body)
            .map_err(|error| ApiError::Protocol(format!("the request is not JSON: {error}")))?;
        self.call("DELETE", path, query, Some(("application/json", bytes)))
    }

    /// The `Authorization` header's value, when a token is set and may be sent where this client goes: a token is never sent in the
    /// clear beyond this computer.
    fn authorization(&self) -> Result<Option<String>, ApiError> {
        let Some(bearer) = &self.bearer else {
            return Ok(None);
        };
        let sealed = match &self.endpoint {
            Endpoint::Https(_) | Endpoint::Unix(_) | Endpoint::Pipe(_) => true,
            Endpoint::Http(address) => is_loopback(address),
        };
        if !sealed {
            return Err(ApiError::Unreachable(String::from(
                "a token is sent only over https or to this computer",
            )));
        }
        bearer.read().map(|token| Some(format!("Bearer {token}")))
    }

    fn call(
        &self,
        method: &str,
        path: &str,
        query: &[(&str, &str)],
        body: Option<(&str, Vec<u8>)>,
    ) -> Result<Reply, ApiError> {
        let mut target = format!("{}{path}", self.base);
        if !query.is_empty() {
            let mut pairs = url::form_urlencoded::Serializer::new(String::new());
            for (key, value) in query {
                pairs.append_pair(key, value);
            }
            target.push('?');
            target.push_str(&pairs.finish());
        }
        match &self.endpoint {
            Endpoint::Https(address) => self.call_tls(method, address, &target, body),
            _ => self.call_plain(method, &target, body),
        }
    }

    fn call_tls(
        &self,
        method: &str,
        address: &str,
        target: &str,
        body: Option<(&str, Vec<u8>)>,
    ) -> Result<Reply, ApiError> {
        let config = ureq::config::Config::builder()
            .http_status_as_error(false)
            .timeout_global(Some(self.timeout))
            .build();
        let network = self.network.clone().unwrap_or_else(canoa::network::current);
        let agent = network
            .agent(config)
            .map_err(|error| ApiError::Unreachable(error.to_string()))?;
        let mut request = ureq::http::Request::builder()
            .method(method)
            .uri(format!("https://{address}{target}"));
        if let Some(authorization) = self.authorization()? {
            request = request.header("Authorization", authorization);
        }
        let bytes = match body {
            Some((kind, bytes)) => {
                request = request.header("Content-Type", kind);
                bytes
            }
            None => Vec::new(),
        };
        let request = request
            .body(bytes)
            .map_err(|error| ApiError::Protocol(error.to_string()))?;
        let mut response = agent
            .run(request)
            .map_err(|error| ApiError::Unreachable(error.to_string()))?;
        let status = response.status().as_u16();
        let body = response
            .body_mut()
            .with_config()
            .limit(MAX_ANSWER as u64)
            .read_to_vec()
            .map_err(|error| ApiError::Unreachable(error.to_string()))?;
        Ok(Reply { status, body })
    }

    fn call_plain(
        &self,
        method: &str,
        target: &str,
        body: Option<(&str, Vec<u8>)>,
    ) -> Result<Reply, ApiError> {
        let authorization = self.authorization()?;
        let mut wire = self
            .connect()
            .map_err(|error| ApiError::Unreachable(self.describe(&error)))?;
        let mut head = format!(
            "{method} {target} HTTP/1.1\r\nHost: engine\r\nUser-Agent: canoa\r\nAccept: application/json\r\nConnection: close\r\n"
        );
        if let Some(authorization) = authorization {
            head.push_str(&format!("Authorization: {authorization}\r\n"));
        }
        let payload = match body {
            Some((kind, bytes)) => {
                head.push_str(&format!(
                    "Content-Type: {kind}\r\nContent-Length: {}\r\n",
                    bytes.len()
                ));
                bytes
            }
            None if matches!(method, "POST" | "PUT") => {
                head.push_str("Content-Length: 0\r\n");
                Vec::new()
            }
            None => Vec::new(),
        };
        head.push_str("\r\n");
        let started = Instant::now();
        wire.write_all(head.as_bytes())
            .and_then(|()| wire.write_all(&payload))
            .and_then(|()| wire.flush())
            .map_err(|error| ApiError::Unreachable(self.describe(&error)))?;
        read_reply(&mut wire, started + self.timeout).map_err(|error| match error {
            Fault::Io(error) => ApiError::Unreachable(self.describe(&error)),
            Fault::Protocol(why) => ApiError::Protocol(why),
        })
    }

    fn describe(&self, error: &io::Error) -> String {
        let at = match &self.endpoint {
            Endpoint::Unix(path) => path.display().to_string(),
            Endpoint::Pipe(name) => name.clone(),
            Endpoint::Http(address) | Endpoint::Https(address) => address.clone(),
        };
        format!("{at}: {error}")
    }

    fn connect(&self) -> io::Result<Wire> {
        match &self.endpoint {
            Endpoint::Http(address) => {
                let mut last = None;
                for found in address.to_socket_addrs()? {
                    match TcpStream::connect_timeout(&found, self.timeout) {
                        Ok(stream) => {
                            stream.set_read_timeout(Some(self.timeout))?;
                            stream.set_write_timeout(Some(self.timeout))?;
                            stream.set_nodelay(true)?;
                            return Ok(Box::new(stream));
                        }
                        Err(error) => last = Some(error),
                    }
                }
                Err(last.unwrap_or_else(|| io::Error::other("the name has no address")))
            }
            Endpoint::Unix(path) => connect_unix(path, self.timeout),
            Endpoint::Pipe(name) => connect_pipe(name),
            Endpoint::Https(_) => Err(io::Error::other("TLS is not a plain transport")),
        }
    }
}

/// Whether `hostport` is an address on this computer.
fn is_loopback(hostport: &str) -> bool {
    let host = hostport
        .rsplit_once(':')
        .map_or(hostport, |(host, _)| host)
        .trim_matches(['[', ']']);
    host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<core::net::IpAddr>()
            .is_ok_and(|address| address.is_loopback())
}

#[cfg(unix)]
fn connect_unix(path: &std::path::Path, timeout: Duration) -> io::Result<Wire> {
    let stream = std::os::unix::net::UnixStream::connect(path)?;
    stream.set_read_timeout(Some(timeout))?;
    stream.set_write_timeout(Some(timeout))?;
    Ok(Box::new(stream))
}

#[cfg(not(unix))]
fn connect_unix(_: &std::path::Path, _: Duration) -> io::Result<Wire> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "Unix sockets are not available on this system",
    ))
}

#[cfg(windows)]
fn connect_pipe(name: &str) -> io::Result<Wire> {
    // A named pipe opens as a file; the engine's own tooling does the same through its pipe library. Reads wait for the engine.
    let pipe = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(name)?;
    Ok(Box::new(pipe))
}

#[cfg(not(windows))]
fn connect_pipe(_: &str) -> io::Result<Wire> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "named pipes are Windows'",
    ))
}

enum Fault {
    Io(io::Error),
    Protocol(String),
}

impl From<io::Error> for Fault {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

fn read_some(wire: &mut Wire, buffer: &mut Vec<u8>, until: Instant) -> Result<usize, Fault> {
    if Instant::now() >= until {
        return Err(Fault::Io(io::Error::new(
            io::ErrorKind::TimedOut,
            "the engine took too long",
        )));
    }
    let mut chunk = [0_u8; 16 * 1024];
    loop {
        match wire.read(&mut chunk) {
            Ok(read) => {
                buffer.extend_from_slice(&chunk[..read]);
                return Ok(read);
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                return Err(Fault::Io(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "the engine took too long",
                )));
            }
            Err(error) => return Err(Fault::Io(error)),
        }
    }
}

fn read_reply(wire: &mut Wire, until: Instant) -> Result<Reply, Fault> {
    let mut buffer = Vec::new();
    loop {
        let mut headers = [httparse::EMPTY_HEADER; 64];
        let mut parsed = httparse::Response::new(&mut headers);
        match parsed.parse(&buffer) {
            Ok(httparse::Status::Complete(end)) => {
                let status = parsed.code.unwrap_or(0);
                let find = |name: &str| {
                    parsed
                        .headers
                        .iter()
                        .find(|header| header.name.eq_ignore_ascii_case(name))
                        .and_then(|header| core::str::from_utf8(header.value).ok())
                        .map(|value| value.trim().to_owned())
                };
                if (100..200).contains(&status) {
                    buffer.drain(..end);
                    continue;
                }
                let chunked = find("transfer-encoding")
                    .is_some_and(|value| value.to_ascii_lowercase().contains("chunked"));
                let length = find("content-length").and_then(|value| value.parse::<usize>().ok());
                buffer.drain(..end);
                let body = if status == 204 || status == 304 {
                    Vec::new()
                } else if chunked {
                    read_chunked(wire, buffer, until)?
                } else if let Some(length) = length {
                    read_exactly(wire, buffer, length, until)?
                } else {
                    read_to_end(wire, buffer, until)?
                };
                return Ok(Reply { status, body });
            }
            Ok(httparse::Status::Partial) => {
                if buffer.len() > MAX_HEAD {
                    return Err(Fault::Protocol(String::from("the head is too long")));
                }
                if read_some(wire, &mut buffer, until)? == 0 {
                    return Err(Fault::Protocol(String::from(
                        "the connection closed before the answer's head ended",
                    )));
                }
            }
            Err(error) => return Err(Fault::Protocol(error.to_string())),
        }
    }
}

fn read_exactly(
    wire: &mut Wire,
    mut have: Vec<u8>,
    length: usize,
    until: Instant,
) -> Result<Vec<u8>, Fault> {
    if length > MAX_ANSWER {
        return Err(Fault::Protocol(String::from("the answer is too long")));
    }
    while have.len() < length {
        if read_some(wire, &mut have, until)? == 0 {
            return Err(Fault::Protocol(String::from(
                "the connection closed inside the body",
            )));
        }
    }
    have.truncate(length);
    Ok(have)
}

fn read_to_end(wire: &mut Wire, mut have: Vec<u8>, until: Instant) -> Result<Vec<u8>, Fault> {
    while read_some(wire, &mut have, until)? != 0 {
        if have.len() > MAX_ANSWER {
            return Err(Fault::Protocol(String::from("the answer is too long")));
        }
    }
    Ok(have)
}

fn read_chunked(wire: &mut Wire, mut have: Vec<u8>, until: Instant) -> Result<Vec<u8>, Fault> {
    let mut body = Vec::new();
    loop {
        // A chunk's size line.
        let line_end = loop {
            if let Some(at) = have.windows(2).position(|pair| pair == b"\r\n") {
                break at;
            }
            if have.len() > 1024 {
                return Err(Fault::Protocol(String::from("a chunk size is too long")));
            }
            if read_some(wire, &mut have, until)? == 0 {
                return Err(Fault::Protocol(String::from("the chunks ended early")));
            }
        };
        let line = String::from_utf8_lossy(&have[..line_end]).into_owned();
        let size = usize::from_str_radix(line.split(';').next().unwrap_or("").trim(), 16)
            .map_err(|_| Fault::Protocol(String::from("a chunk size is not hexadecimal")))?;
        have.drain(..line_end + 2);
        if size == 0 {
            return Ok(body);
        }
        if body.len() + size > MAX_ANSWER {
            return Err(Fault::Protocol(String::from("the answer is too long")));
        }
        while have.len() < size + 2 {
            if read_some(wire, &mut have, until)? == 0 {
                return Err(Fault::Protocol(String::from("the chunks ended early")));
            }
        }
        body.extend_from_slice(&have[..size]);
        have.drain(..size + 2);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_read_in_the_forms_engines_use() {
        assert_eq!(
            Endpoint::parse("unix:///run/podman/podman.sock"),
            Ok(Endpoint::Unix(PathBuf::from("/run/podman/podman.sock")))
        );
        assert_eq!(
            Endpoint::parse("/var/run/docker.sock"),
            Ok(Endpoint::Unix(PathBuf::from("/var/run/docker.sock")))
        );
        assert_eq!(
            Endpoint::parse("npipe:////./pipe/docker_engine"),
            Ok(Endpoint::Pipe(String::from(r"\\.\pipe\docker_engine")))
        );
        assert_eq!(
            Endpoint::parse("tcp://10.0.0.2:2375"),
            Ok(Endpoint::Http(String::from("10.0.0.2:2375")))
        );
        assert_eq!(
            Endpoint::parse("https://engine.example:2376"),
            Ok(Endpoint::Https(String::from("engine.example:2376")))
        );
        for bad in [
            "",
            "ftp://x:1",
            "unix://relative",
            "http://x",
            "http://u:p@x:1",
            "http://x:1/path",
            "npipe://x",
        ] {
            assert!(Endpoint::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_refusal_carries_the_engines_own_words() {
        let reply = Reply {
            status: 409,
            body: br#"{"message":"name in use"}"#.to_vec(),
        };
        let error = reply.clone().accept(&[200]).expect_err("409 is refused");
        assert_eq!(error.status(), Some(409));
        assert!(error.to_string().contains("name in use"));
        assert!(reply.accept(&[409]).is_ok());
    }
}
