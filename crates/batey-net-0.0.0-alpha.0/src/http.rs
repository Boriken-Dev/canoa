//! One HTTP exchange as a provider asks for it: the request, the reply, the exchange that is read as it comes, and the words of a
//! failure. The models are plain data, the same in every language. A message holds no URL, header or credential.

use alloc::string::String;
use alloc::vec::Vec;

use guatiao::library::ProviderError;
use guatiao::{Bytes, FromValue, Schema, Secret, Status, ToValue};

/// How long a connection may take to open when a request names no time, in milliseconds.
pub const CONNECT_TIMEOUT_MS: u64 = 10_000;
/// How long a read of a reply may wait for more when a request names no time, in milliseconds.
pub const READ_TIMEOUT_MS: u64 = 60_000;
/// The most [`Egress::fetch`](crate::egress::Egress::fetch) holds of a reply when a request names no number, in bytes.
pub const MAX_REPLY_BYTES: u64 = 8 * 1024 * 1024;
/// The most interim (1xx) answers [`ReachExchange::finish`] skips before the head it returns.
pub const MAX_INTERIM: u32 = 8;

/// The words an HTTP failure starts with.
pub mod word {
    /// A connection, a read or the whole request took longer than it was given.
    pub const TIMEOUT: &str = "timeout";
    /// The server could not be reached.
    pub const CONNECT: &str = "connect";
    /// The server's certificate was not accepted, or the handshake failed.
    pub const TLS: &str = "tls";
    /// The proxy refused or could not be reached.
    pub const PROXY: &str = "proxy";
    /// The route the scope selected does not open; the words after it are the route's own, and the request was not sent.
    pub const ROUTE: &str = "route";
    /// The reply is longer than the caller asked to hold.
    pub const TOO_LARGE: &str = "too_large";

    /// What the request says cannot be used: its address, a header, a method.
    pub const INVALID: &str = "invalid";
    /// The program could not do its own part, such as starting a thread.
    pub const IO: &str = "io";

    /// Every word that says how the way to the server failed.
    pub const ALL: [&str; 6] = [TIMEOUT, CONNECT, TLS, PROXY, ROUTE, TOO_LARGE];
}

/// A failure that starts with `word` (one of [`word`]'s, or the host's own) and says `message`.
#[must_use]
pub fn failure(word: &str, message: &str) -> ProviderError {
    let status = if matches!(word, word::TOO_LARGE | word::INVALID) {
        Status::GUATIAO_ERR_BAD_VALUE
    } else {
        Status::GUATIAO_ERR_INTERNAL
    };
    ProviderError::new(status, &alloc::format!("{word}: {message}"))
}

/// One header of a request or a reply. A value may be a credential: it is wiped when dropped and shown as `[redacted]`.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Header {
    /// The field's name.
    pub name: String,
    /// The field's value.
    pub value: Secret<String>,
}

impl Header {
    /// A header `name` with `value`.
    #[must_use]
    pub fn new(name: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            value: Secret::new(value.into()),
        }
    }
}

/// One HTTP request. The body of [`Egress::fetch`](crate::egress::Egress::fetch) is `body`; [`Egress::begin`](crate::egress::Egress::begin) sends `body` first, then what
/// [`ReachExchange::write`] gives.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct HttpRequest {
    /// `GET`, `POST`, ...
    pub method: String,
    /// An `http` or `https` address. Its user name and password are not sent: a credential is a header.
    pub url: String,
    /// The headers, in the order they are sent. The host adds `Host`, `Content-Length` or chunking, and, when `decode` is set, the
    /// `Accept-Encoding` it can undo; it adds no other.
    #[map(default)]
    pub headers: Vec<Header>,
    /// The body, in memory.
    pub body: Option<Bytes>,
    /// The length of a body that [`ReachExchange::write`] gives, so it is sent with that length and not chunked.
    pub body_length: Option<u64>,
    /// How long opening the connection may take; [`CONNECT_TIMEOUT_MS`] when not set.
    pub connect_timeout_ms: Option<u64>,
    /// How long a wait for the server's next bytes may take; [`READ_TIMEOUT_MS`] when not set.
    pub read_timeout_ms: Option<u64>,
    /// How long the whole request may take, from the call to the last byte of the reply; none when not set.
    pub deadline_ms: Option<u64>,
    /// How many redirects of `GET`, `HEAD` and `OPTIONS` to follow, a 303 turning into `GET`; any other method is never followed.
    /// None by default. `Authorization`, `Cookie` and `Proxy-Authorization` are dropped on a hop that changes scheme, host or port.
    #[map(default)]
    pub max_redirects: u32,
    /// The most [`Egress::fetch`](crate::egress::Egress::fetch) holds of a reply; [`MAX_REPLY_BYTES`] when not set. [`Egress::begin`](crate::egress::Egress::begin) has no such limit.
    pub max_reply_bytes: Option<u64>,
    /// Undo `gzip` and `deflate` in the reply. Off by default: the body is what the server sent.
    #[map(default)]
    pub decode: bool,
}

impl HttpRequest {
    /// A request of `method` for `url`, with no header and no body, and every limit at its default.
    #[must_use]
    pub fn new(method: impl Into<String>, url: impl Into<String>) -> Self {
        Self {
            method: method.into(),
            url: url.into(),
            headers: Vec::new(),
            body: None,
            body_length: None,
            connect_timeout_ms: None,
            read_timeout_ms: None,
            deadline_ms: None,
            max_redirects: 0,
            max_reply_bytes: None,
            decode: false,
        }
    }
}

/// The status line and headers of a reply.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct HttpHead {
    /// The status code. A 404 is a reply, not a failure.
    pub status: u16,
    /// The reason phrase of the status, as HTTP names it (empty for a code it has no name for).
    pub reason: String,
    /// The headers, in the order they came.
    #[map(default)]
    pub headers: Vec<Header>,
    /// The address the reply came from, after the redirects that were followed: no user name, no password, no fragment.
    pub url: String,
}

impl HttpHead {
    /// A head with `status` and its `reason`, no headers, from `url`.
    #[must_use]
    pub fn new(status: u16, reason: impl Into<String>, url: impl Into<String>) -> Self {
        Self {
            status,
            reason: reason.into(),
            headers: Vec::new(),
            url: url.into(),
        }
    }
}

/// A whole reply.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct HttpReply {
    /// Its status line and headers.
    pub head: HttpHead,
    /// Its body.
    pub body: Bytes,
}

impl HttpReply {
    /// A reply of `head` whose body is `body`.
    #[must_use]
    pub fn new(head: HttpHead, body: Vec<u8>) -> Self {
        Self {
            head,
            body: Bytes(body),
        }
    }
}

/// One HTTP request in flight, from [`Egress::begin`](crate::egress::Egress::begin).
#[guatiao::kind(object, name = "reach_exchange")]
pub trait ReachExchange: Send + Sync {
    /// Gives the next bytes of the request's body, before [`finish`](Self::finish). Returns how many were taken. Without a
    /// `body_length` the body goes out chunked.
    fn write(&self, data: &[u8]) -> Result<u64, ProviderError>;

    /// Ends the body and waits for the reply's head, skipping at most [`MAX_INTERIM`] interim answers.
    fn finish(&self) -> Result<HttpHead, ProviderError>;

    /// Reads the reply's body into `dst`, waiting at most `wait_ms` for it to begin: the count, `0` for none yet, `-1` when the
    /// body ended (as the environment's `Process::read` answers).
    fn read(&self, dst: &mut [u8], wait_ms: u64) -> Result<i64, ProviderError>;

    /// Ends the request and drops the connection.
    fn cancel(&self) -> Result<(), ProviderError>;
}
