//! `--ends-with WORD` and the role's `ends_with`: a run is finished when its last message ends with the word. One that
//! does not is asked once to go on, and then has stopped half way.

use serde_json::Value;

use super::used_up::{both, finished};
use super::{Place, said};

fn row(place: &Place, id: &str) -> Value {
    let output = place.run(&["task", id, "--json"]);
    serde_json::from_slice(&output.stdout).unwrap_or_else(|_| panic!("{}", said(&output)))
}

/// A run of `brief` that must end with `word`, ended: its id and what waiting for it gave.
fn run(place: &Place, brief: &str, word: &str) -> (String, std::process::Output) {
    let id = place.detached(brief, &["--role", "r", "--ends-with", word]);
    let output = finished(place, &id);
    (id, output)
}

fn replies(row: &Value) -> usize {
    row["replies"].as_array().map_or(1, Vec::len)
}

#[test]
fn a_reply_without_the_word_is_asked_for_once_and_the_run_then_stopped_half_way() {
    let place = both("claude", "codex");
    let (id, output) = run(&place, "unfinished", "DONE");
    assert_eq!(output.status.code(), Some(13), "{}", said(&output));
    let why = String::from_utf8_lossy(&output.stderr);
    assert!(
        why.contains("does not end with `DONE`") && why.contains("--send"),
        "{why}"
    );
    let row = row(&place, &id);
    assert_eq!(replies(&row), 2, "{row}");
    assert!(
        row["reply"]
            .as_str()
            .is_some_and(|reply| reply.contains("Still half.")),
        "{row}"
    );
    assert_eq!(place.tasks()[&id]["last_kind"], "stopped_half_way", "{row}");
}

#[test]
fn an_agent_asked_to_go_on_ends_with_the_word_and_the_run_completes() {
    let place = both("claude", "codex");
    let (id, output) = run(&place, "unfinished then done", "DONE");
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    let row = row(&place, &id);
    assert_eq!(replies(&row), 2, "{row}");
    let reply = row["reply"].as_str().expect("a reply");
    assert!(
        reply.contains("--- reply to the host asking it to finish") && reply.contains("DONE"),
        "{reply}"
    );
    // A follow-up is held to the word too.
    let sent = place.run(&["task", &id, "--send", "and more"]);
    assert_eq!(sent.status.code(), Some(0), "{}", said(&sent));
    let next = String::from_utf8_lossy(&sent.stdout).trim().to_owned();
    let output = finished(&place, &next);
    assert_eq!(output.status.code(), Some(13), "{}", said(&output));
}

#[test]
fn a_reply_that_ends_with_the_word_is_asked_nothing() {
    let place = both("claude", "codex");
    // The word, then the full stop of the sentence.
    let (id, output) = run(&place, "subagent", "alone");
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    let row = row(&place, &id);
    assert_eq!(replies(&row), 1, "{row}");
}

#[test]
fn a_role_names_the_word_and_an_empty_one_is_refused() {
    let place = both("claude", "codex");
    let config = std::fs::read_to_string(place.config()).expect("read");
    std::fs::write(
        place.config(),
        config.replace("[host.roles.r]\n", "[host.roles.r]\nends_with = \"DONE\"\n"),
    )
    .expect("written");
    let id = place.detached("unfinished", &["--role", "r"]);
    let output = finished(&place, &id);
    assert_eq!(output.status.code(), Some(13), "{}", said(&output));
    let refused = place.run(&["run", "--role", "r", "--ends-with", " ", "--detach"]);
    assert_eq!(refused.status.code(), Some(2), "{}", said(&refused));
}
