//! The tools `canoa-kb` gives an agent: `kb_list`, `kb_read` and `kb_search`, answered by coqui-aos's knowledge session over
//! what this host's indexes hold. They read the knowledge an overlay ships and never change anything.

use std::time::Duration;

use coqui_acp_api::mcp::{ToolCall, ToolContent, ToolInfo, ToolList};
use coqui_aos::KnowledgeSession;
use serde::Serialize;
use serde_json::{Value, json};

use crate::hub::Access;
use crate::providers;
use crate::search::Backend;

/// How long a call waits for an index still being made.
pub(crate) const WAIT: Duration = Duration::from_secs(20);

/// The tools and their input, as `tools/list` answers. Their schemas are coqui-aos's, read as the members MCP names and the rest of
/// what it says of a tool kept as it came.
pub(crate) fn list(access: &Access) -> ToolList {
    let backend = Backend(access);
    let session =
        KnowledgeSession::new(&access.overlays, &access.builder.knowledge, &access.caller)
            .search(&backend);
    let mut tools: Vec<Value> = session.tools();
    if providers::reads(access) {
        tools.push(providers::read_tool());
    }
    ToolList::new(
        tools
            .into_iter()
            .filter_map(|tool| serde_json::from_value::<ToolInfo>(tool).ok())
            .collect(),
    )
}

/// What coqui-aos's tools answer: the text block every client reads, the same result as structured content, and whether it is an
/// error.
#[derive(Serialize)]
pub(crate) struct Answered {
    content: Vec<ToolContent>,
    #[serde(rename = "structuredContent")]
    structured_content: Value,
    #[serde(rename = "isError")]
    is_error: bool,
}

/// Runs the tool `call` names and answers as `tools/call` does: the text, and whether it is an error.
pub(crate) fn call(access: &Access, call: &ToolCall) -> Answered {
    if call.name == providers::READ_TOOL {
        return read_from_provider(access, call);
    }
    let backend = Backend(access);
    // The arguments are coqui-aos's to read: it names the member of one that does not fit.
    let arguments = call
        .arguments
        .as_ref()
        .and_then(|arguments| serde_json::to_value(arguments).ok())
        .unwrap_or_else(|| json!({}));
    let result = KnowledgeSession::new(&access.overlays, &access.builder.knowledge, &access.caller)
        .search(&backend)
        .call(&coqui_aos::ToolCall::new(
            call.name.clone(),
            arguments.clone(),
        ));
    let mut text = result.text();
    let is_error = result.is_error;
    let mut structured = result.structured;
    if call.name == "kb_search" && !is_error {
        providers::augment(access, &arguments, &mut structured);
        // The text is the structured result as JSON, so a result the providers added to is written again.
        text = structured.to_string();
    }
    Answered {
        content: vec![ToolContent::Text { text }],
        structured_content: structured,
        is_error,
    }
}

/// `kb_provider_read`: the document a provider's hit names.
fn read_from_provider(access: &Access, call: &ToolCall) -> Answered {
    let arguments = call
        .arguments
        .as_ref()
        .and_then(|arguments| serde_json::to_value(arguments).ok())
        .unwrap_or_else(|| json!({}));
    let (structured, is_error) = match providers::read(access, &arguments) {
        Ok(document) => (document, false),
        Err(why) => (
            json!({"error": {"class": "unavailable", "message": coqui_aos::inert(&why)}}),
            true,
        ),
    };
    Answered {
        content: vec![ToolContent::Text {
            text: structured.to_string(),
        }],
        structured_content: structured,
        is_error,
    }
}
