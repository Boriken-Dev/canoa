//! A session on an agent that takes no MCP server opens with every server of the host's on, and is given none of them. The
//! agent is the stand-in that says which servers it was given; it takes servers it starts, and under the entry name `Pi` it is
//! one whose vendor says it takes none.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

mod linked;
mod support;

use linked::{Hosted, ask};
use serde_json::{Value, json};

/// An entry of the stand-in that says in `session/new`'s result which servers it was given.
fn entry(name: &str) -> String {
    format!(
        "[host.agents.{name}]\nprogram = {}\nlisten = \"127.0.0.1:0\"\n\n",
        support::quoted(&support::example("profile_agent", false).to_string_lossy())
    )
}

/// What the agent of `entry` says it takes, as the client reads it, and the names of the servers its session was given.
fn session(host: &Hosted, entry: &str) -> (Value, Vec<String>) {
    let link = host.local.open(entry).expect("a link");
    let (initialized, _) = ask(
        &link,
        1,
        "initialize",
        json!({"protocolVersion": 1, "clientCapabilities": {},
            "_meta": {"dev.boriken.canoa/store": true, "dev.boriken.canoa/delegate": true}}),
    )
    .expect("initialize is answered");
    let (opened, _) = ask(
        &link,
        2,
        "session/new",
        json!({"cwd": support::cwd(&host.scratch), "mcpServers": []}),
    )
    .expect("a session opens");
    let mut names: Vec<String> = serde_json::from_value(opened["mcpServers"].clone())
        .expect("the stand-in says which servers it was given");
    names.sort();
    (
        initialized["agentCapabilities"]["mcpCapabilities"].clone(),
        names,
    )
}

#[test]
fn an_agent_whose_vendor_takes_no_server_is_given_none_of_the_hosts_and_another_is_given_them() {
    let host = Hosted::start(&format!("{}{}", entry("Pi"), entry("Other")));
    let (takes, given) = session(&host, "Pi");
    assert_eq!(takes, json!({"http": false, "sse": false, "stdio": false}));
    assert!(given.is_empty(), "{given:?}");
    let (_, given) = session(&host, "Other");
    for server in ["canoa-asks", "canoa-delegate", "canoa-store"] {
        assert!(given.iter().any(|name| name == server), "{given:?}");
    }
    host.stop();
}
