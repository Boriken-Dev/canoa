//! The asks service as an extra server of the store's link, through the extension's own library: who is given the tools, the folder a
//! session was opened with reaching the service as its workspace, and what a session of another folder sees.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

use std::path::PathBuf;

use super::tests::{answer, bridge, call, http_capabilities, mode_list, opened, said, servers};
use super::*;
use crate::services::standin::kept_over;

const ASKS: &str = "canoa-asks";

fn home(name: &str) -> PathBuf {
    let dir = crate::test_isolation::temp_dir()
        .join(format!("canoa-host-asks-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn hub_over(services: &crate::services::Services) -> Arc<Hub> {
    let hub = Hub::new(true, bridge());
    for extra in services.extras() {
        hub.serve_extra(extra);
    }
    hub
}

/// A `session/new` request that names the folder the session works in.
fn session_in(id: u64, cwd: &str) -> Vec<u8> {
    serde_json::to_vec(&json!({"jsonrpc": "2.0", "id": id, "method": "session/new",
        "params": {"cwd": cwd, "mcpServers": []}}))
    .expect("json")
}

/// The address and bearer of the asks server a session of `cwd` is given, named `session` by its agent.
fn session(hub: &Arc<Hub>, session: &str, cwd: &str) -> (Arc<Link>, String, String) {
    let link = hub
        .for_connection_of(Some(&[Grant::Services].into()), false)
        .expect("a link");
    opened(&link, false, &http_capabilities());
    let request = link.client_said(session_in(2, cwd));
    let server = servers(&request)
        .into_iter()
        .find(|server| server["name"] == ASKS)
        .expect("the asks server is given");
    let token = server["headers"][0]["value"]
        .as_str()
        .and_then(|value| value.strip_prefix("Bearer "))
        .expect("a bearer")
        .to_owned();
    let url = server["url"].as_str().expect("a url").to_owned();
    link.agent_said(&answer(
        2,
        &json!({"sessionId": session, "modes": mode_list()}),
    ));
    (link, url, token)
}

fn text_of(result: &Value) -> Value {
    let text = result["content"][0]["text"].as_str().expect("text");
    serde_json::from_str(text).unwrap_or_else(|why| panic!("{why}: {text}"))
}

#[test]
fn every_session_with_the_services_grant_is_given_the_tools_unless_the_table_turns_them_off() {
    let dir = home("given");
    let services = kept_over(dir.clone(), "", &[]);
    let hub = hub_over(&services);
    // No grant, no server.
    assert!(hub.for_connection(Some(&BTreeSet::new())).is_none());
    // A session that is not the assistant's is given it with the table left out.
    let link = hub
        .for_connection_of(Some(&[Grant::Services].into()), false)
        .expect("a link");
    opened(&link, false, &http_capabilities());
    let request = link.client_said(session_in(2, "/work"));
    assert!(
        servers(&request)
            .iter()
            .any(|server| server["name"] == ASKS)
    );
    let off = kept_over(home("off"), "[host.services.asks]\ntools = false\n", &[]);
    let hub = hub_over(&off);
    assert!(
        hub.for_connection_of(Some(&[Grant::Services].into()), false)
            .is_none_or(|link| {
                opened(&link, false, &http_capabilities());
                servers(&link.client_said(session_in(2, "/work")))
                    .iter()
                    .all(|server| server["name"] != ASKS)
            })
    );
}

#[test]
fn a_canoa_run_session_gets_asks_and_no_other_service_or_store() {
    let dir = home("in-run");
    let services = kept_over(dir.clone(), "[host.services.memory]\ntools = true\n", &[]);
    let hub = hub_over(&services);
    // A regular delegated subagent (grants = None, in_run = false) gets no store or service tools.
    assert!(hub.for_agent(None, false, Some("agent"), false).is_none());
    // A `canoa run` session (grants = None, in_run = true) gets `canoa-asks` alone.
    let link = hub
        .for_agent(None, false, Some("agent"), true)
        .expect("a run gets canoa-asks");
    opened(&link, false, &http_capabilities());
    let offered: Vec<String> = servers(&link.client_said(session_in(2, "/work")))
        .into_iter()
        .filter_map(|server| server["name"].as_str().map(str::to_owned))
        .collect();
    assert_eq!(offered, vec![ASKS.to_owned()], "only canoa-asks in runs");
}

#[test]
fn the_folder_a_session_was_opened_with_is_its_workspace_and_another_folder_sees_nothing() {
    let dir = home("workspace");
    let work = dir.join("repo");
    let other = dir.join("repo-feature");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::create_dir_all(&other).unwrap();
    let services = kept_over(dir.clone(), "", &[]);
    let hub = hub_over(&services);
    let (_one, url_one, token_one) = session(&hub, "s1", &work.to_string_lossy());
    let added = call(
        &url_one,
        &token_one,
        "ask_add",
        &json!({"title": "Which database?", "meanwhile": "SQLite"}),
    );
    let ask = text_of(&added);
    assert_eq!(ask["ask"]["id"], "a1", "{added}");
    // The person's list shows the workspace the host gave the service: the folder as the service spells it.
    let listed = services
        .control("asks/list", &json!({}))
        .expect("the person lists");
    assert_eq!(
        listed["asks"][0]["workspace"],
        canoa_asks::workspace::key(&work.to_string_lossy())
    );
    assert_eq!(listed["asks"][0]["session"], "s1");

    // A second conversation of the same folder takes it over; a worktree of the same repository sees nothing.
    let (_two, url_two, token_two) = session(&hub, "s2", &work.to_string_lossy());
    let same = text_of(&call(
        &url_two,
        &token_two,
        "ask_list",
        &json!({"scope": "workspace"}),
    ));
    assert_eq!(same["total"], 1);
    let (_three, url_three, token_three) = session(&hub, "s3", &other.to_string_lossy());
    let apart = text_of(&call(
        &url_three,
        &token_three,
        "ask_list",
        &json!({"scope": "workspace", "state": "all"}),
    ));
    assert_eq!(apart["total"], 0);
    let read = text_of(&call(
        &url_three,
        &token_three,
        "ask_read",
        &json!({"id": "a1"}),
    ));
    assert_eq!(read["error"], "not_found");

    // The person's answer comes with the next result of the session it belongs to, through the same link, and no other's.
    let answered = services
        .control(
            "asks/answer",
            &json!({"id": "a1", "revision": 1, "text": "yes"}),
        )
        .expect("answered");
    assert_eq!(answered["ask"]["state"], "answered");
    assert!(
        text_of(&call(&url_three, &token_three, "ask_list", &json!({})))["from_the_person"]
            .is_null()
    );
    let given = text_of(&call(&url_one, &token_one, "ask_list", &json!({})));
    assert_eq!(given["from_the_person"][0]["text"], "yes");
    assert!(said(&call(&url_one, &token_one, "ask_list", &json!({})))["from_the_person"].is_null());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn two_agents_returning_the_same_session_id_in_different_folders_do_not_cross_boundaries() {
    let dir = home("same-session-id");
    let work_a = dir.join("repo_a");
    let work_b = dir.join("repo_b");
    std::fs::create_dir_all(&work_a).unwrap();
    std::fs::create_dir_all(&work_b).unwrap();
    let services = kept_over(dir.clone(), "", &[]);
    let hub = hub_over(&services);

    let open_for = |agent: &str, cwd: &std::path::Path| {
        let link = hub
            .for_agent(Some(&[Grant::Services].into()), false, Some(agent), false)
            .expect("a link");
        opened(&link, false, &http_capabilities());
        let request = link.client_said(session_in(2, &cwd.to_string_lossy()));
        let server = servers(&request)
            .into_iter()
            .find(|server| server["name"] == ASKS)
            .expect("the asks server");
        let token = server["headers"][0]["value"]
            .as_str()
            .and_then(|value| value.strip_prefix("Bearer "))
            .expect("a bearer")
            .to_owned();
        let url = server["url"].as_str().expect("a url").to_owned();
        link.agent_said(&answer(
            2,
            &json!({"sessionId": "s1", "modes": mode_list()}),
        ));
        (link, url, token)
    };

    let (_link_a, url_a, token_a) = open_for("claude", &work_a);
    let (_link_b, url_b, token_b) = open_for("codex", &work_b);

    let added = text_of(&call(
        &url_a,
        &token_a,
        "ask_add",
        &json!({"title": "Claude only", "meanwhile": "Going on"}),
    ));
    let id = added["ask"]["id"].as_str().expect("id").to_owned();

    // Codex with the same sessionId in another folder sees nothing and cannot read Claude's ask.
    let list_b = text_of(&call(&url_b, &token_b, "ask_list", &json!({})));
    assert_eq!(list_b["total"], 0, "{list_b}");
    let read_b = text_of(&call(&url_b, &token_b, "ask_read", &json!({"id": id})));
    assert_eq!(read_b["error"], "not_found", "{read_b}");

    // Answering Claude's ask is delivered to Claude, never stolen by Codex.
    services
        .control(
            "asks/answer",
            &json!({"id": id, "revision": 1, "text": "Only for Claude"}),
        )
        .expect("answered");
    let poll_b = text_of(&call(&url_b, &token_b, "ask_list", &json!({})));
    assert!(poll_b["from_the_person"].is_null(), "{poll_b}");
    let poll_a = text_of(&call(&url_a, &token_a, "ask_list", &json!({})));
    assert_eq!(poll_a["from_the_person"][0]["text"], "Only for Claude");

    let _ = std::fs::remove_dir_all(&dir);
}
