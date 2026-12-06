//! The tools `canoa-kb` gives an agent: `kb_list`, `kb_read` and `kb_search`, answered by coqui-aos's knowledge session over
//! what this host's indexes hold. They read the knowledge an overlay ships and never change anything.

use std::time::Duration;

use coqui_acp_api::mcp::{ToolCall, ToolContent, ToolInfo, ToolList};
use coqui_aos::KnowledgeSession;
use serde::Serialize;
use serde_json::{Value, json};

use crate::hub::Access;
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
    ToolList::new(
        session
            .tools()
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
    let backend = Backend(access);
    // The arguments are coqui-aos's to read: it names the member of one that does not fit.
    let arguments = call
        .arguments
        .as_ref()
        .and_then(|arguments| serde_json::to_value(arguments).ok())
        .unwrap_or_else(|| json!({}));
    let result = KnowledgeSession::new(&access.overlays, &access.builder.knowledge, &access.caller)
        .search(&backend)
        .call(&coqui_aos::ToolCall::new(call.name.clone(), arguments));
    Answered {
        content: vec![ToolContent::Text {
            text: result.text(),
        }],
        structured_content: result.structured,
        is_error: result.is_error,
    }
}
