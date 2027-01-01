//! [`ReachClient`]: HTTP through a lent [`HostReach`], with the verbs a provider writes (`get`, `post_json`, `post_bytes`) and a reply that
//! reads as text, JSON or bytes. The request leaves by the route of the call's scope, or by one route a provider asks for.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use coqui_acp_api::guatiao::library::{Object, ProviderError};
use coqui_acp_api::guatiao::{Bytes, FromValue, ToValue};

use super::HostReach;
use batey_net::egress::Egress;
use batey_net::http::{Header, HttpReply, HttpRequest};

/// An HTTP client over one call's reach. It sends one request per call and never retries; the route, proxy, login and client
/// certificate are the person's configuration for the scope. A status is a reply (see [`HttpReplyExt::ok`]); only a request that could
/// not be made is an error, with the word ([`word`](batey_net::http::word)) at the start of its message.
///
/// Redirects are not followed unless [`redirects`](Self::redirects) says so, and replies are held whole (at most
/// [`MAX_REPLY_BYTES`](batey_net::http::MAX_REPLY_BYTES) unless [`max_reply_bytes`](Self::max_reply_bytes) says otherwise).
///
/// ```
/// use canoa::reach::{NoReach, ReachClient};
///
/// let client = ReachClient::new(&NoReach).header("Accept", "application/json").timeout_ms(5_000);
/// // Inside a slot, with the reach it was lent:  let reply = client.get("https://example.org/list.json")?;
/// assert!(client.get("https://example.org/").is_err()); // NoReach reaches nothing
/// ```
pub struct ReachClient<'a> {
    reach: &'a dyn HostReach,
    egress: Option<Object<dyn Egress>>,
    headers: Vec<(String, String)>,
    connect_timeout_ms: Option<u64>,
    read_timeout_ms: Option<u64>,
    deadline_ms: Option<u64>,
    max_redirects: u32,
    max_reply_bytes: Option<u64>,
    decode: bool,
}

impl core::fmt::Debug for ReachClient<'_> {
    fn fmt(&self, out: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        out.debug_struct("ReachClient")
            .field("egress", &self.egress.is_some())
            .field(
                "headers",
                &self
                    .headers
                    .iter()
                    .map(|(name, _)| name)
                    .collect::<Vec<_>>(),
            )
            .finish_non_exhaustive()
    }
}

impl<'a> ReachClient<'a> {
    /// A client that sends by the route of `reach`'s scope.
    #[must_use]
    pub fn new(reach: &'a dyn HostReach) -> Self {
        Self {
            reach,
            egress: None,
            headers: Vec::new(),
            connect_timeout_ms: None,
            read_timeout_ms: None,
            deadline_ms: None,
            max_redirects: 0,
            max_reply_bytes: None,
            decode: false,
        }
    }

    /// Sends by the route `id` names (`""` is the scope's own) instead of picking the scope's: only a route the person shared with the
    /// scope is given.
    ///
    /// # Errors
    ///
    /// `not_found: no egress ID` for a route the host lacks or will not give this scope.
    pub fn via(mut self, id: &str) -> Result<Self, ProviderError> {
        self.egress = Some(self.reach.egress(id)?);
        Ok(self)
    }

    /// A header every request carries (a request's own of the same name, case aside, wins). A credential is a header, never part of
    /// the URL.
    #[must_use]
    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_string(), value.to_string()));
        self
    }

    /// How long opening the connection and each wait for the server's next bytes may take, in milliseconds.
    #[must_use]
    pub fn timeout_ms(mut self, ms: u64) -> Self {
        self.connect_timeout_ms = Some(ms);
        self.read_timeout_ms = Some(ms);
        self
    }

    /// How long the whole request may take, in milliseconds.
    #[must_use]
    pub fn deadline_ms(mut self, ms: u64) -> Self {
        self.deadline_ms = Some(ms);
        self
    }

    /// How many redirects of `GET`, `HEAD` and `OPTIONS` to follow (none by default).
    #[must_use]
    pub fn redirects(mut self, hops: u32) -> Self {
        self.max_redirects = hops;
        self
    }

    /// The most a reply may hold, in bytes; a longer one is `too_large`.
    #[must_use]
    pub fn max_reply_bytes(mut self, bytes: u64) -> Self {
        self.max_reply_bytes = Some(bytes);
        self
    }

    /// Asks the server for `gzip` and `deflate` and undoes them in the reply.
    #[must_use]
    pub fn decode(mut self, yes: bool) -> Self {
        self.decode = yes;
        self
    }

    /// A `GET` of `url`.
    ///
    /// # Errors
    ///
    /// A request that could not be made (`timeout`, `connect`, `tls`, `proxy`, `route`, `too_large`).
    pub fn get(&self, url: &str) -> Result<HttpReply, ProviderError> {
        self.send(HttpRequest::new("GET", url))
    }

    /// A `POST` of `json`, a JSON text, with `Content-Type: application/json`.
    ///
    /// # Errors
    ///
    /// As [`get`](Self::get).
    pub fn post_json(&self, url: &str, json: &str) -> Result<HttpReply, ProviderError> {
        self.post_bytes(url, "application/json", json.as_bytes())
    }

    /// A `POST` of `value` written as JSON.
    ///
    /// # Errors
    ///
    /// `invalid` for a value that has no JSON form, otherwise as [`get`](Self::get).
    pub fn post_value<T: ToValue>(&self, url: &str, value: &T) -> Result<HttpReply, ProviderError> {
        let text = crate::typed::to_json(value)
            .map_err(|why| batey_net::http::failure(batey_net::http::word::INVALID, &why))?;
        self.post_json(url, &text)
    }

    /// A `POST` of `body` as it is, of `content_type`.
    ///
    /// # Errors
    ///
    /// As [`get`](Self::get).
    pub fn post_bytes(
        &self,
        url: &str,
        content_type: &str,
        body: &[u8],
    ) -> Result<HttpReply, ProviderError> {
        let mut request = HttpRequest::new("POST", url);
        request
            .headers
            .push(Header::new("Content-Type", content_type));
        request.body = Some(Bytes(body.to_vec()));
        self.send(request)
    }

    /// Sends `request` with this client's headers (the ones the request does not name), timeouts and limits where the request sets
    /// none, and answers the whole reply.
    ///
    /// # Errors
    ///
    /// As [`get`](Self::get).
    pub fn send(&self, mut request: HttpRequest) -> Result<HttpReply, ProviderError> {
        for (name, value) in &self.headers {
            let named = request
                .headers
                .iter()
                .any(|each| each.name.eq_ignore_ascii_case(name));
            if !named {
                request
                    .headers
                    .push(Header::new(name.as_str(), value.as_str()));
            }
        }
        request.connect_timeout_ms = request.connect_timeout_ms.or(self.connect_timeout_ms);
        request.read_timeout_ms = request.read_timeout_ms.or(self.read_timeout_ms);
        request.deadline_ms = request.deadline_ms.or(self.deadline_ms);
        if request.max_redirects == 0 {
            request.max_redirects = self.max_redirects;
        }
        request.max_reply_bytes = request.max_reply_bytes.or(self.max_reply_bytes);
        request.decode = request.decode || self.decode;
        match &self.egress {
            Some(egress) => egress.fetch(request),
            None => self.reach.fetch(request),
        }
    }
}

/// Helpers for reading a buffered reply returned by the lent HTTP client.
pub trait HttpReplyExt: Sized {
    /// Whether the status is 200 to 299.
    #[must_use]
    fn ok(&self) -> bool;

    /// The first header called `name` (case aside), as the host's reply carried it.
    #[must_use]
    fn header(&self, name: &str) -> Option<&str>;

    /// The `Content-Type` header.
    #[must_use]
    fn content_type(&self) -> Option<&str>;

    /// The body as text, with what is not UTF-8 replaced.
    #[must_use]
    fn text(&self) -> String;

    /// The body read as JSON into `T`.
    ///
    /// # Errors
    ///
    /// The member that does not fit, in words.
    fn json<T: FromValue>(&self) -> Result<T, String>;

    /// The reply itself when its status is 200 to 299, else a `status: <code> <reason>` failure that holds no body (a body may hold what
    /// the server was sent).
    ///
    /// # Errors
    ///
    /// `status: <code> <reason>`.
    fn require_ok(self) -> Result<Self, ProviderError>;
}

impl HttpReplyExt for HttpReply {
    fn ok(&self) -> bool {
        (200..300).contains(&self.head.status)
    }

    fn header(&self, name: &str) -> Option<&str> {
        self.head
            .headers
            .iter()
            .find(|each| each.name.eq_ignore_ascii_case(name))
            .map(|each| each.value.expose().as_str())
    }

    fn content_type(&self) -> Option<&str> {
        self.header("content-type")
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body.0).into_owned()
    }

    ///
    ///
    fn json<T: FromValue>(&self) -> Result<T, String> {
        crate::typed::from_json(&self.text())
    }

    ///
    ///
    fn require_ok(self) -> Result<Self, ProviderError> {
        if self.ok() {
            Ok(self)
        } else {
            Err(batey_net::http::failure(
                "status",
                &alloc::format!("{} {}", self.head.status, self.head.reason),
            ))
        }
    }
}
