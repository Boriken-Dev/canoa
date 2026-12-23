//! A run both ways: watched and waited for, sent a message and answered, the agent's own reports, questions and files, a
//! follow-up on a run that ended or was lost, and how deep runs may go. Through the real program, as the tests beside it.

use std::time::{Duration, Instant};

use serde_json::Value;

use super::{Place, said, scripted};

/// Waits up to a minute for run `id`'s row to read `state`.
fn reaches(place: &Place, id: &str, state: &str) -> Value {
    let until = Instant::now() + Duration::from_secs(60);
    loop {
        let row = place.tasks().remove(id).unwrap_or_default();
        if row["state"] == state {
            return row;
        }
        assert!(Instant::now() < until, "run {id} never read {state}: {row}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Whether `text` holds a character a terminal would act on: C0 but the line break and the tab, DEL, or C1.
fn raw_control(text: &str) -> bool {
    text.chars().any(|character| {
        (character.is_control() && character != '\n' && character != '\t' && character != '\r')
            || ('\u{7f}'..='\u{9f}').contains(&character)
    })
}

#[test]
#[cfg_attr(
    not(feature = "test-clock"),
    ignore = "needs the test-clock feature (--all-features)"
)]
fn a_run_whose_agent_sends_nothing_ends_a_wait_with_8_once_idle_passed_on_the_runs_clock() {
    let place = Place::new(&scripted());
    let id = place.detached("Wait", &["--role", "r"]);
    reaches(&place, &id, "working");
    // Before the clock moves the agent has been quiet a moment only: the wait ends on its timeout, not as idle.
    let output = place.run(&["task", "wait", &id, "--idle", "30", "--timeout", "1"]);
    assert_eq!(output.status.code(), Some(7), "{}", said(&output));
    place.ahead(31);
    for args in [
        vec!["task", "wait", id.as_str(), "--idle", "30"],
        vec!["task", id.as_str(), "--wait", "--idle", "30"],
    ] {
        let started = Instant::now();
        let output = place.run(&args);
        assert_eq!(output.status.code(), Some(8), "{args:?}: {}", said(&output));
        let why = String::from_utf8_lossy(&output.stderr);
        assert!(why.contains(&id) && why.contains("seconds ago"), "{why}");
        assert!(started.elapsed() < Duration::from_secs(20), "{:?}", started.elapsed());
    }
    let output = place.run(&["task", &id, "--stop"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
}

#[test]
fn watch_follows_two_runs_until_each_ended_and_a_terminal_is_shown_no_control_character_of_theirs() {
    let place = Place::new(&scripted());
    let one = place.detached("Say one \u{1b}[31mred", &["--role", "r"]);
    let two = place.detached("Say two \u{9b}2J", &["--role", "r"]);
    let output = place.run(&["task", "watch", &one, &two]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    let printed = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(!raw_control(&printed), "{printed:?}");
    let mut texts = String::new();
    for line in printed.lines() {
        let event: Value = serde_json::from_str(line).expect("each line is JSON");
        assert!(
            ["task", "statusUpdate", "artifactUpdate", "message"]
                .iter()
                .any(|kind| event.get(*kind).is_some()),
            "{line}"
        );
        texts.push_str(&event.to_string());
    }
    assert!(texts.contains("one") && texts.contains("two"), "{printed}");
    // Read back, the JSON holds what the agent said exactly.
    assert!(texts.contains("\\u001b[31mred"), "{texts}");
    // The reply printed as text shows the escape for what it is.
    let output = place.run(&["task", &one, "--wait"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    let reply = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(!raw_control(&reply), "{reply:?}");
    assert!(reply.contains("one \\u{1b}[31mred"), "{reply}");
    let output = place.run(&["task", &two, "--json"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    let json = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(!raw_control(&json), "{json:?}");
    let row: Value = serde_json::from_str(&json).expect("JSON");
    assert_eq!(row["from_agent"]["artifacts"][0], "result", "{row}");
}
