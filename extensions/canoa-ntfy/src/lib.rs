//! ntfy for Canoa: a phone push notifier (`notifier` Guatiao provider `ntfy`) that posts each notice to a ntfy-style server, which
//! pushes it to the phones subscribed to the topic, and takes the person's answer to an approval back.
//!
//! [`library`] is what a Canoa host loads. The provider is stateless: every call is handed the entry's settings, so the host keeps
//! the token as a secret and nothing here holds one between calls.
//!
//! An approval carries two buttons. Each is an `http` action of ntfy's: the phone posts the person's answer to a topic made for that
//! one notice, `TOPIC-r-NONCE`, whose name only the notice holds. [`Notifier::reply`] reads that topic's JSON stream, and an answer
//! counts only when it carries the same nonce as the topic.
#![forbid(unsafe_code)]

extern crate alloc;

use canoa::reach::HostReach;
use core::num::NonZeroU32;
use core::time::Duration;
use std::io::BufRead as _;
use std::time::Instant;

use canoa::network::Network;
use canoa::notifier::{
    Delivery, Notice, Notifier, NotifierError, NotifierInfo, Reply, ReplyRequest, SendRequest,
    Urgency, WithdrawRequest,
};
use coqui_acp_api::guatiao::library::ProviderError;
use coqui_acp_api::guatiao::{FromValue, Provider, Schema, Secret, ToValue};
use guatiao_intake::Form;
use serde_json::{Value, json};

#[cfg(feature = "standin")]
pub mod standin;
mod texts;

pub use texts::texts;

/// The name this crate's library is registered under.
pub const LIBRARY: &str = "canoa-ntfy";

/// The server a notifier entry that names none posts to.
pub const DEFAULT_SERVER: &str = "https://ntfy.sh";

/// What separates a topic from the nonce of a notice in the topic its answer is posted to.
pub const REPLY_INFIX: &str = "-r-";

/// The longest topic a ntfy server takes.
const LONGEST_TOPIC: usize = 64;

/// How long a call may take when the entry says nothing.
const TIMEOUT_SECONDS: u32 = 10;

/// What a notifier entry of this provider is set up with.
#[derive(ToValue, FromValue, Schema, Form)]
#[map(crate = ::coqui_acp_api::guatiao)]
#[form(section(id = "ntfy", label = "ntfy"))]
struct NtfySettings {
    /// The server notices are posted to; empty is ntfy.sh.
    #[schema(
        section = "ntfy",
        title = "Server",
        format = "uri",
        destination = "origin"
    )]
    server: Option<String>,
    /// The topic the phone subscribes to: 1 to 64 letters, digits, `-` and `_`. Anyone who knows it can read what is posted to it.
    #[schema(section = "ntfy", title = "Topic")]
    topic: String,
    /// The access token the server asks for, sent as `Authorization: Bearer`; none posts without one.
    #[schema(section = "ntfy", title = "Token")]
    #[form(widget = "password")]
    token: Option<Secret<String>>,
    /// The address of the host's web page as the phone reaches it: a notice about something on that page opens it there when tapped.
    /// The address passes through the server.
    #[schema(section = "ntfy", title = "Web page")]
    page: Option<String>,
    /// Send only the event's name and no session title or agent: the notice passes through the server.
    #[schema(section = "ntfy", title = "Redact", default = Some(false))]
    redact: Option<bool>,
    /// How long the server may take to answer, in seconds; 10 when empty.
    #[schema(advanced, section = "ntfy", title = "Time to answer")]
    #[form(unit = "s")]
    timeout_seconds: Option<NonZeroU32>,
}

/// The phone push notifier.
#[derive(Default, Debug, Clone, Copy, Provider)]
#[provider(Notifier, id = "ntfy", crate = ::coqui_acp_api::guatiao)]
pub struct Ntfy;

/// An entry's settings, read and checked.
struct Settings {
    server: String,
    topic: String,
    token: Option<String>,
    redact: bool,
    page: Option<url::Url>,
    timeout: Duration,
}

fn bad(why: impl Into<String>) -> ProviderError {
    NotifierError::Bad(why.into()).into()
}

impl Settings {
    fn of(text: &str) -> Result<Self, ProviderError> {
        let given: NtfySettings = canoa::settings::read(text).map_err(bad)?;
        let said = |text: Option<&str>| {
            text.map(str::trim)
                .filter(|text| !text.is_empty())
                .map(str::to_owned)
        };
        let server = said(given.server.as_deref()).unwrap_or_else(|| DEFAULT_SERVER.to_owned());
        let parsed = url::Url::parse(&server)
            .map_err(|_| bad("server is not an address"))
            .and_then(|url| {
                if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
                    Err(bad("server is not an http or https address"))
                } else if !url.username().is_empty()
                    || url.password().is_some()
                    || url.query().is_some()
                    || url.fragment().is_some()
                {
                    Err(bad(
                        "server holds a login, a query or a fragment: the token has its own setting",
                    ))
                } else {
                    Ok(url)
                }
            })?;
        let topic = said(Some(&given.topic)).ok_or_else(|| bad("topic is missing"))?;
        if !topic_is_word(&topic) {
            return Err(bad(
                "topic is 1 to 64 letters, digits, - and _ and nothing else",
            ));
        }
        let token = said(given.token.as_ref().map(|token| token.expose().as_str()));
        if token
            .as_deref()
            .is_some_and(|token| token.chars().any(|c| c.is_control() || c.is_whitespace()))
        {
            return Err(bad("token holds a space or a control character"));
        }
        let page = said(given.page.as_deref())
            .map(|page| web_page(&page))
            .transpose()?;
        let seconds = u64::from(
            given
                .timeout_seconds
                .map_or(TIMEOUT_SECONDS, NonZeroU32::get),
        );
        Ok(Self {
            server: parsed.as_str().trim_end_matches('/').to_owned(),
            topic,
            token,
            redact: given.redact.unwrap_or(false),
            page,
            timeout: Duration::from_secs(seconds),
        })
    }

    /// The web page's address with `query` added, for a notice that brings something up on it.
    fn link(&self, query: &str) -> Option<String> {
        let mut page = self.page.clone()?;
        page.query_pairs_mut()
            .extend_pairs(url::form_urlencoded::parse(query.as_bytes()));
        Some(page.into())
    }

    /// The address of `topic` on the server.
    fn at(&self, topic: &str) -> String {
        format!("{}/{topic}", self.server)
    }

    /// An agent that sends through the person's network, answering a status as a value.
    fn agent(&self, timeout: Duration) -> Result<ureq::Agent, ProviderError> {
        let config = ureq::Agent::config_builder()
            .max_redirects(0)
            .http_status_as_error(false)
            .timeout_global(Some(timeout))
            .build();
        Network::current().agent(config).map_err(|error| {
            NotifierError::Unavailable(format!("the network is not usable: {error}")).into()
        })
    }

    fn authorized<B>(&self, request: ureq::RequestBuilder<B>) -> ureq::RequestBuilder<B> {
        match &self.token {
            Some(token) => request.header("authorization", format!("Bearer {token}")),
            None => request,
        }
    }
}

/// The web page's address a notice opens: http or https, with a host and no login, which a notice would hand to the server.
fn web_page(text: &str) -> Result<url::Url, ProviderError> {
    let url = url::Url::parse(text).map_err(|_| bad("page is not an address"))?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err(bad("page is not an http or https address"));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(bad("page holds a login"));
    }
    Ok(url)
}

fn topic_is_word(topic: &str) -> bool {
    (1..=LONGEST_TOPIC).contains(&topic.len())
        && topic
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// What a status other than success means, in one line that holds no secret.
fn refusal(status: u16) -> ProviderError {
    match status {
        401 | 403 => NotifierError::Auth(format!("the server refused the token (HTTP {status})")),
        _ => NotifierError::Rejected(format!("the server answered HTTP {status}")),
    }
    .into()
}

/// A failure to reach the server: the address names no secret, the token is in a header.
fn unreachable(url: &str, error: &ureq::Error) -> ProviderError {
    NotifierError::Unavailable(format!("{url}: {error}")).into()
}

/// The server's priority for an urgency: 2 low, 3 default, 4 high.
const fn priority(urgency: Urgency) -> u8 {
    match urgency {
        Urgency::Low => 2,
        Urgency::High => 4,
        _ => 3,
    }
}

/// The words the server is sent: the notice's own, or under `redact` the brand's name and the event's.
fn words(settings: &Settings, notice: &Notice) -> (String, String) {
    if settings.redact {
        (
            canoa::brand::NAME.to_owned(),
            notice.event.replace('_', " "),
        )
    } else {
        (notice.title.clone(), notice.body.clone())
    }
}

/// The two ends of an answer a notice asks for: the topic it is posted to and the buttons that post it.
struct Asking {
    topic: String,
    actions: Vec<Value>,
}

impl Asking {
    fn of(settings: &Settings, notice: &Notice) -> Result<Option<Self>, ProviderError> {
        if notice.actions.is_empty() {
            return Ok(None);
        }
        let nonce = notice
            .reply
            .as_ref()
            .map(|reply| reply.nonce.as_str())
            .ok_or_else(|| bad("a notice with actions names no nonce to answer by"))?;
        if !(16..=64).contains(&nonce.len()) || !nonce.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return Err(bad("the nonce is 16 to 64 letters and digits"));
        }
        let topic = format!("{}{REPLY_INFIX}{nonce}", settings.topic);
        if topic.len() > LONGEST_TOPIC {
            return Err(bad(format!(
                "topic is too long to carry answers: at most {} characters",
                LONGEST_TOPIC - REPLY_INFIX.len() - nonce.len()
            )));
        }
        let url = settings.at(&topic);
        let actions = notice
            .actions
            .iter()
            .take(3)
            .map(|action| {
                json!({
                    "action": "http",
                    "label": action.label,
                    "url": url,
                    "method": "POST",
                    "body": json!({"action": action.id, "nonce": nonce}).to_string(),
                    "clear": true,
                })
            })
            .collect();
        Ok(Some(Self { topic, actions }))
    }
}

/// What `send` hands on as the delivery's id: the notice's id on the server and the topic its answer comes back on.
fn delivery_id(id: Option<&str>, reply: Option<&str>) -> String {
    json!({"id": id, "reply": reply}).to_string()
}

fn delivered(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or(Value::Null)
}

impl Notifier for Ntfy {
    fn describe(&self) -> Result<NotifierInfo, ProviderError> {
        let mut info = NotifierInfo::new("ntfy", "Phone (ntfy)").taking::<NtfySettings>()?;
        info.replies = true;
        info.help = Some(
            "Pushes each notice to a phone through a ntfy server. The notice passes through that server and anyone who knows the topic can read it; an access token and a topic nobody guesses keep it yours, and Redact sends only the event's name. An approval adds Allow and Refuse buttons whose answer comes back through a topic made for that one request."
                .to_owned(),
        );
        Ok(info)
    }

    fn send(
        &self,
        request: SendRequest,
        _reach: &dyn HostReach,
    ) -> Result<Delivery, ProviderError> {
        let settings = Settings::of(&request.settings)?;
        let notice = request.notice;
        let asking = Asking::of(&settings, &notice)?;
        let (title, message) = words(&settings, &notice);
        let mut body = json!({
            "topic": settings.topic,
            "title": title,
            "message": message,
            "priority": priority(notice.urgency),
        });
        if let Some(asking) = &asking {
            body["actions"] = Value::Array(asking.actions.clone());
        }
        // Tapping the notice opens what it is about. The address is ntfy's `click`.
        if let Some(link) = notice.open.as_deref().and_then(|open| settings.link(open)) {
            body["click"] = Value::from(link);
        }
        let url = settings.server.clone();
        let agent = settings.agent(settings.timeout)?;
        let mut response = settings
            .authorized(agent.post(&url))
            .header("content-type", "application/json")
            .send(body.to_string())
            .map_err(|error| unreachable(&url, &error))?;
        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(refusal(status));
        }
        let said: Value = response
            .body_mut()
            .with_config()
            .limit(64 * 1024)
            .read_to_string()
            .map_or(Value::Null, |text| delivered(&text));
        let id = said.get("id").and_then(Value::as_str);
        let mut delivery = Delivery::new(delivery_id(
            id,
            asking.as_ref().map(|asking| asking.topic.as_str()),
        ));
        delivery.replies = asking.is_some();
        Ok(delivery)
    }

    fn reply(
        &self,
        request: ReplyRequest,
        _reach: &dyn HostReach,
    ) -> Result<Option<Reply>, ProviderError> {
        let settings = Settings::of(&request.settings)?;
        let held = delivered(&request.delivery);
        let Some(topic) = held.get("reply").and_then(Value::as_str) else {
            return Ok(None);
        };
        let Some(nonce) = topic
            .rsplit_once(REPLY_INFIX)
            .map(|(_, nonce)| nonce.to_owned())
        else {
            return Ok(None);
        };
        let wait = Duration::from_millis(request.wait_ms.max(1));
        let until = Instant::now() + wait;
        let found = stream(&settings, topic, &nonce, wait, until);
        // An answer that is not there yet is the same however the stream ended: the call lasts as long as it was asked to, so a
        // server that closes at once is not asked again in a loop.
        if matches!(found, Ok(None)) || (found.is_err() && Instant::now() >= until) {
            std::thread::sleep(until.saturating_duration_since(Instant::now()));
            return Ok(None);
        }
        found
    }

    fn withdraw(
        &self,
        request: WithdrawRequest,
        _reach: &dyn HostReach,
    ) -> Result<(), ProviderError> {
        let settings = Settings::of(&request.settings)?;
        let held = delivered(&request.delivery);
        let Some(id) = held.get("id").and_then(Value::as_str) else {
            return Ok(());
        };
        if id.is_empty()
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        {
            return Ok(());
        }
        let url = settings.at(&format!("{}/{id}", settings.topic));
        let agent = settings.agent(settings.timeout)?;
        let response = settings
            .authorized(agent.delete(&url))
            .call()
            .map_err(|error| unreachable(&url, &error))?;
        let status = response.status().as_u16();
        // A server that has already forgotten the notice has nothing left to take away.
        if (200..300).contains(&status) || status == 404 {
            Ok(())
        } else {
            Err(refusal(status))
        }
    }
}

/// Reads the JSON stream of `topic` until an answer that carries `nonce` or `until`.
fn stream(
    settings: &Settings,
    topic: &str,
    nonce: &str,
    wait: Duration,
    until: Instant,
) -> Result<Option<Reply>, ProviderError> {
    let url = format!("{}/json?since=all", settings.at(topic));
    let agent = settings.agent(wait)?;
    let response = settings
        .authorized(agent.get(&url))
        .call()
        .map_err(|error| unreachable(&settings.at(topic), &error))?;
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(refusal(status));
    }
    let mut lines = std::io::BufReader::new(
        response
            .into_body()
            .into_with_config()
            .limit(1 << 20)
            .reader(),
    );
    let mut line = String::new();
    while Instant::now() < until {
        line.clear();
        match lines.read_line(&mut line) {
            Ok(0) | Err(_) => return Ok(None),
            Ok(_) => {}
        }
        let Ok(event) = serde_json::from_str::<Value>(line.trim()) else {
            continue;
        };
        if event.get("event").and_then(Value::as_str) != Some("message") {
            continue;
        }
        let answer = event
            .get("message")
            .and_then(Value::as_str)
            .and_then(|text| serde_json::from_str::<Value>(text).ok());
        let Some(answer) = answer else { continue };
        // Whoever posts to the topic is not the person unless the answer carries the nonce only the notice holds.
        if answer.get("nonce").and_then(Value::as_str) != Some(nonce) {
            continue;
        }
        if let Some(action) = answer.get("action").and_then(Value::as_str) {
            return Ok(Some(Reply::new(action, nonce)));
        }
    }
    Ok(None)
}

// What this crate offers as a library the host links: handed to `Registry::register_local`.
coqui_acp_api::guatiao::local_providers!(
    id = "canoa-ntfy",
    version = env!("CARGO_PKG_VERSION"),
    providers = [Ntfy]
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timeout_seconds_defaults_to_ten_and_refuses_zero() {
        let default = Settings::of(r#"{"topic": "boat"}"#).expect("default timeout");
        assert_eq!(default.timeout, Duration::from_secs(10));

        let custom =
            Settings::of(r#"{"topic": "boat", "timeout_seconds": 1}"#).expect("one second");
        assert_eq!(custom.timeout, Duration::from_secs(1));

        let Err(error) = Settings::of(r#"{"topic": "boat", "timeout_seconds": 0}"#) else {
            panic!("zero timeout_seconds must be refused");
        };
        assert!(error.to_string().contains("timeout_seconds"), "{error}");
    }
}
