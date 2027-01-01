//! A run does not end while its agent still waits for work of its own: Claude Code's stand-in leaves a command in the
//! background, as the program lists it, and takes a turn of its own when it ends.

use std::time::{Duration, Instant};

use serde_json::Value;

use super::used_up::{both, finished, kept_run_with};
use super::{Place, example, quoted, said};

/// `canoa task ID --json`, whatever its status.
fn row(place: &Place, id: &str) -> Value {
    let output = place.run(&["task", id, "--json"]);
    serde_json::from_slice(&output.stdout).unwrap_or_else(|_| panic!("{}", said(&output)))
}

/// The row once `done` says it is there, within a minute.
fn once(place: &Place, id: &str, done: impl Fn(&Value) -> bool) -> Value {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let row = row(place, id);
        if done(&row) {
            return row;
        }
        assert!(Instant::now() < deadline, "{row}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// A run of `brief` by the role of the Claude stand-in, detached: its id.
fn started(place: &Place, brief: &str) -> String {
    place.detached(brief, &["--role", "r"])
}

/// Whether the run waits for work that `named` is part of.
fn waits_on(row: &Value, named: &str) -> bool {
    row["from_agent"]["waits_on"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|job| job.as_str().is_some_and(|job| job.contains(named)))
}

fn release(place: &Place) {
    std::fs::write(place.work().join("release"), "").expect("released");
}

/// The place, with the host asking about silent work after `seconds`.
fn asking_after(seconds: u64) -> Place {
    let place = both("claude", "codex");
    let mut config = std::fs::read_to_string(place.config()).expect("read");
    config.push_str(&format!(
        "\n[host.delegate]\nbackground_ask_seconds = {seconds}\n"
    ));
    std::fs::write(place.config(), config).expect("written");
    place
}

/// Where each of `parts` is in `text`, which must be in that order.
fn in_order(text: &str, parts: &[&str]) {
    let mut from = 0;
    for part in parts {
        let at = text[from..]
            .find(part)
            .unwrap_or_else(|| panic!("{part:?} is not in order in {text:?}"));
        from += at + part.len();
    }
}

#[test]
fn a_run_waits_for_its_background_command_and_keeps_the_turn_it_brings() {
    let place = both("claude", "codex");
    let id = started(&place, "background build");
    let waiting = once(&place, &id, |row| waits_on(row, "a slow build"));
    assert_eq!(waiting["state"], "working", "{waiting}");
    let shown = place.run(&["task", &id]);
    let shown = String::from_utf8_lossy(&shown.stdout);
    assert!(shown.contains("waits for its background work"), "{shown}");
    release(&place);
    let output = finished(&place, &id);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    in_order(
        &String::from_utf8_lossy(&output.stdout),
        &[
            "Started it.",
            "--- reply after background work ended: a slow build",
            "The build passed.",
        ],
    );
    let row = row(&place, &id);
    let replies = row["replies"].as_array().expect("replies");
    assert_eq!(replies.len(), 2, "{row}");
    assert_eq!(replies[1]["after"], "a slow build", "{row}");
    assert_eq!(row["from_agent"]["waits_on"], Value::Null, "{row}");
    assert_eq!(row["from_agent"]["left_running"], Value::Null, "{row}");
}

#[test]
fn a_run_waited_for_in_the_foreground_ends_with_the_turn_its_work_brought() {
    let place = both("claude", "codex");
    release(&place);
    let output = kept_run_with(&place, "background build", &[], &[]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    in_order(
        &String::from_utf8_lossy(&output.stdout),
        &["Started it.", "The build passed."],
    );
}

#[test]
fn what_is_sent_while_a_run_waits_is_its_next_prompt_at_once() {
    let place = both("claude", "codex");
    let id = started(&place, "background build");
    once(&place, &id, |row| waits_on(row, "a slow build"));
    let sent = place.run(&["task", &id, "--send", "and the docs"]);
    assert_eq!(sent.status.code(), Some(0), "{}", said(&sent));
    // Answered while the work is still open.
    let heard = once(&place, &id, |row| {
        row["reply"]
            .as_str()
            .is_some_and(|reply| reply.contains("Heard: and the docs"))
    });
    assert_eq!(heard["state"], "working", "{heard}");
    release(&place);
    let output = finished(&place, &id);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    in_order(
        &String::from_utf8_lossy(&output.stdout),
        &[
            "Started it.",
            "--- reply to: and the docs",
            "Heard: and the docs",
            "The build passed.",
        ],
    );
}

#[test]
fn a_turn_the_program_began_as_words_arrived_is_not_taken_for_their_answer() {
    let place = both("claude", "codex");
    let id = started(&place, "background race");
    once(&place, &id, |row| waits_on(row, "a slow build"));
    let sent = place.run(&["task", &id, "--send", "hurry"]);
    assert_eq!(sent.status.code(), Some(0), "{}", said(&sent));
    let output = finished(&place, &id);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    in_order(
        &String::from_utf8_lossy(&output.stdout),
        &[
            "Started it.",
            "The build passed.",
            "--- reply to: hurry",
            "Heard: hurry",
        ],
    );
}

/// Claude Code says that it takes words only once its first turn runs; they then reach it in that turn, or in the turn it
/// begins for them when that one ended first. Either way the agent is given them once.
#[test]
fn words_sent_during_a_turn_of_claude_code_reach_it_once() {
    for (brief, parts) in [
        ("listen", &["In my turn: hurry"][..]),
        (
            "listen late",
            &[
                "My turn ended.",
                "--- reply to: hurry",
                "A turn later: hurry",
            ],
        ),
    ] {
        let place = both("claude", "codex");
        std::fs::write(place.work().join("takes-words"), "").expect("written");
        let id = started(&place, brief);
        let sent = place.run(&["task", &id, "--send", "hurry"]);
        assert_eq!(sent.status.code(), Some(0), "{}", said(&sent));
        // The words are written to the program before its turn ends; nothing outside says when.
        std::thread::sleep(Duration::from_secs(2));
        release(&place);
        let output = finished(&place, &id);
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert_eq!(output.status.code(), Some(0), "{}", said(&output));
        in_order(&stdout, parts);
        let given = stdout.matches("turn: hurry").count() + stdout.matches("later: hurry").count();
        assert_eq!(given, 1, "{stdout}");
    }
}

#[test]
fn work_that_ends_with_no_turn_of_its_own_has_the_agent_asked_once_for_its_report() {
    let place = both("claude", "codex");
    let id = started(&place, "background quiet");
    once(&place, &id, |row| waits_on(row, "a slow build"));
    release(&place);
    let output = finished(&place, &id);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    in_order(
        &String::from_utf8_lossy(&output.stdout),
        &[
            "Started it.",
            "--- reply to the host asking about its background work",
            "The build is done: all passed.",
        ],
    );
    let row = row(&place, &id);
    assert_eq!(row["replies"].as_array().map(Vec::len), Some(2), "{row}");
}

#[test]
fn an_answer_that_waits_before_a_tool_call_and_says_more_after_it_still_waits() {
    let place = asking_after(2);
    let id = started(&place, "background server busy");
    once(&place, &id, |row| {
        row["reply"]
            .as_str()
            .is_some_and(|reply| reply.contains("I will write the report"))
    });
    std::thread::sleep(Duration::from_secs(3));
    let still = row(&place, &id);
    assert_eq!(still["state"], "working", "{still}");
    release(&place);
    let output = finished(&place, &id);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    in_order(
        &String::from_utf8_lossy(&output.stdout),
        &["I will write the report", "The server stopped."],
    );
}

#[test]
fn stop_ends_a_run_that_waits() {
    let place = both("claude", "codex");
    let id = started(&place, "background build");
    once(&place, &id, |row| waits_on(row, "a slow build"));
    let stopped = place.run(&["task", &id, "--stop"]);
    let after = once(&place, &id, |row| row["state"] == "canceled");
    assert_eq!(after["state"], "canceled", "{after} {}", said(&stopped));
}

#[test]
fn silent_work_has_the_agent_asked_whether_it_waits_and_a_final_answer_ends_the_run() {
    let place = asking_after(2);
    let id = started(&place, "background server");
    let output = finished(&place, &id);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    in_order(
        &String::from_utf8_lossy(&output.stdout),
        &[
            "Started it.",
            "--- reply to the host asking about its background work",
            "Done: the check passed.",
        ],
    );
    let why = String::from_utf8_lossy(&output.stderr);
    assert!(
        why.contains("still running when the run ended") && why.contains("a dev server"),
        "{why}"
    );
}

#[test]
fn an_agent_that_says_it_waits_is_waited_for_and_asked_no_more() {
    let place = asking_after(2);
    let id = started(&place, "background server kept");
    let waits = once(&place, &id, |row| {
        row["reply"]
            .as_str()
            .is_some_and(|reply| reply.contains("WAITING for the server."))
    });
    assert_eq!(waits["state"], "working", "{waits}");
    // Longer than the setting: the same work is not asked about twice.
    std::thread::sleep(Duration::from_secs(5));
    let still = row(&place, &id);
    assert_eq!(still["state"], "working", "{still}");
    assert_eq!(
        still["replies"].as_array().map(Vec::len),
        Some(2),
        "{still}"
    );
    release(&place);
    let output = finished(&place, &id);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    in_order(
        &String::from_utf8_lossy(&output.stdout),
        &["Started it.", "WAITING", "The server stopped."],
    );
}

#[test]
fn a_limit_in_the_turn_the_work_brought_sends_the_task_to_the_next_member() {
    goes_on_after_a_limit("background limit");
}

#[test]
fn a_limit_after_a_tool_call_in_that_turn_sends_the_task_to_the_next_member() {
    goes_on_after_a_limit("background limit after a tool");
}

/// The task `text` meets its limit in a turn the program began by itself, and the next member of the role does it.
fn goes_on_after_a_limit(text: &str) {
    let place = both("claude", "codex");
    release(&place);
    let begun = kept_run_with(&place, text, &[], &[("STANDIN_LIMIT_IN", "claude-home")]);
    // The next member asks a permission, which the wait allows.
    let id = place.tasks().into_keys().next().expect("the run");
    let output = finished(&place, &id);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}{}",
        said(&begun),
        said(&output)
    );
    let reply = String::from_utf8_lossy(&output.stdout);
    assert!(
        reply.contains(&format!("Done: {text}")) && !reply.contains("usage limit reached"),
        "{reply}"
    );
}

#[test]
fn words_are_taken_by_the_member_that_goes_on_after_a_limit_met_while_waiting() {
    let place = both("claude", "codex");
    release(&place);
    // Returns at the permission the next member asks.
    let begun = kept_run_with(
        &place,
        "background limit",
        &[],
        &[("STANDIN_LIMIT_IN", "claude-home")],
    );
    assert_eq!(begun.status.code(), Some(5), "{}", said(&begun));
    let id = place.tasks().into_keys().next().expect("the run");
    let sent = place.run(&["task", &id, "--send", "and the docs"]);
    assert_eq!(sent.status.code(), Some(0), "{}", said(&sent));
    let output = finished(&place, &id);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    let reply = String::from_utf8_lossy(&output.stdout);
    assert!(reply.contains("and the docs"), "{reply}");
}

#[test]
fn a_job_still_running_when_the_run_left_its_member_is_said_to_have_stopped() {
    let place = both("claude", "codex");
    let begun = kept_run_with(
        &place,
        "background server limit",
        &[],
        &[("STANDIN_LIMIT_IN", "claude-home")],
    );
    // The next member asks a permission.
    let id = place.tasks().into_keys().next().expect("the run");
    let output = finished(&place, &id);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}{}",
        said(&begun),
        said(&output)
    );
    let why = String::from_utf8_lossy(&output.stderr);
    assert!(
        why.contains("stopped when the run left") && why.contains("a dev server"),
        "{why}"
    );
    let row = row(&place, &id);
    let stopped = row["from_agent"]["stopped_on_move"][0]
        .as_str()
        .unwrap_or_default();
    assert!(stopped.contains("////: a dev server"), "{row}");
    assert!(row["from_agent"]["left_running"].is_null(), "{row}");
}

#[test]
fn a_job_an_agent_that_lists_none_left_running_is_said_beside_its_reply() {
    let place = Place::new("");
    std::fs::write(
        place.config(),
        format!(
            "[host.agents.ana]\nprogram = {}\nargs = [\"--scripted\", \"--modes=default,bypassPermissions\"]\nlisten = \"127.0.0.1:0\"\n\n\
             [host.roles.r]\nmembers = [{{ agent = \"ana\" }}]\n",
            quoted(&example("stdio_agent", false).to_string_lossy())
        ),
    )
    .expect("written");
    let id = started(&place, "Leave npm start");
    let output = finished(&place, &id);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    let why = String::from_utf8_lossy(&output.stderr);
    assert!(
        why.contains("still running when the run ended") && why.contains("npm start"),
        "{why}"
    );
    let row = row(&place, &id);
    assert_eq!(row["from_agent"]["left_running"][0], "npm start", "{row}");
}
