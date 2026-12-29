//! Lines as Claude Code 2.1.358 writes them for background work, cut to the words that are read.

use super::{Lines, hear, watch};

fn say(session: &str, line: &str) {
    hear(line.replace("SESSION", session).as_bytes());
}

#[test]
fn background_work_is_open_until_the_list_drops_it_and_its_turn_is_the_programs_own() {
    let watched = watch("background-tests-1");
    let session = "background-tests-1";
    say(
        session,
        r#"{"type":"system","subtype":"init","session_id":"SESSION"}"#,
    );
    assert!(watched.seen().running);
    say(
        session,
        r#"{"type":"system","subtype":"background_tasks_changed","tasks":[{"task_id":"b1","run_id":"r","task_type":"local_bash","description":"a slow build","start_time":1}],"session_id":"SESSION"}"#,
    );
    say(
        session,
        r#"{"type":"result","subtype":"success","is_error":false,"result":"Waiting.","session_id":"SESSION"}"#,
    );
    let seen = watched.seen();
    assert!(!seen.running);
    assert_eq!(seen.open.len(), 1);
    assert_eq!(seen.open[0].id, "b1");
    assert_eq!(seen.open[0].kind, "local_bash");
    assert_eq!(seen.open[0].description, "a slow build");
    assert_eq!(seen.ended.len(), 1);
    assert!(!seen.ended[0].own);

    say(
        session,
        r#"{"type":"system","subtype":"background_tasks_changed","tasks":[],"session_id":"SESSION"}"#,
    );
    say(
        session,
        r#"{"type":"system","subtype":"init","session_id":"SESSION"}"#,
    );
    say(
        session,
        r#"{"type":"result","subtype":"success","is_error":false,"result":"Built.","origin":{"kind":"task-notification","producer":"session-task"},"session_id":"SESSION"}"#,
    );
    let seen = watched.seen();
    assert!(seen.open.is_empty());
    assert_eq!(seen.finished.len(), 1);
    assert!(seen.ended[1].own);
}

#[test]
fn a_turn_of_the_programs_own_that_took_a_message_in_answers_it() {
    let watched = watch("background-tests-3");
    for uuids in [r#"["u1"]"#, "[]", "null"] {
        say(
            "background-tests-3",
            &format!(
                r#"{{"type":"result","subtype":"success","is_error":false,"origin":{{"kind":"task-notification"}},"user_message_uuids":{uuids},"session_id":"SESSION"}}"#
            ),
        );
    }
    let own: Vec<bool> = watched.seen().ended.iter().map(|ended| ended.own).collect();
    assert_eq!(own, [false, true, true]);
}

#[test]
fn a_message_alone_and_another_sessions_lines_change_nothing() {
    let watched = watch("background-tests-2");
    say(
        "background-tests-2",
        r#"{"type":"assistant","parent_tool_use_id":null,"session_id":"SESSION"}"#,
    );
    say(
        "background-tests-other",
        r#"{"type":"system","subtype":"background_tasks_changed","tasks":[{"task_id":"x"}],"session_id":"SESSION"}"#,
    );
    let seen = watched.seen();
    assert!(!seen.running);
    assert!(seen.open.is_empty());
}

#[test]
fn a_line_arrives_in_pieces() {
    let mut lines = Lines::default();
    let mut got = Vec::new();
    for piece in [&b"one\ntw"[..], b"o\n", b"three"] {
        lines.take(piece, |line| got.push(line.to_vec()));
    }
    assert_eq!(got, [b"one".to_vec(), b"two".to_vec()]);
}

#[test]
fn a_program_says_as_a_turn_starts_whether_it_names_the_messages_a_turn_answers() {
    let watched = watch("background-tests-4");
    for (capabilities, delivery) in [
        (r#","capabilities":["other","msg_lifecycle_v1"]"#, true),
        (r#","capabilities":["other"]"#, false),
        ("", false),
    ] {
        say(
            "background-tests-4",
            &format!(
                r#"{{"type":"system","subtype":"init","session_id":"SESSION"{capabilities}}}"#
            ),
        );
        assert_eq!(watched.seen().delivery, delivery, "{capabilities}");
    }
}
