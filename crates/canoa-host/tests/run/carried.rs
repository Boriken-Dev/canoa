//! What a run's session takes along when it moves to another member, and what is done when that one cannot take it.

use std::process::Output;

use super::run_both_ways::reaches;
use super::silent::claude_place;
use super::used_up::{both, finished, kept_run, kept_run_with, sessions};
use super::{Place, example, quoted, said};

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

#[test]
fn a_carried_session_keeps_the_call_left_open_and_says_what_it_went_without() {
    let place = both("claude", "codex");
    let output = kept_run(&place, "limit, half way, left open", &[]);
    assert_eq!(output.status.code(), Some(5), "{}", said(&output));
    let id = place.tasks().into_keys().next().expect("the run");
    let output = finished(&place, &id);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    let held = sessions(&place, "codex");
    let shown = json_of(&place, &id);
    let mut wrong = Vec::new();
    if !held.contains("Did not finish") {
        wrong.push("the call left open is gone");
    }
    if held.contains("hit your limit") {
        wrong.push("the limit's words are in a call's result");
    }
    if !shown.contains("carried, without:") {
        wrong.push("nothing says what was lost");
    }
    assert!(wrong.is_empty(), "{wrong:?}\n{shown}\n{held}");
}

#[test]
fn a_member_that_cannot_resume_the_carried_session_starts_from_the_task() {
    let place = both("codex", "claude");
    std::fs::write(place.work().join("no-resume"), "").expect("written");
    // Claude Code's stand-in has room here: only Codex's ends this turn on a limit.
    let output = kept_run_with(
        &place,
        "limit, half way",
        &[],
        &[("STANDIN_LIMIT_IN", "nowhere")],
    );
    assert_eq!(output.status.code(), Some(5), "{}", said(&output));
    let id = place.tasks().into_keys().next().expect("the run");
    let output = finished(&place, &id);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("Another agent began it"),
        "{}",
        said(&output)
    );
    let shown = json_of(&place, &id);
    assert!(
        shown.contains("historyLost") && shown.contains("started over"),
        "{shown}"
    );
}

#[test]
fn a_follow_up_that_cannot_take_the_session_starts_from_the_first_task() {
    let place = both("codex", "claude");
    // An agent that runs no harness takes no history.
    let agent = quoted(&example("stdio_agent", false).to_string_lossy());
    let config = std::fs::read_to_string(place.config()).expect("read");
    let (agents, _) = config.split_once("[host.roles.r]").expect("a role");
    std::fs::write(
        place.config(),
        format!(
            "{agents}[host.agents.plain]\nprogram = {agent}\nargs = [\"--scripted\", \"--modes=default,bypassPermissions\"]\n\
             listen = \"127.0.0.1:0\"\n\n[host.roles.r]\n\
             members = [{{ agent = \"codex\", priority = 2 }}, {{ agent = \"plain\", priority = 1 }}]\n"
        ),
    )
    .expect("written");
    let output = kept_run(&place, "Say hello", &[]);
    assert_eq!(output.status.code(), Some(5), "{}", said(&output));
    let id = place.tasks().into_keys().next().expect("the run");
    let output = finished(&place, &id);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    // The scripted agent says back what follows `Say `: the first task, when that is what it was given.
    let waited = send_on(&place, &id, "limit, half way");
    assert!(
        String::from_utf8_lossy(&waited.stdout).contains("Another agent began it"),
        "{}",
        said(&waited)
    );
}

#[test]
fn the_second_try_after_a_silent_turn_asks_what_that_turn_was_asked() {
    let place = claude_place();
    let id = place.detached("Say hello", &["--role", "r"]);
    let output = finished(&place, &id);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    let sent = place.run(&["task", &id, "--send", "hold on"]);
    assert_eq!(sent.status.code(), Some(0), "{}", said(&sent));
    let next = String::from_utf8_lossy(&sent.stdout).trim().to_owned();
    reaches(&place, &next, "working");
    let sent = place.run(&["task", &next, "--send", "mute once, then this"]);
    assert_eq!(sent.status.code(), Some(0), "{}", said(&sent));
    std::fs::write(place.work().join("release"), "").expect("written");
    let output = finished(&place, &next);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    let reply = String::from_utf8_lossy(&output.stdout);
    assert!(
        reply.contains("--- reply to: mute once, then this\nDone: mute once, then this")
            && !reply.contains("another member"),
        "{}",
        said(&output)
    );
}
