//! One HTTP request of a reach, sent by the `ureq` agent of the scope's network: its proxy and login, its certificate verifier and
//! its client certificate. The host adds no header, follows a redirect only when asked to (and takes the credentials off one that
//! changes origin), and says nothing of a URL, header or body in a log or a message.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "readers and clocks are std's"
)]

use std::io::{self, Read};
use std::time::Duration;

use canoa::environment::files::{self, word as file_word};
use canoa::network::Network;
use canoa::reach::{
    CONNECT_TIMEOUT_MS, Header, HttpHead, HttpReply, HttpRequest, READ_TIMEOUT_MS, failure, word,
};
use coqui_acp_api::guatiao::Bytes;
use coqui_acp_api::guatiao::library::ProviderError;
use ureq::config::AutoHeaderValue;
use ureq::http::{HeaderName, HeaderValue, Method, Request, header};
use url::Url;

/// Destinations declared for one account-provider call.
pub(super) struct AccountOrigins {
    pub(super) account: String,
    pub(super) origins: Vec<url::Origin>,
}

impl AccountOrigins {
    fn check(&self, url: &Url) -> Result<(), ProviderError> {
        let origin = url.origin();
        if self.origins.contains(&origin) {
            return Ok(());
        }
        Err(files::failure(
            file_word::DENIED,
            &format!(
                "account {} does not declare origin {}",
                self.account,
                origin.ascii_serialization()
            ),
        ))
    }
}

/// The body a request goes out with.
pub(super) enum Outgoing {
    /// None.
    Nothing,
    /// Whole, in memory: sent again on a redirect that keeps the method.
    Bytes(Vec<u8>),
    /// As it is written: sent once.
    Stream(Box<dyn Read + Send>),
}

/// A reply whose head has come and whose body is still to be read.
pub(super) struct Reply {
    pub(super) head: HttpHead,
    pub(super) body: Box<dyn Read + Send>,
}

fn invalid(message: &str) -> ProviderError {
    files::failure(file_word::INVALID, message)
}

/// The words of a request that did not go through, with nothing of it (no address, header or body) in them.
fn refused(error: &ureq::Error) -> ProviderError {
    use ureq::Error as E;
    match error {
        E::Timeout(_) => failure(word::TIMEOUT, "the request took longer than it was given"),
        E::Io(why)
            if matches!(
                why.kind(),
                io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
            ) =>
        {
            failure(word::TIMEOUT, "the request took longer than it was given")
        }
        E::HostNotFound => failure(word::CONNECT, "the host's name is not known"),
        E::ConnectionFailed => failure(word::CONNECT, "the server could not be reached"),
        E::InvalidProxyUrl | E::ConnectProxyFailed(_) => {
            failure(word::PROXY, "the proxy refused or could not be reached")
        }
        E::Tls(_) => failure(word::TLS, "the server's certificate was not accepted"),
        E::BadUri(_) => invalid("the address is not an http or https address"),
        E::BodyExceedsLimit(_) => failure(word::TOO_LARGE, "the reply is longer than it may be"),
        other => {
            let text = other.to_string().to_ascii_lowercase();
            if ["certificate", "tls", "handshake", "pki", "rustls"]
                .iter()
                .any(|part| text.contains(part))
            {
                failure(word::TLS, "the server's certificate was not accepted")
            } else if text.contains("proxy") {
                failure(word::PROXY, "the proxy refused or could not be reached")
            } else {
                failure(word::CONNECT, "the request could not be completed")
            }
        }
    }
}

/// The words of a network that could not make its client.
fn unusable(error: &canoa::network::NetworkError) -> ProviderError {
    let text = error.to_string().to_ascii_lowercase();
    if text.contains("certificate") || text.contains("verif") || text.contains("tls") {
        failure(word::TLS, "the system's certificate verifier cannot start")
    } else {
        failure(word::PROXY, "the proxy cannot be used")
    }
}

/// A time as the request names it: unset is `default`, `0` is no limit.
fn time(asked: Option<u64>, default: u64) -> Option<Duration> {
    match asked {
        None => Some(Duration::from_millis(default)),
        Some(0) => None,
        Some(ms) => Some(Duration::from_millis(ms)),
    }
}

fn client(request: &HttpRequest) -> ureq::config::Config {
    let read = time(request.read_timeout_ms, READ_TIMEOUT_MS);
    let encoding = if request.decode {
        AutoHeaderValue::Provided("gzip, deflate".to_owned().into())
    } else {
        AutoHeaderValue::None
    };
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .max_redirects(0)
        .allow_non_standard_methods(true)
        .user_agent(AutoHeaderValue::None)
        .accept(AutoHeaderValue::None)
        .accept_encoding(encoding)
        .timeout_connect(time(request.connect_timeout_ms, CONNECT_TIMEOUT_MS))
        .timeout_recv_response(read)
        .timeout_recv_body(read)
        .timeout_send_body(read)
        .timeout_global(request.deadline_ms.map(Duration::from_millis))
        .build()
}

/// The address a request is sent to: no user name or password (a credential is a header), no fragment.
fn address(text: &str) -> Result<Url, ProviderError> {
    let mut url = Url::parse(text).map_err(|_| invalid("the address cannot be read"))?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err(invalid("the address is an http or https address"));
    }
    let _ = url.set_username("");
    let _ = url.set_password(None);
    url.set_fragment(None);
    Ok(url)
}

fn headers_of(request: &HttpRequest) -> Result<Vec<(HeaderName, HeaderValue)>, ProviderError> {
    request
        .headers
        .iter()
        .map(|each| {
            let name = HeaderName::from_bytes(each.name.as_bytes())
                .map_err(|_| invalid("a header's name is not valid"))?;
            let mut value = HeaderValue::from_str(each.value.expose())
                .map_err(|_| invalid("a header's value is not valid"))?;
            value.set_sensitive(true);
            Ok((name, value))
        })
        .collect()
}

/// A header that proves who the sender is to the origin that was asked, and goes to no other.
fn credential(name: &HeaderName) -> bool {
    name == header::AUTHORIZATION || name == header::COOKIE || name == header::PROXY_AUTHORIZATION
}

fn once(
    agent: &ureq::Agent,
    method: &Method,
    url: &Url,
    headers: &[(HeaderName, HeaderValue)],
    length: Option<u64>,
    body: &mut Outgoing,
) -> Result<ureq::http::Response<ureq::Body>, ProviderError> {
    let mut builder = Request::builder().method(method.clone()).uri(url.as_str());
    for (name, value) in headers {
        builder = builder.header(name, value);
    }
    let bad = |_| invalid("the request is not valid");
    let result = match core::mem::replace(body, Outgoing::Nothing) {
        Outgoing::Nothing => agent.run(builder.body(()).map_err(bad)?),
        Outgoing::Bytes(bytes) => {
            *body = Outgoing::Bytes(bytes.clone());
            agent.run(builder.body(bytes).map_err(bad)?)
        }
        Outgoing::Stream(reader) => {
            if let Some(length) = length
                && !headers
                    .iter()
                    .any(|(name, _)| name == header::CONTENT_LENGTH)
            {
                builder = builder.header(header::CONTENT_LENGTH, length);
            }
            agent.run(
                builder
                    .body(ureq::SendBody::from_owned_reader(reader))
                    .map_err(bad)?,
            )
        }
    };
    result.map_err(|error| refused(&error))
}

/// The status line and headers of a reply, and what undoes its content coding when the request asked for that.
fn reply_of(
    parts: &ureq::http::response::Parts,
    body: ureq::Body,
    url: &Url,
    decode: bool,
) -> Reply {
    let mut head_headers: Vec<Header> = Vec::new();
    let mut coding = None;
    for (name, value) in &parts.headers {
        let text = String::from_utf8_lossy(value.as_bytes()).into_owned();
        if decode && name == header::CONTENT_ENCODING {
            coding = Some(text.trim().to_ascii_lowercase());
        }
        head_headers.push(Header::new(name.as_str(), text));
    }
    let reader: Box<dyn Read + Send> = Box::new(body.into_reader());
    let reader: Box<dyn Read + Send> = match coding.as_deref() {
        Some("gzip" | "x-gzip") => Box::new(flate2::read::GzDecoder::new(reader)),
        Some("deflate") => Box::new(flate2::read::ZlibDecoder::new(reader)),
        _ => reader,
    };
    if decode && matches!(coding.as_deref(), Some("gzip" | "x-gzip" | "deflate")) {
        head_headers.retain(|each| {
            !each.name.eq_ignore_ascii_case("content-encoding")
                && !each.name.eq_ignore_ascii_case("content-length")
        });
    }
    Reply {
        head: {
            let mut head = HttpHead::new(
                parts.status.as_u16(),
                parts.status.canonical_reason().unwrap_or_default(),
                url.to_string(),
            );
            head.headers = head_headers;
            head
        },
        body: reader,
    }
}

/// Sends `request` through `network`, with `body` as its body, and follows the redirects it asks for.
pub(super) fn send(
    network: &Network,
    request: &HttpRequest,
    mut body: Outgoing,
    origins: Option<&AccountOrigins>,
) -> Result<Reply, ProviderError> {
    let mut method = Method::from_bytes(request.method.to_ascii_uppercase().as_bytes())
        .map_err(|_| invalid("the method is not an HTTP method"))?;
    let mut url = address(&request.url)?;
    let mut headers = headers_of(request)?;
    if origins.is_some() {
        if method == Method::CONNECT {
            return Err(invalid("account HTTP cannot open a CONNECT tunnel"));
        }
        if headers.iter().any(|(name, _)| name == header::HOST) {
            return Err(invalid("account HTTP takes the Host header from the URL"));
        }
    }
    let agent = network
        .agent(client(request))
        .map_err(|error| unusable(&error))?;
    // A body that is written as it goes cannot be sent a second time, and a method that changes things is the caller's to repeat.
    let follows = request.max_redirects > 0
        && matches!(method, Method::GET | Method::HEAD | Method::OPTIONS)
        && !matches!(body, Outgoing::Stream(_));
    let mut hops = 0;
    loop {
        if let Some(origins) = origins {
            origins.check(&url)?;
        }
        let response = once(
            &agent,
            &method,
            &url,
            &headers,
            request.body_length,
            &mut body,
        )?;
        let status = response.status();
        let next = response
            .headers()
            .get(header::LOCATION)
            .and_then(|value| value.to_str().ok())
            .filter(|_| matches!(status.as_u16(), 301 | 302 | 303 | 307 | 308))
            .and_then(|location| url.join(location).ok())
            .filter(|next| matches!(next.scheme(), "http" | "https"));
        if let Some(mut next) = next.filter(|_| follows && hops < request.max_redirects) {
            next.set_fragment(None);
            let _ = next.set_username("");
            let _ = next.set_password(None);
            if next.origin() != url.origin() {
                headers.retain(|(name, _)| !credential(name));
            }
            if status.as_u16() == 303 {
                if method != Method::HEAD {
                    method = Method::GET;
                }
                body = Outgoing::Nothing;
                headers.retain(|(name, _)| {
                    name != header::CONTENT_LENGTH && name != header::CONTENT_TYPE
                });
            }
            url = next;
            hops += 1;
            continue;
        }
        tracing::debug!(
            target: "canoa_host::reach",
            "http {method} {} answered {}",
            url.host_str().unwrap_or_default(),
            status.as_u16()
        );
        let (parts, body) = response.into_parts();
        return Ok(reply_of(&parts, body, &url, request.decode));
    }
}

/// Sends `request` and reads the whole reply, which may be `limit` bytes long (`0` for any length).
pub(super) fn fetch(
    network: &Network,
    mut request: HttpRequest,
    limit: u64,
    origins: Option<&AccountOrigins>,
) -> Result<HttpReply, ProviderError> {
    let outgoing = match request.body.take() {
        None => Outgoing::Nothing,
        Some(Bytes(bytes)) => Outgoing::Bytes(bytes),
    };
    let mut reply = send(network, &request, outgoing, origins)?;
    let mut body = Vec::new();
    let bound = if limit == 0 {
        u64::MAX
    } else {
        limit.saturating_add(1)
    };
    reply
        .body
        .by_ref()
        .take(bound)
        .read_to_end(&mut body)
        .map_err(|error| refused(&ureq::Error::Io(error)))?;
    if limit != 0 && body.len() as u64 > limit {
        return Err(failure(
            word::TOO_LARGE,
            &format!("the reply is longer than the {limit} bytes asked for"),
        ));
    }
    Ok(HttpReply::new(reply.head, body))
}
