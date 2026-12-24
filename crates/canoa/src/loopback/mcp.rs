//! The envelope of an MCP server of tools that runs on the loopback server: JSON-RPC errors, `initialize` and the tool methods,
//! which every such server answers the same way.

use coqui_acp_api::jsonrpc::{Carried, Request as RpcRequest, Response, RpcError, code};
use coqui_acp_api::mcp::ToolCall;
use serde::Serialize;
use serde_json::{Value, json};

/// The protocol versions the server speaks, newest first.
pub const VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];

/// A JSON-RPC error answer to the request `id`, with `code` and `message`.
// typed-boundary: free-form an MCP server's JSON-RPC messages are the client's own, answered as they came
pub fn error(id: &Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

/// The result of `initialize` for a server of tools called `server`: the newest protocol version both speak, and whether the
/// server says its tool list may change, with the `instructions` an agent may put in front of its model for this server.
// typed-boundary: free-form an MCP server's JSON-RPC messages are the client's own, answered as they came
pub fn initialize_with(
    server: &str,
    params: &Value,
    list_changed: bool,
    instructions: Option<&str>,
) -> Value {
    serde_json::to_value(initialized(server, params, list_changed, instructions))
        .unwrap_or(Value::Null)
}

/// What `initialize` answers.
#[derive(Serialize)]
struct Initialized<'a> {
    #[serde(rename = "protocolVersion")]
    protocol_version: &'a str,
    capabilities: Capabilities,
    #[serde(rename = "serverInfo")]
    server_info: ServerInfo<'a>,
    #[serde(skip_serializing_if = "Option::is_none")]
    instructions: Option<&'a str>,
}

#[derive(Serialize)]
struct Capabilities {
    tools: ToolsCapability,
}

#[derive(Serialize)]
struct ToolsCapability {
    #[serde(rename = "listChanged")]
    list_changed: bool,
}

#[derive(Serialize)]
struct ServerInfo<'a> {
    name: &'a str,
    version: &'a str,
}

// typed-boundary: free-form an MCP server's JSON-RPC messages are the client's own, answered as they came
fn initialized<'a>(
    server: &'a str,
    params: &Value,
    list_changed: bool,
    instructions: Option<&'a str>,
) -> Initialized<'a> {
    let asked = params.get("protocolVersion").and_then(Value::as_str);
    let version = VERSIONS
        .iter()
        .find(|version| Some(**version) == asked)
        .unwrap_or(&VERSIONS[0]);
    Initialized {
        protocol_version: version,
        capabilities: Capabilities {
            tools: ToolsCapability { list_changed },
        },
        server_info: ServerInfo {
            name: server,
            version: env!("CARGO_PKG_VERSION"),
        },
        instructions,
    }
}

/// What a tool server answers a request with.
#[derive(Serialize)]
#[serde(untagged)]
enum Answered<'a, L, R> {
    Initialized(Initialized<'a>),
    Pong {},
    Tools(L),
    Called(R),
}

/// The failure `code` of `request`, or of a message that had none.
// typed-boundary: free-form an MCP server's JSON-RPC messages are the client's own, answered as they came
fn failed(request: Option<&RpcRequest>, code: i64, message: &str) -> Option<Value> {
    let error = RpcError::new(code, message);
    let answer: Response<Answered<'_, (), ()>> = match request {
        Some(request) => Response::failed(request.id.clone(), error),
        None => Response::unaddressed(error),
    };
    serde_json::to_value(answer).ok()
}

/// The answer to one JSON-RPC message of the client's for a server of tools, called `server`: its tools as `list` gives them, a
/// call as `call` makes it (an `Err` is the reason it cannot be made). `None` when the message needs no answer.
///
/// The envelope is [`coqui_acp_api::jsonrpc`]'s and the tools are [`coqui_acp_api::mcp`]'s. A call that names no tool is refused
/// here; one whose arguments do not fit its tool's struct is the tool's to refuse, in words the agent can act on. `list` is
/// a [`coqui_acp_api::mcp::ToolList`] and `call` answers a [`coqui_acp_api::mcp::ToolResult`], or a struct that holds more of what MCP allows a result.
// typed-boundary: free-form an MCP server's JSON-RPC messages are the client's own, answered as they came
pub fn rpc<L: Serialize, R: Serialize>(
    server: &str,
    message: &Value,
    list: impl FnOnce() -> L,
    call: impl FnOnce(&ToolCall) -> Result<R, &'static str>,
) -> Option<Value> {
    if !message.is_object() {
        return failed(
            None,
            code::INVALID_REQUEST,
            "one JSON-RPC request or notification per request",
        );
    }
    let request = match serde_json::from_value::<RpcRequest>(message.clone()) {
        Ok(request) => request,
        // A notification, or an answer to nothing the server asked.
        Err(_) if message.get("id").is_none() || message.get("method").is_none() => return None,
        Err(_) => {
            return failed(
                None,
                code::INVALID_REQUEST,
                "a request is JSON-RPC 2.0 with a text or number id and a text method",
            );
        }
    };
    let params = request
        .params
        .as_ref()
        .and_then(|params| serde_json::to_value(params).ok())
        .unwrap_or(Value::Null);
    let result = match request.method.as_str() {
        "initialize" => Answered::Initialized(initialized(server, &params, false, None)),
        "ping" => Answered::Pong {},
        "tools/list" => Answered::Tools(list()),
        "tools/call" => {
            let Ok(tool) = serde_json::from_value::<ToolCall>(params) else {
                return failed(
                    Some(&request),
                    code::INVALID_PARAMS,
                    "a tool call names its tool",
                );
            };
            match call(&tool) {
                Ok(result) => Answered::Called(result),
                Err(reason) => return failed(Some(&request), code::INTERNAL, reason),
            }
        }
        _ => return failed(Some(&request), code::NO_METHOD, "no such method"),
    };
    serde_json::to_value(Response::<_, Carried>::ok(request.id, result)).ok()
}

#[cfg(test)]
mod tests {
    use coqui_acp_api::mcp::{ToolList, ToolResult};

    use super::*;

    fn asked(message: &Value) -> Option<Value> {
        rpc(
            "srv",
            message,
            || ToolList::new(Vec::new()),
            |call| {
                Ok(ToolResult::text(format!(
                    "{} {:?}",
                    call.name, call.arguments
                )))
            },
        )
    }

    #[test]
    fn a_request_is_answered_in_the_envelope_and_a_notification_is_not() {
        let init = asked(&json!({"jsonrpc": "2.0", "id": "a", "method": "initialize",
            "params": {"protocolVersion": "2025-03-26"}}))
        .expect("answered");
        assert_eq!(init["id"], "a");
        assert_eq!(init["result"]["protocolVersion"], "2025-03-26");
        assert_eq!(init["result"]["serverInfo"]["name"], "srv");
        assert_eq!(
            init["result"]["capabilities"]["tools"]["listChanged"],
            false
        );
        assert!(init["result"].get("instructions").is_none());
        assert_eq!(
            asked(&json!({"jsonrpc": "2.0", "id": 2, "method": "ping"})),
            Some(json!({"jsonrpc": "2.0", "id": 2, "result": {}}))
        );
        assert_eq!(
            asked(&json!({"jsonrpc": "2.0", "id": 3, "method": "tools/list"})),
            Some(json!({"jsonrpc": "2.0", "id": 3, "result": {"tools": []}}))
        );
        assert_eq!(
            asked(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"})),
            None
        );
        assert_eq!(
            asked(&json!({"jsonrpc": "2.0", "id": 4, "result": {}})),
            None
        );
    }

    #[test]
    fn a_call_reaches_the_tool_as_a_tool_call_and_a_bad_message_is_refused() {
        let called = asked(&json!({"jsonrpc": "2.0", "id": 5, "method": "tools/call",
            "params": {"name": "t", "arguments": {"x": 1}}}))
        .expect("answered");
        assert_eq!(called["result"]["isError"], false);
        assert_eq!(called["result"]["content"][0]["type"], "text");
        assert_eq!(
            asked(
                &json!({"jsonrpc": "2.0", "id": 6, "method": "tools/call", "params": {"name": 7}})
            )
            .expect("answered")["error"]["code"],
            -32602
        );
        assert_eq!(
            asked(&json!({"jsonrpc": "2.0", "id": 7, "method": "nope"})).expect("answered")["error"]
                ["code"],
            -32601
        );
        let array = asked(&json!([])).expect("answered");
        assert_eq!(array["error"]["code"], -32600);
        assert_eq!(array["id"], Value::Null);
        let version =
            asked(&json!({"jsonrpc": "1.0", "id": 8, "method": "ping"})).expect("answered");
        assert_eq!(version["error"]["code"], -32600);
    }
}
