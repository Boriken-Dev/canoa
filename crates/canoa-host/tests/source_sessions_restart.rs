//! A session of one of the host's own sources (what the app runs) keeps its conversation log in the host's home, so that after
//! the host restarts the app loads the session again and the conversation goes on from the log; `[host.sessions] keep = false`
//! serves it as before.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

mod linked;
mod support;

use canoa_host::Link;
use linked::{Hosted, ask, open_session};
use serde_json::{Value, json};
use support::{cwd, example, quoted};

/// A source of the host's own whose agent answers `session/load`, replaying a line of history of its own.
fn source(extra: &str) -> String {
    format!(
        "[agents.Mine]\nprogram = {}\nargs = [\"--reopens\"]\n{extra}\n",
        quoted(&example("stdio_agent", false).to_string_lossy())
    )
}

fn prompt(link: &Link, id: u64, session: &str, text: &str) -> Vec<Value> {
    let (answer, updates) = ask(
        link,
        id,
        "session/prompt",
        json!({"sessionId": session, "prompt": [{"type": "text", "text": text}]}),
    )
    .expect("the turn is answered");
    assert_eq!(answer["stopReason"], "end_turn");
    updates
}

/// The texts of the updates of `kind` among `messages`, in order.
fn texts(messages: &[Value], kind: &str) -> Vec<String> {
    messages
        .iter()
        .filter(|message| message["method"] == "session/update")
        .filter(|message| message["params"]["update"]["sessionUpdate"] == kind)
        .filter_map(|message| message["params"]["update"]["content"]["text"].as_str())
        .map(str::to_owned)
        .collect()
}

/// A conversation of two turns on a host that is then stopped and started again on the same home; returns what a new link is
/// replayed by `session/load` of the session, and the host it is on.
fn restarted_conversation(extra: &str) -> (Hosted, Link, Vec<Value>, String, String) {
    let config = source(extra);
    let host = Hosted::start_with(&config, &["--local-sources"]);
    let link = host.local.open("Mine").expect("a link");
    let dir = cwd(&host.scratch);
    let session = open_session(&link, &dir);
    prompt(&link, 3, &session, "one");
    prompt(&link, 4, &session, "two");
    drop(link);
    host.stop();
    let Hosted { scratch, ended, .. } = host;
    assert!(ended.join().expect("no panic").is_ok(), "the host stops");

    let host = Hosted::start_in(scratch, &config, &["--local-sources"]);
    let link = host.local.open("Mine").expect("a link after the restart");
    ask(
        &link,
        1,
        "initialize",
        json!({"protocolVersion": 1, "clientCapabilities": {}}),
    )
    .expect("initialize is answered");
    let (_, replayed) = ask(
        &link,
        2,
        "session/load",
        json!({"sessionId": session, "cwd": dir, "mcpServers": []}),
    )
    .expect("the session loads again");
    (host, link, replayed, session, dir)
}

#[test]
fn a_conversation_of_a_source_resumes_from_its_log_after_the_host_restarts() {
    let (host, link, replayed, session, _) = restarted_conversation("");
    assert_eq!(texts(&replayed, "user_message_chunk"), ["one", "two"]);
    assert_eq!(
        texts(&replayed, "agent_message_chunk"),
        ["echo: one", "echo: two"],
        "the log, not the agent's own history, is what is replayed"
    );
    // And it goes on: the agent that loaded the session answers the next turn.
    let said = prompt(&link, 3, &session, "three");
    assert_eq!(texts(&said, "agent_message_chunk"), ["echo: three"]);
    drop(link);
    host.stop();
}

#[test]
fn a_source_whose_sessions_are_not_kept_is_replayed_the_agents_own_history() {
    let (host, link, replayed, _, _) = restarted_conversation("[host.sessions]\nkeep = false");
    assert!(
        texts(&replayed, "user_message_chunk").is_empty(),
        "nothing was kept: {replayed:?}"
    );
    assert!(
        texts(&replayed, "agent_message_chunk")
            .iter()
            .all(|text| text.starts_with("history")),
        "{replayed:?}"
    );
    drop(link);
    host.stop();
}
