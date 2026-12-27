//! What a run's session takes along when it moves to another member, and what is done when that one cannot take it.

use std::process::Output;

use super::used_up::{both, finished, kept_run, sessions};
use super::{Place, said};

/// A role of Claude Code and then Codex that keeps a run where it started, run until Claude Code's limit: the run's id.
fn out_of_claude(brief: &str) -> (Place, String) {
    let place = both("claude", "codex");
    let config = std::fs::read_to_string(place.config()).expect("read");
    let kept = config.replace("[host.roles.r]\n", "[host.roles.r]\nretry_task = false\n");
    std::fs::write(place.config(), kept).expect("written");
    let output = kept_run(&place, brief, &[]);
    assert_eq!(output.status.code(), Some(10), "{}", said(&output));
    let id = place.tasks().into_keys().next().expect("the run");
    (place, id)
}

/// Sends `words` to the ended run `id` and waits for the follow-up.
fn send_on(place: &Place, id: &str, words: &str) -> Output {
    let sent = place
        .command(&["task", id, "--send", words])
        .env("STANDIN_TRANSCRIPTS", "1")
        .output()
        .expect("sent");
    assert_eq!(sent.status.code(), Some(0), "{}", said(&sent));
    finished(place, String::from_utf8_lossy(&sent.stdout).trim())
}

fn json_of(place: &Place, id: &str) -> String {
    String::from_utf8_lossy(&place.run(&["task", id, "--json"]).stdout).into_owned()
}

#[test]
fn a_move_carries_what_the_program_itself_kept() {
    let (place, id) = out_of_claude("limit, half way");
    let mut paths = vec![place.scratch.0.join("claude-home")];
    while let Some(path) = paths.pop() {
        if path.is_dir() {
            let held = std::fs::read_dir(&path).expect("read");
            paths.extend(held.flatten().map(|entry| entry.path()));
        } else if path.extension().is_some_and(|kind| kind == "jsonl") {
            let text = std::fs::read_to_string(&path).expect("read");
            let marked = text.replace(
                "half the work is on disk",
                "half the work is on disk, as the program kept it",
            );
            std::fs::write(&path, marked).expect("written");
        }
    }
    let waited = send_on(&place, &id, "carry on");
    let held = sessions(&place, "codex");
    assert!(
        held.contains("as the program kept it"),
        "{}\n{held}",
        said(&waited)
    );
}

#[test]
fn a_message_after_a_limit_said_plainly_carries_none_of_its_words() {
    let (place, id) = out_of_claude("limit, half way, plainly");
    let waited = send_on(&place, &id, "carry on");
    assert_eq!(waited.status.code(), Some(0), "{}", said(&waited));
    let held = sessions(&place, "codex");
    assert!(
        held.contains("Half of it is done.") && !held.contains("hit your limit"),
        "{held}"
    );
}
