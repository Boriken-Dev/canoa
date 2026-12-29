//! A turn that ends without the agent having said or done anything since the message is no completed run. A resumed program
//! can end such a turn before it takes the message, on a notice of its own.

use std::time::{Duration, Instant};

use serde_json::Value;

use super::run_both_ways::reaches;
use super::used_up::finished;
use super::{
    FULL_ACCESS, Place, claude_entry, claude_login, claude_program, example, quoted, recorded, said,
};

/// A role `r` of one Claude Code member on the stand-in.
pub(super) fn claude_place() -> Place {
    let place = Place::new("");
    let program = claude_program(&place);
    let login = claude_login(
        &place.scratch.0.join("logins"),
        ".claude-ana",
        "fixture-ana",
    );
    std::fs::write(
        place.config(),
        format!(
            "{FULL_ACCESS}{}[host.roles.r]\nmembers = [{{ agent = \"claude-ana\" }}]\n",
            claude_entry("claude-ana", &program, &login, "http://127.0.0.1:9")
        ),
    )
    .expect("written");
    place
}

/// Sends `text` to the ended run `id` with the stand-in's resumed turns ending before they take it, `phantom` times; the
/// follow-up's id and the stand-in's record.
fn follow_up(place: &Place, id: &str, text: &str, phantom: &str) -> (String, std::path::PathBuf) {
    let marker = place.scratch.0.join("phantom");
    std::fs::write(&marker, phantom).expect("written");
    let record = place.scratch.0.join(format!("record-{phantom}.jsonl"));
    let output = place
        .command(&["task", id, "--send", text])
        .env("STANDIN_PHANTOM", &marker)
        .env("STANDIN_RECORD", &record)
        .output()
        .expect("runs");
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    (following(place, id), record)
}

/// The id of the run that follows `id`.
fn following(place: &Place, id: &str) -> String {
    let tasks = place.tasks();
    let next = tasks
        .iter()
        .find(|(_, row)| row["follows"] == id)
        .expect("a follow-up");
    next.0.clone()
}

#[test]
fn a_resumed_run_does_not_end_with_a_turn_the_program_began_by_itself() {
    let place = claude_place();
    let id = place.detached("Say hello", &["--role", "r"]);
    assert_eq!(finished(&place, &id).status.code(), Some(0));
    // The program ends its own turn before it starts the message; that end is not the message's answer.
    let output = place
        .command(&["task", &id, "--send", "and now this"])
        .env("STANDIN_OWN_FIRST", "1")
        .output()
        .expect("runs");
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    let output = finished(&place, &following(&place, &id));
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    let printed = String::from_utf8_lossy(&output.stdout);
    assert!(printed.contains("Done: and now this"), "{printed}");
}

#[test]
fn a_follow_up_is_not_completed_by_a_turn_that_never_took_its_message() {
    // However the earlier run ended: stopped while it waited, or completed.
    for ending in ["stop", "answer"] {
        let place = claude_place();
        let id = place.detached("Say hello", &["--role", "r"]);
        reaches(&place, &id, "input_required");
        if ending == "stop" {
            let output = place.run(&["task", &id, "--stop"]);
            assert_eq!(output.status.code(), Some(0), "{}", said(&output));
            reaches(&place, &id, "canceled");
        } else {
            let output = place.run(&["task", &id, "--answer", "Allow"]);
            assert_eq!(output.status.code(), Some(0), "{}", said(&output));
            reaches(&place, &id, "completed");
        }
        let (next, record) = follow_up(&place, &id, "and now this", "once");
        // The program is started once more and takes the message, whose turn asks before it writes.
        reaches(&place, &next, "input_required");
        // The run goes on after the turn that ended early, so it takes words as any run at work does.
        let mut send = place
            .command(&["task", &next, "--send", "one more thing"])
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .expect("started");
        let until = Instant::now() + Duration::from_secs(30);
        while send.try_wait().expect("looked at").is_none() {
            if Instant::now() > until {
                let _ = send.kill();
                panic!("the words were not taken while the run was at work");
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let output = send.wait_with_output().expect("ends");
        assert_eq!(output.status.code(), Some(0), "{}", said(&output));
        assert!(
            String::from_utf8_lossy(&output.stdout).contains("queued"),
            "{}",
            said(&output)
        );
        let lines = recorded(&record, |lines| {
            lines.iter().any(|line| {
                line["prompt"]
                    .as_str()
                    .is_some_and(|prompt| prompt.starts_with("and now this"))
            })
        });
        assert!(
            lines
                .iter()
                .any(|line| line["phantom"] == Value::Bool(true)),
            "{lines:?}"
        );
        let output = place.run(&["task", &next, "--stop"]);
        assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    }
}

/// Ends a run of [`claude_place`] and follows it up with a program that begins a turn of its own, with words, as it is resumed.
fn follow_up_past_a_notice(phantom: &str) -> (Place, String) {
    let place = claude_place();
    // What bounds the wait for the message's turn, short so that a message never taken is soon known.
    let config = std::fs::read_to_string(place.config()).expect("read");
    std::fs::write(
        place.config(),
        format!("{config}\n[host.delegate]\nbackground_ask_seconds = 5\n"),
    )
    .expect("written");
    let id = place.detached("Say hello", &["--role", "r"]);
    reaches(&place, &id, "input_required");
    let output = place.run(&["task", &id, "--stop"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    reaches(&place, &id, "canceled");
    let (next, _) = follow_up(&place, &id, "and now this", phantom);
    (place, next)
}

#[test]
fn a_follow_up_takes_its_message_after_a_turn_the_resumed_program_began_by_itself() {
    let (place, next) = follow_up_past_a_notice("notice");
    let output = finished(&place, &next);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    let shown = String::from_utf8_lossy(&output.stdout);
    assert!(shown.contains("Heard: and now this"), "{shown}");
}

#[test]
fn a_follow_up_whose_message_never_gets_a_turn_is_not_completed_by_the_programs_own() {
    let (place, next) = follow_up_past_a_notice("notice only");
    let row = reaches(&place, &next, "failed");
    let output = place.run(&["task", &next]);
    assert_eq!(output.status.code(), Some(1), "{row}\n{}", said(&output));
}

#[test]
fn a_run_whose_turns_end_with_nothing_said_or_done_fails_and_says_so() {
    let place = claude_place();
    let id = place.detached("Say hello", &["--role", "r"]);
    reaches(&place, &id, "input_required");
    let output = place.run(&["task", &id, "--stop"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    reaches(&place, &id, "canceled");
    let (next, _) = follow_up(&place, &id, "and now this", "always");
    let row = reaches(&place, &next, "failed");
    assert!(
        row["why"]
            .as_str()
            .or_else(|| row["from_agent"]["status"].as_str())
            .is_some_and(|why| why.contains("no text and no tool call")),
        "{row}"
    );
    let output = place.run(&["task", &next]);
    assert_eq!(output.status.code(), Some(1), "{}", said(&output));
}

#[test]
fn a_run_whose_turn_ends_on_a_tool_call_with_nothing_said_stopped_half_way() {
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
    // Words, a tool call, and no word after it.
    let id = place.detached("Narrate I will look first. | ", &["--role", "r"]);
    let output = finished(&place, &id);
    assert_eq!(output.status.code(), Some(13), "{}", said(&output));
    let why = String::from_utf8_lossy(&output.stderr);
    assert!(why.contains("stopped half way"), "{why}");
    let row = place.tasks()[&id].clone();
    assert_eq!(row["last_kind"], "stopped_half_way", "{row}");
    let shown = place.run(&["task", &id, "--artifact", "progress"]);
    let progress = String::from_utf8_lossy(&shown.stdout);
    assert_eq!(progress.trim(), "I will look first.", "{}", said(&shown));
}
