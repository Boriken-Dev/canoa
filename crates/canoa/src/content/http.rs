//! Bounded HTTP metadata reads for native content providers on Canoa's network.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::time::Duration;
use std::io::Read as _;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::de::DeserializeOwned;
use ureq::http::HeaderMap;
use url::Url;

use super::{Refusal, RefusalKind, Target, is_component};
use batey_net::network::Network;

/// The limit for one API metadata reply.
pub const DOCUMENT_BYTES: u64 = 8 << 20;

/// Decode one UTF-8 URI segment.
#[must_use]
pub fn component(text: &str) -> Option<String> {
    let decoded = percent_encoding::percent_decode_str(text)
        .decode_utf8()
        .ok()?;
    is_component(&decoded).then(|| decoded.into_owned())
}

/// A full Git SHA-1 object id.
#[must_use]
pub fn git_oid(text: &str) -> bool {
    hex_digest(text, 40)
}

/// Whether the digest is hex of the expected length.
#[must_use]
pub fn hex_digest(text: &str, digits: usize) -> bool {
    text.len() == digits && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// Build an HTTP URL under `base` from individual path segments.
#[must_use]
pub fn at(base: &Url, segments: &[&str]) -> Url {
    let mut url = base.clone();
    if let Ok(mut path) = url.path_segments_mut() {
        path.pop_if_empty().extend(segments.iter().copied());
    }
    url
}

/// A bounded metadata client for one content request.
#[derive(Debug)]
pub struct Read {
    agent: ureq::Agent,
    place: String,
}

/// An HTTP response that passed the size and status checks.
#[derive(Debug)]
pub struct Reply {
    /// The response headers.
    pub headers: HeaderMap,
    /// The response body.
    pub body: Vec<u8>,
}

impl Read {
    /// Use the host's network, without automatic redirects.
    ///
    /// # Errors
    /// The network is unavailable.
    pub fn new(network: &Network, target: &Target) -> Result<Self, Refusal> {
        let place = guamo::Uri::parse(&target.uri).map_or_else(
            |_| "content URI".to_owned(),
            |uri| {
                let bare = uri.without_query();
                match bare.authority() {
                    Some(authority) => {
                        let host = authority.rsplit('@').next().unwrap_or_default();
                        let path = bare.path().strip_prefix('/').unwrap_or(bare.path());
                        format!("{}://{host}/{path}", bare.scheme())
                    }
                    None => "content URI".to_owned(),
                }
            },
        );
        let timeout = if target.timeout_ms == 0 {
            30_000
        } else {
            target.timeout_ms
        };
        let config = ureq::Agent::config_builder()
            .max_redirects(0)
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_millis(timeout)))
            .build();
        let agent = network.agent(config).map_err(|_| {
            Refusal::new(
                RefusalKind::Unreachable,
                format!("{place}: the network is unavailable"),
            )
        })?;
        Ok(Self { agent, place })
    }

    /// Explain a refusal without including a response body or query string.
    #[must_use]
    pub fn refusal(&self, kind: RefusalKind, why: &str) -> Refusal {
        Refusal::new(kind, format!("{}: {why}", self.place))
    }

    /// Fetch a bounded response from an API endpoint.
    ///
    /// # Errors
    /// The request failed or the response exceeded `max_bytes`.
    pub fn get(&self, url: &Url, accept: &str, max_bytes: u64) -> Result<Reply, Refusal> {
        let response = self
            .agent
            .get(url.as_str())
            .header("user-agent", "Canoa")
            .header("accept", accept)
            .call()
            .map_err(|error| {
                let kind = if matches!(error, ureq::Error::Timeout(_)) {
                    RefusalKind::Timeout
                } else {
                    RefusalKind::Unreachable
                };
                self.refusal(kind, "the API request failed")
            })?;
        let (parts, body) = response.into_parts();
        let status = parts.status.as_u16();
        if !parts.status.is_success() {
            let exhausted = header(&parts.headers, "x-ratelimit-remaining") == Some("0");
            let kind = match status {
                404 | 410 => RefusalKind::NotFound,
                429 => RefusalKind::RateLimited,
                403 if exhausted || parts.headers.contains_key("retry-after") => {
                    RefusalKind::RateLimited
                }
                401 | 403 => RefusalKind::Denied,
                300..=399 => RefusalKind::RefusedPlace,
                _ => RefusalKind::BadReply,
            };
            let mut refusal = self.refusal(kind, &format!("the API answered HTTP {status}"));
            if kind == RefusalKind::RateLimited {
                refusal.retry_after_seconds = header(&parts.headers, "retry-after")
                    .and_then(|value| value.parse().ok())
                    .or_else(|| {
                        let reset: u64 =
                            header(&parts.headers, "x-ratelimit-reset")?.parse().ok()?;
                        let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
                        Some(reset.saturating_sub(now))
                    });
            }
            return Err(refusal);
        }
        let mut bytes = Vec::new();
        body.into_reader()
            .take(max_bytes.saturating_add(1))
            .read_to_end(&mut bytes)
            .map_err(|error| {
                let kind = if error.kind() == std::io::ErrorKind::TimedOut {
                    RefusalKind::Timeout
                } else {
                    RefusalKind::Unreachable
                };
                self.refusal(kind, "the API response was interrupted")
            })?;
        if bytes.len() as u64 > max_bytes {
            return Err(self.refusal(
                RefusalKind::TooLarge,
                "the API response exceeded the byte limit",
            ));
        }
        Ok(Reply {
            headers: parts.headers,
            body: bytes,
        })
    }

    /// Read a JSON API reply and its pagination headers.
    ///
    /// # Errors
    /// The request failed or the response was outside the documented shape.
    pub fn json<T: DeserializeOwned>(&self, url: &Url) -> Result<(T, HeaderMap), Refusal> {
        let reply = self.get(url, "application/json", DOCUMENT_BYTES)?;
        let value = serde_json::from_slice(&reply.body).map_err(|_| {
            self.refusal(
                RefusalKind::BadReply,
                "the API did not return the expected JSON",
            )
        })?;
        Ok((value, reply.headers))
    }
}

/// Read one text response header.
#[must_use]
pub fn header<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name)?.to_str().ok()
}

/// Extract only a cursor value from `rel=next`. The provider builds the next URL itself.
#[must_use]
pub fn next_query(headers: &HeaderMap, url: &Url, key: &str) -> Option<String> {
    for line in headers.get_all("link") {
        for link in line.to_str().ok()?.split(',') {
            let (address, params) = link.trim().strip_prefix('<')?.split_once('>')?;
            if !params
                .split(';')
                .any(|param| matches!(param.trim(), "rel=next" | "rel=\"next\""))
            {
                continue;
            }
            let next = url.join(address).ok()?;
            if next.origin() == url.origin() && next.path() == url.path() {
                return next
                    .query_pairs()
                    .find(|(name, _)| name == key)
                    .map(|(_, value)| value.to_string());
            }
        }
    }
    None
}
