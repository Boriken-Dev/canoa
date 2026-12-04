//! How Pi's own tools are turned to an environment: an extension loaded with `-e` after the permission gate.
//!
//! The extension puts each tool call, once the gate has allowed it, to the host's forwarder. `bash` is answered with the command
//! that carries the work to the environment, which the extension writes into the call's input in place; `read`, `write`, `edit`,
//! `grep`, `find` and `ls` search this computer and are refused, with the way to the environment's tools; every other tool is
//! refused too. The extension runs no file tool, and any failure to ask or to understand the answer refuses the call.
//!
//! The extension is delivered as a folder the session request names (`_meta.pi.folder`), which the provider takes when its
//! `allow_client_plugins` setting is on. Pi reports no permission mode, so the host judges every call as in its default mode.

use alloc::string::ToString;
use alloc::vec::Vec;

use coqui_acp_env::hook::{
    DeliveredFile, HookKind, HookTool, HookVendor, HooksDelivery, HooksRequest, PLUGIN_PATH,
    ShellFamily, ToolHook,
};
use serde_json::json;

/// The extension's source, `__TOOL__`, `__START__` and `__SECONDS__` in place of its forwarder's two commands and time limit.
pub const EXTENSION: &str = include_str!("../hook/extension.ts");

/// The key of a session request's `_meta` that holds the folder, and the file of it Pi loads.
const META_KEY: &str = "pi";
const FILE: &str = "extension.ts";

/// Pi's tools that act on files and are refused, by Pi's names.
pub const FILE_TOOLS: [&str; 6] = ["read", "write", "edit", "grep", "find", "ls"];

/// Pi's hook, described for the take-over.
#[derive(Debug, Default, Clone, Copy)]
pub struct PiHooks;

impl PiHooks {
    /// What the extension sends and reads: `{tool_name, tool_input}` in; `{"decision": "rewrite", "input": {...}}` or
    /// `{"decision": "deny", "reason": ...}` out, or nothing for a tool that passes.
    #[must_use]
    pub fn hook() -> ToolHook {
        let mut tools = vec![HookTool::shell("bash", "command", ShellFamily::Bash)];
        tools.extend(FILE_TOOLS.map(HookTool::files));
        ToolHook::new(
            tools,
            ("/tool_name", "/tool_input"),
            (
                json!({"decision": "deny", "reason": ""}).to_string(),
                "/reason",
            ),
            (
                json!({"decision": "rewrite", "input": {}}).to_string(),
                "/input",
            ),
        )
    }

    /// The extension for `request`'s two commands, as a folder to load: `None` when it lacks either.
    #[must_use]
    pub fn delivery(request: &HooksRequest) -> Option<HooksDelivery> {
        let command = |kind| {
            request
                .commands
                .iter()
                .find(|each| each.kind == kind)
                .map(|each| json!(each.command).to_string())
        };
        let source = EXTENSION
            .replace("__TOOL__", &command(HookKind::PreTool)?)
            .replace("__START__", &command(HookKind::Start)?)
            .replace("__SECONDS__", &request.timeout_seconds.to_string());
        Some(HooksDelivery::new(
            Vec::<DeliveredFile>::from([DeliveredFile::new(FILE, source)]),
            "",
            json!({META_KEY: {"folder": PLUGIN_PATH}}),
        ))
    }
}

impl HookVendor for PiHooks {
    fn tool_hook(&self) -> ToolHook {
        Self::hook()
    }

    fn hooks_delivery(&self, request: &HooksRequest) -> Option<HooksDelivery> {
        Self::delivery(request)
    }
}
