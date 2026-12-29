//! Who answered a permission request, for the session's history and every client.
//!
//! A client says how it answered under [`CLAIM`] in its response's `_meta`. Where the response enters the host, [`Stamped`]
//! replaces that with [`RECORD`]: the claim's words held to a short list, and the way the client is connected, which it cannot
//! say for itself. A hook or an approver that answers is marked by [`by_host`]. The history keeps [`RECORD`] on the answer's
//! line and every client is told with [`NOTICE`].

use alloc::collections::BTreeMap;
use core::time::Duration;

use coqui_acp_api::guatiao::Alloc;
use coqui_acp_api::guatiao::{FromValue, ToValue};
use coqui_acp_history::{Body, Document};
use coqui_transport::{Channel, Failure};
use serde_json::{Map, Value};

/// The `_meta` key, `true` in the answer to `initialize`, by which a client knows the host reads [`CLAIM`].
pub(crate) const READS: &str = "dev.boriken.canoa/answers";
/// The `_meta` key of a response in which a client says how it answered.
pub(crate) const CLAIM: &str = "dev.boriken.canoa/answer";
/// The `_meta` key of an answer, and of its line in the history, holding what the host records of who answered.
pub(crate) const RECORD: &str = "dev.boriken.canoa/answered";
/// The notification that tells a client who answered a request.
pub(crate) const NOTICE: &str = "_dev.boriken.canoa/answered";

/// The most characters kept of a name a client or an entry gives.
const MAX_NAME: usize = 80;

/// What a client says of its answer.
#[derive(ToValue, FromValue, Debug, Clone, Default)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct Claim {
    /// `person`, `rule` or `bypass`.
    how: Option<String>,
    /// `app`, `browser`, `phone` or `extension`.
    device: Option<String>,
    /// The browser's name.
    name: Option<String>,
    /// What the rule that answered is kept for.
    rule: Option<String>,
    /// What the person did with a refusal: `stop` or `message`.
    then: Option<String>,
}

/// What the host records of one answer.
#[derive(ToValue, FromValue, Debug, Clone, Default, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao)]
pub(crate) struct Answered {
    /// `person`, `rule`, `bypass`, `profile`, `approver` or `timeout`.
    pub(crate) how: String,
    /// How the answerer reached the host: `app`, `extension`, `page`, `device` or `host`.
    pub(crate) via: String,
    pub(crate) device: Option<String>,
    pub(crate) name: Option<String>,
    pub(crate) rule: Option<String>,
    pub(crate) then: Option<String>,
    /// The kind of the option chosen (`allow_once`, `reject_once`, ...), filled in by who saw the request.
    pub(crate) kind: Option<String>,
}

fn clipped(text: Option<String>) -> Option<String> {
    let text: String = text?
        .chars()
        .filter(|each| !each.is_control())
        .take(MAX_NAME)
        .collect();
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

fn one_of(text: Option<String>, allowed: &[&str]) -> Option<String> {
    text.filter(|text| allowed.contains(&text.as_str()))
}

impl Answered {
    /// What `claim` amounts to, from a client that reached the host by `via`. A client says neither that a hook or an approver
    /// answered nor that nobody did: those are the host's to say.
    fn of_client(claim: Claim, via: &str) -> Self {
        Self {
            how: one_of(claim.how, &["person", "rule", "bypass"])
                .unwrap_or_else(|| "person".to_owned()),
            via: via.to_owned(),
            device: one_of(claim.device, &["app", "browser", "phone", "extension"]),
            name: clipped(claim.name),
            rule: clipped(claim.rule),
            then: one_of(claim.then, &["stop", "message"]),
            kind: None,
        }
    }
}

/// `value` as the JSON a message or a history line carries, with what it does not say left out.
fn to_json<T: ToValue>(value: &T) -> Option<Value> {
    let value = value.to_value().ok()?;
    match guatiao_serde::adapt::from_value::<Value>(&value).ok()? {
        Value::Object(map) => Some(Value::Object(
            map.into_iter()
                .filter(|(_, each)| !each.is_null())
                .collect(),
        )),
        other => Some(other),
    }
}

fn from_json<T: FromValue>(json: &Value) -> Option<T> {
    let value = guatiao_serde::adapt::to_value_in(json, Alloc::rust()).ok()?;
    T::from_value(&value).ok()
}

fn object(entries: impl IntoIterator<Item = (&'static str, Value)>) -> Value {
    Value::Object(
        entries
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value))
            .collect(),
    )
}

/// The `_meta` of a history line that records `record`.
pub(crate) fn line_meta(record: &Answered) -> Option<Value> {
    Some(object([(RECORD, to_json(record)?)]))
}

/// The record a `_meta` holds.
pub(crate) fn recorded(meta: Option<&Value>) -> Option<Answered> {
    from_json(meta?.get(RECORD)?)
}

/// The `result` of a response to a permission request with `outcome`, and `_meta` saying `record`.
pub(crate) fn result(outcome: &Value, record: &Answered) -> Value {
    let mut entries = vec![("outcome", outcome.clone())];
    if let Some(meta) = line_meta(record) {
        entries.push(("_meta", meta));
    }
    object(entries)
}

/// The response `message`, if it answers a permission request, with its `_meta` changed by `change`.
fn with_meta(message: &[u8], change: impl FnOnce(&mut Map<String, Value>)) -> Option<Vec<u8>> {
    // Without an escape, a message that has the key has it as these bytes.
    if !contains(message, b"\"outcome\"") && !message.contains(&b'\\') {
        return None;
    }
    // typed-boundary: free-form an ACP message is passed on whole, with only its `_meta` changed
    let mut response: Value = serde_json::from_slice(message).ok()?;
    if response.get("method").is_some() || response.get("id").is_none() {
        return None;
    }
    let result = response.get_mut("result")?.as_object_mut()?;
    if !result.get("outcome").is_some_and(Value::is_object) {
        return None;
    }
    let mut meta = match result.remove("_meta") {
        Some(Value::Object(meta)) => meta,
        _ => Map::new(),
    };
    change(&mut meta);
    if !meta.is_empty() {
        result.insert("_meta".to_owned(), Value::Object(meta));
    }
    serde_json::to_vec(&response).ok()
}

/// The response `message` marked as the host's own: a hook's (`how` = `profile`), an approver's (`approver`), or the refusal of
/// a request nobody answered in time (`timeout`). Any other message is returned as it is.
pub(crate) fn by_host(message: Vec<u8>, how: &str, name: &str) -> Vec<u8> {
    let record = Answered::by_host(how, name);
    with_meta(&message, |meta| {
        if let Some(value) = to_json(&record) {
            meta.insert(RECORD.to_owned(), value);
        }
    })
    .unwrap_or(message)
}

impl Answered {
    /// The record of an answer the host gave itself.
    pub(crate) fn by_host(how: &str, name: &str) -> Self {
        Self {
            how: how.to_owned(),
            via: "host".to_owned(),
            name: clipped(Some(name.to_owned())),
            ..Self::default()
        }
    }
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|part| part == needle)
}

/// Each of `options`' id and kind.
fn kinds(options: &[Value]) -> Vec<(String, String)> {
    options
        .iter()
        .filter_map(|option| {
            Some((
                text(option, "/optionId")?.to_owned(),
                text(option, "/kind")?.to_owned(),
            ))
        })
        .take(32)
        .collect()
}

/// The kind of the option `outcome` chose, of those offered as `options`.
fn chosen_kind(options: &[(String, String)], outcome: &Value) -> Option<String> {
    let chosen = text(outcome, "/optionId")?;
    options
        .iter()
        .find(|(id, _)| id == chosen)
        .map(|(_, kind)| kind.clone())
}

/// A permission request the agent made, as much of it as naming its answer needs.
pub(crate) struct Asked {
    pub(crate) session: String,
    pub(crate) call: String,
    /// Each option's id and kind.
    options: Vec<(String, String)>,
}

fn text<'a>(value: &'a Value, pointer: &str) -> Option<&'a str> {
    value.pointer(pointer).and_then(Value::as_str)
}

impl Asked {
    /// `message` as a `session/request_permission`.
    pub(crate) fn read(message: &Value) -> Option<Self> {
        if text(message, "/method") != Some("session/request_permission") {
            return None;
        }
        let options = message
            .pointer("/params/options")
            .and_then(Value::as_array)
            .map_or_else(Vec::new, |options| kinds(options));
        Some(Self {
            session: text(message, "/params/sessionId")?.to_owned(),
            call: text(message, "/params/toolCall/toolCallId")?.to_owned(),
            options,
        })
    }

    /// What `response` answered this with and who the record says did, when the response carries a record.
    pub(crate) fn answered(&self, response: &Value) -> Option<(Value, Answered)> {
        let result = response.get("result")?;
        let outcome = result.get("outcome")?.clone();
        let mut record = recorded(result.get("_meta"))?;
        record.kind = chosen_kind(&self.options, &outcome);
        Some((outcome, record))
    }
}

/// [`NOTICE`] for the answer to the call `call` of the session `session`, as bytes.
pub(crate) fn notice(
    session: &str,
    call: &str,
    at: Option<&str>,
    outcome: &Value,
    record: &Answered,
) -> Option<Vec<u8>> {
    let mut params = vec![
        ("sessionId", Value::from(session)),
        ("toolCallId", Value::from(call)),
        ("outcome", outcome.clone()),
        ("answered", to_json(record)?),
    ];
    if let Some(at) = at {
        params.push(("at", Value::from(at)));
    }
    serde_json::to_vec(&object([
        ("jsonrpc", Value::from("2.0")),
        ("method", Value::from(NOTICE)),
        ("params", object(params)),
    ]))
    .ok()
}

/// The notices of every answer `history` records, oldest first, for the session its client calls `session`.
pub(crate) fn notices(history: &Document, session: &str) -> Vec<Vec<u8>> {
    // An answer's line holds the record as the response carried it; the kind is the chosen option's, which the
    // request's line names.
    let mut offered = BTreeMap::new();
    history
        .lines
        .iter()
        .filter_map(|line| match &line.body {
            Body::PermissionRequest { tool_call, options } => {
                offered.insert(text(tool_call, "/toolCallId")?, kinds(options));
                None
            }
            Body::PermissionAnswer {
                tool_call_id,
                outcome,
            } => {
                let mut record = recorded(line.meta.as_ref())?;
                record.kind = offered
                    .get(tool_call_id.as_str())
                    .and_then(|options| chosen_kind(options, outcome));
                notice(session, tool_call_id, line.at.as_deref(), outcome, &record)
            }
            _ => None,
        })
        .collect()
}

/// A client's end of a connection, whose answers are stamped with how the client reached the host.
pub(crate) struct Stamped<'a, C: ?Sized> {
    inner: &'a C,
    via: Option<&'static str>,
}

impl<'a, C: ?Sized> Stamped<'a, C> {
    /// `inner`, whose client reached the host by `via`; with none, as for a connection the host made itself, nothing is changed.
    pub(crate) const fn new(inner: &'a C, via: Option<&'static str>) -> Self {
        Self { inner, via }
    }
}

/// The response `message` of a client that reached the host by `via`, its claim replaced by the host's record.
fn stamp(message: Vec<u8>, via: &str) -> Vec<u8> {
    with_meta(&message, |meta| {
        let claim = meta
            .remove(CLAIM)
            .and_then(|claim| from_json::<Claim>(&claim))
            .unwrap_or_default();
        meta.remove(RECORD);
        if let Some(value) = to_json(&Answered::of_client(claim, via)) {
            meta.insert(RECORD.to_owned(), value);
        }
    })
    .unwrap_or(message)
}

impl<C: Channel + ?Sized> Channel for Stamped<'_, C> {
    fn send(&self, message: &[u8]) -> Result<(), Failure> {
        self.inner.send(message)
    }

    fn receive(&self, timeout: Option<Duration>) -> Result<Option<Vec<u8>>, Failure> {
        let received = self.inner.receive(timeout)?;
        Ok(match self.via {
            Some(via) => received.map(|message| stamp(message, via)),
            None => received,
        })
    }

    fn close(&self) {
        self.inner.close();
    }

    fn set_max_message(&self, bytes: usize) {
        self.inner.set_max_message(bytes);
    }

    fn set_max_receive(&self, bytes: usize) {
        self.inner.set_max_receive(bytes);
    }
}

#[cfg(test)]
#[path = "answers/tests.rs"]
mod tests;
