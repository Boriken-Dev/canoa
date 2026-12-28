//! `canoa mcp-asks`: a stdio MCP server with the exact same tools as the `canoa-asks` session service (`ask_add`, `ask_list`,
//! `ask_read`, `ask_update`, `ask_withdraw`), for Claude Code, Codex, Antigravity or any MCP client started outside Canoa.
//!
//! Uses `canoa_asks::tools` directly over `<home>/asks/asks.sqlite3` (one implementation, not a second), with or without a host:
//! a running host looks at the store on a timer and tells its windows and the person. The workspace and session are settled once,
//! at the start (`asks::resolve_who`), never from tool arguments. Because Canoa cannot start a turn in a program it does not run,
//! answers arrive with the next tool call or through `canoa asks waiting` in a prompt or stop hook.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "stdio, threads and paths are std's"
)]

use std::io::{BufRead, Read as _, Write as _};
use std::path::PathBuf;
use std::sync::Mutex;

use canoa::session_service::ToolCall as ServiceToolCall;
use canoa_asks::config::Config as AsksConfig;
use canoa_asks::store::Asks;
use canoa_asks::tools::{self, Who};
use clap::Args;
use coqui_acp_api::jsonrpc::{Carried, Message, Request, Response, RpcError, RpcId, code};
use coqui_acp_api::mcp::{ToolCall, ToolInfo, ToolList, ToolResult};
use serde::{Deserialize, Serialize};

use super::asks::{asks_config, now_ms, open_asks, resolve_who};
use super::mcp_tasks::params_of;
use super::{Failed, Front, home_of};

/// The longest line of input taken, in bytes; a longer one is refused and skipped.
const MAX_LINE: usize = 8 << 20;

/// `canoa mcp-asks`.
#[derive(Debug, Args)]
pub(super) struct McpAsksArgs {
    /// canoa.cfg, as `serve` reads it (used for `[host.services.asks]` limits).
    #[arg(long, env = canoa::brand::CONFIG)]
    pub(super) config: Option<String>,
    /// Workspace folder the asks belong to (defaults to CLAUDE_PROJECT_DIR, else the current directory).
    #[arg(long)]
    pub(super) cwd: Option<PathBuf>,
    /// Session id the asks belong to (defaults to CANOA_ASKS_SESSION, else one made from the workspace).
    #[arg(long)]
    pub(super) session: Option<String>,
}

#[derive(Deserialize, Default)]
struct Initialize {
    #[serde(rename = "protocolVersion")]
    protocol_version: Option<String>,
}

#[derive(Serialize)]
struct Initialized<'a> {
    #[serde(rename = "protocolVersion")]
    protocol_version: &'a str,
    capabilities: Capabilities,
    #[serde(rename = "serverInfo")]
    server_info: ServerInfo<'a>,
    instructions: &'a str,
}

#[derive(Serialize)]
struct Capabilities {
    tools: ListChanged,
}

#[derive(Serialize)]
struct ListChanged {
    #[serde(rename = "listChanged")]
    list_changed: bool,
}

#[derive(Serialize)]
struct ServerInfo<'a> {
    name: &'a str,
    version: &'a str,
}

#[derive(Serialize)]
struct Empty {}

struct Server {
    asks: std::sync::Arc<Asks>,
    config: AsksConfig,
    who: Who,
    name: &'static str,
    out: Mutex<std::io::Stdout>,
}

/// `canoa mcp-asks`: answers MCP messages, one a line, until standard input closes.
pub(super) fn mcp_asks(args: &McpAsksArgs, front: &dyn Front) -> Result<(), Failed> {
    let home = home_of(front)?;
    let config = asks_config(args.config.as_deref(), front)?;
    let who = resolve_who(args.cwd.as_deref(), args.session.as_deref())?;
    let asks = open_asks(&home)?;
    let server = Server {
        asks,
        config,
        who,
        name: canoa_asks::SERVER_NAME,
        out: Mutex::new(std::io::stdout()),
    };
    let mut input = std::io::stdin().lock();
    let mut line = Vec::new();
    loop {
        line.clear();
        let read = (&mut input)
            .take(
                u64::try_from(MAX_LINE)
                    .unwrap_or(u64::MAX)
                    .saturating_add(1),
            )
            .read_until(b'\n', &mut line)
            .map_err(Failed::run)?;
        if read == 0 {
            break;
        }
        if line.len() > MAX_LINE && line.last() != Some(&b'\n') {
            server.unaddressed(code::INVALID_REQUEST, "a message is at most 8 MiB");
            skip_line(&mut input).map_err(Failed::run)?;
            continue;
        }
        server.handle(&line);
    }
    Ok(())
}

impl Server {
    fn write_message<T: Serialize>(&self, message: &T) -> bool {
        let Ok(mut line) = serde_json::to_string(message) else {
            return false;
        };
        line.push('\n');
        let mut out = self
            .out
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        out.write_all(line.as_bytes()).is_ok() && out.flush().is_ok()
    }

    fn answer<R: Serialize>(&self, id: RpcId, result: &R) -> bool {
        self.write_message(&Response::<&R, Carried>::ok(id, result))
    }

    fn fail(&self, id: RpcId, code: i64, message: &str) {
        let _ = self.write_message(&Response::<Empty, Carried>::failed(
            id,
            RpcError::new(code, message),
        ));
    }

    fn unaddressed(&self, code: i64, message: &str) {
        let _ = self.write_message(&Response::<Empty, Carried>::unaddressed(RpcError::new(
            code, message,
        )));
    }

    fn handle(&self, line: &[u8]) {
        if line.iter().all(u8::is_ascii_whitespace) {
            return;
        }
        match serde_json::from_slice::<Message>(line) {
            Ok(Message::Request(request)) => self.request(request),
            Ok(Message::Notification(_) | Message::Response(_)) => {}
            Err(_) => self.unaddressed(
                code::INVALID_REQUEST,
                "one JSON-RPC 2.0 request or notification a line",
            ),
        }
    }

    fn request(&self, request: Request) {
        let id = request.id.clone();
        match request.method.as_str() {
            "initialize" => {
                let asked = params_of::<Initialize>(request.params.as_ref()).unwrap_or_default();
                let version = canoa::loopback::VERSIONS
                    .iter()
                    .find(|version| asked.protocol_version.as_deref() == Some(**version))
                    .unwrap_or(&canoa::loopback::VERSIONS[0]);
                let instructions = instructions();
                let _ = self.answer(
                    id,
                    &Initialized {
                        protocol_version: version,
                        capabilities: Capabilities {
                            tools: ListChanged {
                                list_changed: false,
                            },
                        },
                        server_info: ServerInfo {
                            name: self.name,
                            version: env!("CARGO_PKG_VERSION"),
                        },
                        instructions: &instructions,
                    },
                );
            }
            "ping" => {
                let _ = self.answer(id, &Empty {});
            }
            "tools/list" => {
                let _ = self.answer(id, &tool_list());
            }
            "tools/call" => self.call_tool(id, request.params.as_ref()),
            _ => self.fail(
                id,
                -32601,
                &format!("{} has no method {}", self.name, request.method),
            ),
        }
    }

    fn call_tool(&self, id: RpcId, params: Option<&Carried>) {
        let Ok(call) = params_of::<ToolCall>(params) else {
            return self.fail(
                id,
                code::INVALID_PARAMS,
                "tools/call expects {name, arguments?}",
            );
        };
        let arguments = call.arguments.as_ref().map_or_else(
            || "{}".to_owned(),
            |arguments| serde_json::to_string(arguments).unwrap_or_else(|_| "{}".to_owned()),
        );
        let service_call = ServiceToolCall::new(call.name, arguments)
            .in_session(Some(self.who.session.clone()), Vec::new())
            .in_folder(Some(self.who.workspace.clone()))
            .in_agent(self.who.agent.clone());
        let done = tools::run(&self.asks, &self.config, &self.who, &service_call, now_ms());
        let result = done
            .result
            .unwrap_or_else(|| ToolResult::refused("the service gave no answer"));
        let written = self.answer(id, &result);
        if let Some(receipt) = &done.receipt {
            tools::written_to_agent(&self.asks, receipt, written, now_ms());
        }
    }
}

fn tool_list() -> ToolList {
    let tools = tools::infos()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|tool| {
            let schema = serde_json::from_str::<Carried>(&tool.input_schema)
                .or_else(|_| serde_json::from_str::<Carried>(r#"{"type":"object"}"#))
                .ok()?;
            Some(ToolInfo::new(tool.name, tool.description, schema))
        })
        .collect();
    ToolList::new(tools)
}

fn instructions() -> String {
    let program = canoa::brand::PROGRAM;
    format!(
        "Leave questions, to-dos or reviews for the person while you keep working (`ask_add`, `ask_list`, `ask_read`, \
         `ask_update`, `ask_withdraw`). `ask_add` returns at once: write what you assume in `meanwhile` and go on. Because \
         {} cannot start a turn in a program it does not run, the person's answers arrive with the result of your next call to \
         any of these tools (under `from_the_person`), or through `{program} asks waiting` in your program's prompt hook.",
        canoa::brand::NAME
    )
}

fn skip_line(input: &mut impl BufRead) -> std::io::Result<()> {
    let mut discard = Vec::new();
    loop {
        discard.clear();
        let read = input.read_until(b'\n', &mut discard)?;
        if read == 0 || discard.last() == Some(&b'\n') {
            return Ok(());
        }
    }
}
