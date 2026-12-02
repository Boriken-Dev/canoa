//! Shared JSON-RPC parameter readers and CLI error mapping for `@control` submodules.

use serde_json::Value;

use super::{BAD_PARAMS, REFUSED};
use crate::cli::Failed;

/// JSON-RPC error code and human message returned by control handlers.
pub(super) type Refusal = (i32, String);

/// Reads required string parameter `key`, refusing if missing or not a string.
pub(super) fn text<'a>(params: &'a Value, key: &str) -> Result<&'a str, Refusal> {
    params
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| (BAD_PARAMS, format!("{key} is missing or not text")))
}

/// Reads required array-of-strings parameter `key`.
pub(super) fn string_list(params: &Value, key: &str) -> Result<Vec<String>, Refusal> {
    match params.get(key) {
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| item.as_str().map(str::to_owned))
            .collect::<Option<_>>()
            .ok_or_else(|| (BAD_PARAMS, format!("{key} is a list of names"))),
        _ => Err((BAD_PARAMS, format!("{key} is a list of names"))),
    }
}

/// Maps a CLI failure into a control refusal, keeping usage errors as `BAD_PARAMS`.
pub(super) fn refusal(failed: &Failed) -> Refusal {
    (
        if failed.status == 2 {
            BAD_PARAMS
        } else {
            REFUSED
        },
        failed.why.clone(),
    )
}

/// Reads the parameters of `method` into the struct `P`, refusing with the member that does not fit (`count is a string where an
/// integer was needed`); an absent or null `params` is an object with no members.
pub(super) fn read<P: coqui_acp_api::guatiao::FromValue>(
    method: &str,
    params: &Value,
) -> Result<P, Refusal> {
    let value = if params.is_null() {
        Value::Object(serde_json::Map::new())
    } else {
        params.clone()
    };
    guatiao_serde::from_serde(value)
        .map_err(|why| why.to_string())
        .and_then(|value| P::from_value(&value).map_err(|why| why.to_string()))
        .map_err(|why| (BAD_PARAMS, format!("the parameters of {method}: {why}")))
}

/// `answer`, a struct of a control method's reply, as the JSON the channel carries.
pub(super) fn reply<R: serde::Serialize>(answer: &R) -> Value {
    serde_json::to_value(answer).unwrap_or(Value::Null)
}
