//! The turn that carries a person's answer is part of the recorded session. One test in this file, since it sets the environment the
//! stand-in harness reads its session files from.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    unsafe_code,
    reason = "tests name what they use from std, and a test sets the environment its host reads"
)]

mod linked;
mod support;

use std::time::{Duration, Instant};

use canoa::session_service::ToolCall;
use canoa_host::Link;
use linked::{Hosted, ask, next, open_session, send};
use serde_json::{Value, json};
use support::{Scratch, cwd, example, quoted};

/// Reads `link` until the turn under `id` ends, allowing what is asked on the way.
fn until_answered(link: &Link, id: u64) {
    loop {
        let message = next(link).expect("the turn goes on");
        if message["method"] == "session/request_permission" {
            allow(link, &message);
        } else if message["id"] == id {
            return;
        }
    }
}

fn allow(link: &Link, request: &Value) {
    let option = request["params"]["options"]
        .as_array()
        .and_then(|options| options.iter().find(|option| option["kind"] == "allow_once"))
        .expect("an allow option")
        .clone();
    send(
        link,
        &json!({"jsonrpc": "2.0", "id": request["id"],
            "result": {"outcome": {"outcome": "selected", "optionId": option["optionId"]}}}),
    );
}

#[test]
fn the_hosts_turn_with_an_answer_is_in_the_recorded_history() {
    let root = Scratch::new();
    let claude = root.0.join("claude-home");
    std::fs::create_dir_all(&claude).expect("dir");
    std::fs::write(claude.join(".credentials.json"), "{\"fixture\":true}").expect("a login");
    // SAFETY: the only test in this process, set before any thread of the host starts.
    unsafe { std::env::set_var("CLAUDE_CONFIG_DIR", &claude) };
    let program = root
        .0
        .join(format!("claude{}", std::env::consts::EXE_SUFFIX));
    std::fs::copy(example("harness_standin", false), &program).expect("the stand-in is copied");
    let host = Hosted::start(&format!(
        "[host.agents.Claude]\nharness = \"claude\"\nexecutable = {}\nshared = true\nlisten = \"127.0.0.1:0\"\n\
         [host.services.asks]\ntick_ms = 50\ntogether_seconds = 0\n",
        quoted(&program.to_string_lossy()),
    ));
    let dir = cwd(&host.scratch);
    let link = host.local.open("Claude").expect("a link");
    let session = open_session(&link, &dir);
    send(
        &link,
        &json!({"jsonrpc": "2.0", "id": 9, "method": "session/prompt",
            "params": {"sessionId": session, "prompt": [{"type": "text", "text": "write it"}]}}),
    );
    until_answered(&link, 9);

    // The stand-in calls no tool, so the ask is put where the host keeps them, as the tool would.
    let asks =
        canoa_asks::store::Asks::open(&host.scratch.0.join("home").join("asks")).expect("opens");
    let who = canoa_asks::tools::Who {
        session: session.clone(),
        workspace: String::new(),
        agent: Some("Claude".to_owned()),
    };
    let added = canoa_asks::tools::run(
        &asks,
        &canoa_asks::config::Config::default(),
        &who,
        &ToolCall::new("ask_add", "{\"title\":\"Keep it?\"}"),
        1,
    );
    assert!(added.result.is_some());

    let control = host.local.open("@control").expect("the control channel");
    ask(
        &control,
        1,
        "asks/answer",
        json!({"id": "a1", "revision": 1, "text": "keep it"}),
    )
    .expect("answered");

    let end = Instant::now() + Duration::from_secs(60);
    let history = loop {
        // The host's turn may ask for a permission, which the attached client answers.
        if let Ok(Some(bytes)) = link.receive(Some(Duration::from_millis(100))) {
            let message: Value = serde_json::from_slice(&bytes).expect("JSON");
            if message["method"] == "session/request_permission" {
                allow(&link, &message);
            }
        }
        match ask(
            &control,
            2,
            "history/export",
            json!({"entry": "Claude", "session": session}),
        ) {
            Ok((history, _))
                if history["text"]
                    .as_str()
                    .is_some_and(|text| text.contains("keep it"))
                    && history["turns"].is_array() =>
            {
                break history;
            }
            other => assert!(Instant::now() < end, "{other:?}"),
        }
    };
    let text = history["text"].as_str().expect("text");
    assert!(text.contains("This is their word"), "{text}");
    // Which prompts were the host's own is told beside the lines, so what shows them can say so.
    let turns = history["turns"].as_array().expect("turns");
    assert_eq!(turns.len(), 1, "{turns:?}");
    assert_eq!(turns[0]["service"], "asks");
    assert_eq!(turns[0]["refs"], json!(["a1"]));
    let said = turns[0]["text"].as_str().expect("words");
    assert!(said.contains("keep it"), "{said}");
    assert!(!said.contains("write it"), "{said}");
    host.stop();
}
