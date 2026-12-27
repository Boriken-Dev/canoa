//! What a run keeps of its agent's turns: whose words are the reply, which turns' replies, and which stops complete it.

use std::time::{Duration, Instant};

use super::said;
use super::used_up::{both, finished, kept_run, sessions};

#[test]
fn a_turn_that_stopped_short_fails_the_run_and_keeps_its_words_as_progress() {
    let place = both("claude", "codex");
    let output = kept_run(&place, "cut short", &[]);
    assert_eq!(output.status.code(), Some(1), "{}", said(&output));
    assert!(output.stdout.is_empty(), "{}", said(&output));
    let why = String::from_utf8_lossy(&output.stderr);
    assert!(why.contains("max_tokens"), "{why}");
    let tasks = place.tasks();
    let (id, _) = tasks.first_key_value().expect("the run");
    let shown = place.run(&["task", id]);
    let shown = String::from_utf8_lossy(&shown.stdout);
    assert!(
        shown.contains("progress") && shown.contains("Part of it."),
        "{shown}"
    );
}

#[test]
fn a_subagents_words_are_no_part_of_the_reply() {
    let place = both("claude", "codex");
    let output = kept_run(&place, "subagent", &[]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    let reply = String::from_utf8_lossy(&output.stdout);
    assert!(
        reply.contains("Mine alone.") && !reply.contains("helper"),
        "{reply}"
    );
}

/// Starts a run of `brief`, which holds its first turn, sends it `words` meanwhile and lets the turn go: the run's id.
fn sent_while_held(place: &super::Place, brief: &str, words: &str) -> String {
    let file = place.scratch.0.join("brief.txt");
    std::fs::write(&file, brief).expect("written");
    let work = place.work();
    let started = place
        .command(&[
            "run",
            "--role",
            "r",
            "--detach",
            "--cwd",
            work.to_str().expect("text"),
            "--brief",
            file.to_str().expect("text"),
        ])
        .env("STANDIN_TRANSCRIPTS", "1")
        .output()
        .expect("started");
    assert_eq!(started.status.code(), Some(0), "{}", said(&started));
    let id = String::from_utf8_lossy(&started.stdout).trim().to_owned();
    // The turn has the brief once the session's file does.
    let deadline = Instant::now() + Duration::from_secs(60);
    while !sessions(place, "claude").contains(brief) {
        assert!(Instant::now() < deadline, "no turn began");
        std::thread::sleep(Duration::from_millis(100));
    }
    let sent = place.run(&["task", &id, "--send", words]);
    assert_eq!(sent.status.code(), Some(0), "{}", said(&sent));
    std::fs::write(work.join("release"), "").expect("released");
    id
}

#[test]
fn each_turns_reply_is_kept_in_order() {
    let place = both("claude", "codex");
    let id = sent_while_held(&place, "hold on", "and then this");
    let output = finished(&place, &id);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    let reply = String::from_utf8_lossy(&output.stdout);
    let first = reply.find("Done: hold on");
    let heading = reply.find("--- reply to: and then this");
    let second = reply.find("Done: and then this");
    assert!(
        first.is_some() && first < heading && heading < second,
        "{reply}"
    );
    let row = row_of(&place, &id);
    let replies = row["replies"].as_array().expect("replies");
    assert_eq!(replies.len(), 2, "{row}");
    assert_eq!(replies[1]["answers"], "and then this", "{row}");
    assert_eq!(replies[1]["last"], true, "{row}");
}

/// The run `id` as `task ID --json` has it.
fn row_of(place: &super::Place, id: &str) -> serde_json::Value {
    let shown = place.run(&["task", id, "--json"]);
    serde_json::from_slice(&shown.stdout).expect("json")
}

#[test]
fn a_turn_cut_short_that_words_follow_is_progress_and_no_reply() {
    let place = both("claude", "codex");
    let id = sent_while_held(&place, "hold, cut short", "and then this");
    let output = finished(&place, &id);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    let row = row_of(&place, &id);
    let reply = row["reply"].as_str().expect("a reply");
    assert!(
        reply.starts_with("--- reply to: and then this\nDone: and then this")
            && !reply.contains("Part of it."),
        "{row}"
    );
    let shown = place.run(&["task", &id, "--artifact", "progress"]);
    let progress = String::from_utf8_lossy(&shown.stdout);
    assert_eq!(progress.trim(), "Part of it.", "{}", said(&shown));
    assert!(
        row.to_string()
            .contains("turn 1 stopped before its reply was done (max_tokens)"),
        "{row}"
    );
}

#[test]
fn a_turns_reply_stays_when_the_turn_after_it_stops_short() {
    let place = both("claude", "codex");
    let id = sent_while_held(&place, "hold on", "cut short");
    let output = finished(&place, &id);
    assert_eq!(output.status.code(), Some(1), "{}", said(&output));
    let row = row_of(&place, &id);
    let reply = row["reply"].as_str().expect("a reply");
    assert!(
        reply.contains("Done: hold on") && !reply.contains("Part of it."),
        "{row}"
    );
    let shown = place.run(&["task", &id, "--artifact", "progress"]);
    let progress = String::from_utf8_lossy(&shown.stdout);
    assert_eq!(progress.trim(), "Part of it.", "{}", said(&shown));
}

#[test]
fn words_sent_to_a_turn_that_hits_a_limit_reach_the_member_that_takes_the_run() {
    let place = both("claude", "codex");
    let id = sent_while_held(&place, "hold the limit, half way", "and then this");
    let output = finished(&place, &id);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    let reply = String::from_utf8_lossy(&output.stdout);
    assert!(reply.contains("Done: and then this"), "{reply}");
    let row = place.tasks()[&id].clone();
    assert!(
        row["member"]
            .as_str()
            .is_some_and(|member| member.starts_with("codex")),
        "{row}"
    );
    assert_eq!(
        sessions(&place, "claude").matches("and then this").count(),
        0
    );
}

#[test]
fn the_reply_is_written_to_out_by_the_run_itself() {
    let place = both("claude", "codex");
    let out = place.scratch.0.join("reply.txt");
    // Detached, and nothing waits on it with the file named: the run is what writes it.
    let id = place.detached(
        "subagent",
        &["--role", "r", "--out", out.to_str().expect("text")],
    );
    let ended = finished(&place, &id);
    assert_eq!(ended.status.code(), Some(0), "{}", said(&ended));
    assert_eq!(
        std::fs::read_to_string(&out).expect("written").trim(),
        "Mine alone."
    );
    let sent = place.run(&["task", &id, "--send", "once more"]);
    assert_eq!(sent.status.code(), Some(0), "{}", said(&sent));
    let next = String::from_utf8_lossy(&sent.stdout).trim().to_owned();
    let ended = finished(&place, &next);
    assert_eq!(ended.status.code(), Some(0), "{}", said(&ended));
    let written = std::fs::read_to_string(&out).expect("written");
    assert!(written.contains("Done: once more"), "{written}");
}
