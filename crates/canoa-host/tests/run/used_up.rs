//! A run whose member runs out of usage during a turn and has nobody to go on: it fails with a status of its own, and the
//! limit's words are nowhere a reader or a model would take them from.

use serde_json::Value;

use super::{FULL_ACCESS, Place, example, quoted, said};

/// The words Codex's stand-in ends a `limit` turn with.
const LIMIT_WORDS: &str = "hit your usage limit";

#[test]
fn a_run_that_ran_out_with_nobody_to_go_on_fails_with_10_and_no_word_of_the_limit_as_its_reply() {
    let place = Place::new("");
    let program = place
        .scratch
        .0
        .join(format!("codex{}", std::env::consts::EXE_SUFFIX));
    std::fs::copy(example("harness_standin", false), &program).expect("copied");
    let login = place.scratch.0.join("codex-home");
    std::fs::create_dir_all(&login).expect("made");
    std::fs::write(
        login.join("auth.json"),
        r#"{"OPENAI_API_KEY":"sk-not-a-key"}"#,
    )
    .expect("written");
    let entry = |name: &str| {
        format!(
            "[host.agents.{name}]\nharness = \"codex\"\nexecutable = {}\nlogin_dir = {}\nprofiles = [\"full-access\"]\n\n",
            quoted(&program.to_string_lossy()),
            quoted(&login.to_string_lossy())
        )
    };
    // A role that keeps its task where it started, though it has another member.
    std::fs::write(
        place.config(),
        format!(
            "{FULL_ACCESS}{}{}[host.roles.r]\nretry_task = false\nmembers = [{{ agent = \"codex\" }}, {{ agent = \"spare\" }}]\n",
            entry("codex"),
            entry("spare")
        ),
    )
    .expect("written");
    let output = place
        .start("limit, half way")
        .wait_with_output()
        .expect("ended");
    assert_eq!(output.status.code(), Some(10), "{}", said(&output));
    assert!(output.stdout.is_empty(), "{}", said(&output));
    let why = String::from_utf8_lossy(&output.stderr);
    let line = why
        .lines()
        .find(|line| line.contains("ran out of usage"))
        .unwrap_or_default();
    assert!(
        line.contains("login local:codex")
            && line.contains("refills")
            && !why.contains(LIMIT_WORDS),
        "{why}"
    );
    let tasks = place.tasks();
    let (id, row) = tasks.first_key_value().expect("the run");
    assert_eq!(tasks.len(), 1, "{tasks:?}");
    assert_eq!(row["state"], "failed", "{row}");
    assert!(
        row["why"]
            .as_str()
            .is_some_and(|why| why.contains("ran out of usage")),
        "{row}"
    );
    assert_eq!(row["reply"], Value::Null, "{row}");
    assert!(!row.to_string().contains(LIMIT_WORDS), "{row}");
    let shown = place.run(&["task", id]);
    assert_eq!(shown.status.code(), Some(10), "{}", said(&shown));
    let shown = String::from_utf8_lossy(&shown.stdout);
    assert!(
        shown.contains("progress")
            && shown.contains("Half of it is done.")
            && !shown.contains(LIMIT_WORDS),
        "{shown}"
    );
}
