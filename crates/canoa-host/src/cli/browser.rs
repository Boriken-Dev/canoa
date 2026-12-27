//! `canoa browser-mcp` and the entry `canoa mcp-config --browser` prints for it.

use std::collections::BTreeMap;

use canoa::brand::{CONFIG, PROGRAM};
use serde::Serialize;

use super::commands::layers_in_environment;
use super::{Failed, Front, bridge, home_of};
use crate::browser_mcp::{self, Settings};
use crate::client_tools::SERVER_PREFIX;
use crate::client_tools::program::is_browser;

/// The variable the home is named by, for a client that starts its servers with little of its own environment.
const HOME: &str = "AGENTIC_PEER_HOME";

/// One stdio server of an MCP client's settings.
#[derive(Serialize)]
struct StdioServer {
    #[serde(rename = "type")]
    kind: &'static str,
    command: String,
    args: Vec<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    env: BTreeMap<&'static str, String>,
}

/// The `mcpServers` an MCP client's settings hold.
#[derive(Serialize)]
struct McpServers {
    #[serde(rename = "mcpServers")]
    servers: BTreeMap<String, StdioServer>,
}

fn named(browser: &str) -> Result<(), Failed> {
    if is_browser(browser) {
        return Ok(());
    }
    Err(Failed::usage(
        "--browser is the name the browser's extension gives itself: edge, chrome",
    ))
}

pub(super) fn serve(browser: &str, front: &dyn Front) -> Result<(), Failed> {
    named(browser)?;
    let settings = Settings {
        browser: browser.to_owned(),
        home: home_of(front)?,
        layers: layers_in_environment()?,
        remote: std::env::var_os("SSH_CONNECTION").is_some_and(|value| !value.is_empty()),
    };
    browser_mcp::serve(settings, std::io::stdin().lock(), std::io::stdout()).map_err(Failed::run)
}

/// The entry for `browser` on this computer, or on the computer ssh calls `ssh`.
pub(super) fn mcp_config(
    browser: &str,
    ssh: Option<&str>,
    name: Option<&str>,
    front: &dyn Front,
) -> Result<String, Failed> {
    named(browser)?;
    let name = name.map_or_else(|| format!("{SERVER_PREFIX}{browser}"), str::to_owned);
    let fits = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_');
    if name.is_empty() || name.len() > 64 || !name.chars().all(fits) {
        return Err(Failed::usage(
            "a server's name is ASCII letters, digits, - and _, up to 64",
        ));
    }
    let server = match ssh {
        Some(host) => over_ssh(host, browser)?,
        None => here(browser, front)?,
    };
    let servers = McpServers {
        servers: BTreeMap::from([(name, server)]),
    };
    serde_json::to_string_pretty(&servers).map_err(Failed::run)
}

fn here(browser: &str, front: &dyn Front) -> Result<StdioServer, Failed> {
    let helper = bridge::helper(front)?;
    let text = |path: &std::path::Path| {
        path.to_str()
            .map(str::to_owned)
            .ok_or_else(|| Failed::usage("this program's path or its home is not text"))
    };
    let mut env = BTreeMap::from([(HOME, text(home_of(front)?.dir())?)]);
    if let Some(config) = std::env::var(CONFIG)
        .ok()
        .filter(|config| !config.is_empty())
    {
        env.insert(CONFIG, config);
    }
    Ok(StdioServer {
        kind: "stdio",
        command: text(&helper.program)?,
        args: helper.command(&["browser-mcp", "--browser", browser]),
        env,
    })
}

/// `ssh` with nothing asked and no terminal, so its streams carry the messages alone.
fn over_ssh(host: &str, browser: &str) -> Result<StdioServer, Failed> {
    if host.is_empty()
        || host.starts_with('-')
        || host.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(Failed::usage(
            "--ssh is a computer as ssh takes it: HOST or USER@HOST",
        ));
    }
    let args = [
        "-T",
        "-o",
        "BatchMode=yes",
        "-o",
        "ServerAliveInterval=30",
        host,
        &format!("{PROGRAM} browser-mcp --browser {browser}"),
    ];
    Ok(StdioServer {
        kind: "stdio",
        command: "ssh".to_owned(),
        args: args.map(str::to_owned).to_vec(),
        env: BTreeMap::new(),
    })
}
