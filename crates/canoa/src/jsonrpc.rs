//! The JSON-RPC 2.0 envelope as structs: a request, a notification and a response, whose `params` and `result` are whatever struct
//! the method takes and answers, so no code writes `"jsonrpc": "2.0"` or reads `message["method"]` by hand.

use alloc::string::String;

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// The parameters or result of a message whose body is not known: any JSON value.
pub type Any = serde_json::Value;

/// The `"jsonrpc": "2.0"` member: written as that text and refused when read as anything else.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Version;

impl Serialize for Version {
    fn serialize<S: Serializer>(&self, out: S) -> Result<S::Ok, S::Error> {
        out.serialize_str("2.0")
    }
}

impl<'de> Deserialize<'de> for Version {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let text = String::deserialize(from)?;
        if text == "2.0" {
            Ok(Self)
        } else {
            Err(D::Error::custom(alloc::format!(
                "jsonrpc is {text:?} where \"2.0\" was needed"
            )))
        }
    }
}

/// What a request is told apart from the others by: a number or a text.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Hash)]
#[serde(untagged)]
pub enum Id {
    /// A number.
    Number(i64),
    /// A text.
    Text(String),
}

impl From<i64> for Id {
    fn from(id: i64) -> Self {
        Self::Number(id)
    }
}

impl From<&str> for Id {
    fn from(id: &str) -> Self {
        Self::Text(id.into())
    }
}

/// A call that expects an answer.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Request<P = Any> {
    /// Always `2.0`.
    pub jsonrpc: Version,
    /// What the answer will carry back.
    pub id: Id,
    /// The method called.
    pub method: String,
    /// Its parameters, when it takes any.
    #[serde(default = "no_params", skip_serializing_if = "Option::is_none")]
    pub params: Option<P>,
}

/// A message that expects no answer.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Notification<P = Any> {
    /// Always `2.0`.
    pub jsonrpc: Version,
    /// The method named.
    pub method: String,
    /// Its parameters, when it takes any.
    #[serde(default = "no_params", skip_serializing_if = "Option::is_none")]
    pub params: Option<P>,
}

const fn no_params<P>() -> Option<P> {
    None
}

impl<P> Request<P> {
    /// A call of `method` that `id` will be answered under, with `params`.
    #[must_use]
    pub fn new(id: impl Into<Id>, method: impl Into<String>, params: P) -> Self {
        Self {
            jsonrpc: Version,
            id: id.into(),
            method: method.into(),
            params: Some(params),
        }
    }
}

impl<P> Notification<P> {
    /// A notice of `method` with `params`.
    #[must_use]
    pub fn new(method: impl Into<String>, params: P) -> Self {
        Self {
            jsonrpc: Version,
            method: method.into(),
            params: Some(params),
        }
    }
}

/// Why a call failed.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Error<D = Any> {
    /// What kind of failure, one of the codes of [`code`] or the server's own.
    pub code: i64,
    /// In a few words.
    pub message: String,
    /// More about it, when there is.
    #[serde(default = "no_params", skip_serializing_if = "Option::is_none")]
    pub data: Option<D>,
}

impl<D> Error<D> {
    /// A failure `code` said as `message`.
    #[must_use]
    pub fn new(code: i64, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            data: None,
        }
    }
}

/// The codes the specification reserves.
pub mod code {
    /// The text is not JSON.
    pub const PARSE: i64 = -32700;
    /// The JSON is not a request.
    pub const INVALID_REQUEST: i64 = -32600;
    /// The method is not there.
    pub const NO_METHOD: i64 = -32601;
    /// The parameters are not what the method takes.
    pub const INVALID_PARAMS: i64 = -32602;
    /// The method failed.
    pub const INTERNAL: i64 = -32603;
}

/// The answer to a [`Request`]: a result, or an error.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Response<R = Any, D = Any> {
    /// Always `2.0`.
    pub jsonrpc: Version,
    /// The id of the request answered.
    pub id: Id,
    /// What the method answered.
    #[serde(default = "no_params", skip_serializing_if = "Option::is_none")]
    pub result: Option<R>,
    /// Why it did not.
    #[serde(default = "no_params", skip_serializing_if = "Option::is_none")]
    pub error: Option<Error<D>>,
}

impl<R, D> Response<R, D> {
    /// The answer `result` to the request `id`.
    #[must_use]
    pub fn ok(id: impl Into<Id>, result: R) -> Self {
        Self {
            jsonrpc: Version,
            id: id.into(),
            result: Some(result),
            error: None,
        }
    }

    /// The failure `error` of the request `id`.
    #[must_use]
    pub fn failed(id: impl Into<Id>, error: Error<D>) -> Self {
        Self {
            jsonrpc: Version,
            id: id.into(),
            result: None,
            error: Some(error),
        }
    }

    /// The result, or the error the answer carries.
    ///
    /// # Errors
    ///
    /// The answer's error; an answer with neither is an internal error.
    pub fn into_result(self) -> Result<R, Error<D>> {
        match (self.result, self.error) {
            (_, Some(error)) => Err(error),
            (Some(result), None) => Ok(result),
            (None, None) => Err(Error::new(code::INTERNAL, "the answer has no result")),
        }
    }
}

/// One block of what an MCP tool answered.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum ToolContent {
    /// Text.
    Text {
        /// The text.
        text: String,
    },
}

/// What an MCP `tools/call` answers: the blocks of its content, and whether the call failed.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ToolResult {
    /// What the tool said.
    pub content: alloc::vec::Vec<ToolContent>,
    /// Whether the call failed; a failed call still answers, in words the agent can act on.
    #[serde(rename = "isError", default)]
    pub is_error: bool,
}

impl ToolResult {
    /// An answer of one block of `text`; `is_error` marks a call that failed.
    #[must_use]
    pub fn text(text: impl Into<String>, is_error: bool) -> Self {
        Self {
            content: alloc::vec![ToolContent::Text { text: text.into() }],
            is_error,
        }
    }

    /// The answer as the JSON text a `tools/call` carries.
    #[must_use]
    pub fn to_text(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[derive(Serialize, Deserialize, Debug, PartialEq)]
    struct Add {
        a: u32,
        b: u32,
    }

    #[test]
    fn a_request_is_the_envelope_the_specification_writes() {
        let call = Request::new(7, "add", Add { a: 1, b: 2 });
        assert_eq!(
            serde_json::to_value(&call).unwrap(),
            json!({"jsonrpc": "2.0", "id": 7, "method": "add", "params": {"a": 1, "b": 2}})
        );
        let back: Request<Add> =
            serde_json::from_str(&serde_json::to_string(&call).unwrap()).unwrap();
        assert_eq!(back, call);
    }

    #[test]
    fn a_notification_has_no_id_and_a_text_id_is_kept() {
        let notice = Notification::new("tick", json!({}));
        let text = serde_json::to_string(&notice).unwrap();
        assert!(!text.contains("\"id\""), "{text}");
        let call: Request =
            serde_json::from_str(r#"{"jsonrpc":"2.0","id":"abc","method":"m"}"#).unwrap();
        assert_eq!(call.id, Id::from("abc"));
        assert_eq!(call.params, None);
    }

    #[test]
    fn a_tool_result_is_the_shape_tools_call_answers() {
        let ok = ToolResult::text("hi", false);
        assert_eq!(
            serde_json::to_value(&ok).unwrap(),
            json!({"content": [{"type": "text", "text": "hi"}], "isError": false})
        );
        let back: ToolResult = serde_json::from_str(&ok.to_text()).unwrap();
        assert_eq!(back, ok);
        assert!(ToolResult::text("no", true).is_error);
    }

    #[test]
    fn another_version_is_refused() {
        let why = serde_json::from_str::<Request>(r#"{"jsonrpc":"1.0","id":1,"method":"m"}"#)
            .unwrap_err()
            .to_string();
        assert!(why.contains("jsonrpc"), "{why}");
    }

    #[test]
    fn a_response_is_a_result_or_an_error() {
        let ok: Response<u32> = Response::ok(1, 3);
        assert_eq!(
            serde_json::to_value(&ok).unwrap(),
            json!({"jsonrpc": "2.0", "id": 1, "result": 3})
        );
        assert_eq!(ok.into_result().unwrap(), 3);
        let failed: Response<u32> = serde_json::from_str(
            r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32601,"message":"no"}}"#,
        )
        .unwrap();
        assert_eq!(failed.into_result().unwrap_err().code, code::NO_METHOD);
    }
}
