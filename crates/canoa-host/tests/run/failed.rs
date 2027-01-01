//! A run whose turn failed: it says why in the harness's words and keeps the failure's name and kind; a turn the provider's
//! policy stopped ends with a status of its own and goes to no other member; and only a limit moves a run on.

use serde_json::Value;

use super::{Place, example, quoted, said};

/// What a limit's words say, which a failure may mention without being one.
const LIMIT_WORDS: &str = "You've hit your usage limit";

/// A role `r` of two scripted agents, `ana` taken first; `ana` is given `args` of its own besides.
fn two(args: &str) -> Place {
    let agent = quoted(&example("stdio_agent", false).to_string_lossy());
    let entry = |name: &str, more: &str| {
        format!(
            "[host.agents.{name}]\nprogram = {agent}\nargs = [\"--scripted\", \"--modes=default,bypassPermissions\"{more}]\nlisten = \"127.0.0.1:0\"\n\n"
        )
    };
    Place::new(&format!(
        "{}{}[host.roles.r]\nmembers = [{{ agent = \"ana\", priority = 2 }}, {{ agent = \"bo\", priority = 1 }}]\n",
        entry("ana", args),
        entry("bo", "")
    ))
}

/// The one run of `place`, its id and row.
fn the_run(place: &Place) -> (String, Value) {
    let tasks = place.tasks();
    assert_eq!(tasks.len(), 1, "{tasks:?}");
    tasks.into_iter().next().expect("the run")
}

#[test]
fn a_failed_turn_ends_the_run_with_the_harnesss_words_and_keeps_its_name() {
    const WORDS: &str = "stream disconnected before completion";
    let place = two("");
    let output = place
        .start(&format!(
            r#"fail-turn {{"message":"{WORDS}","name":"responseStreamDisconnected","http_status":503}}"#
        ))
        .wait_with_output()
        .expect("ended");
    assert_eq!(output.status.code(), Some(1), "{}", said(&output));
    let why = String::from_utf8_lossy(&output.stderr);
    assert!(
        why.contains(WORDS)
            && why.contains("error responseStreamDisconnected")
            && !why.contains("session/prompt failed"),
        "{why}"
    );
    let (id, row) = the_run(&place);
    assert_eq!(row["state"], "failed", "{row}");
    let shown = place.run(&["task", &id]);
    assert_eq!(shown.status.code(), Some(1), "{}", said(&shown));
    let text = said(&shown);
    assert!(
        text.contains(WORDS) && text.contains("error responseStreamDisconnected"),
        "{text}"
    );
    let json = place.run(&["task", &id, "--json"]);
    let printed: Value = serde_json::from_slice(&json.stdout).expect("JSON");
    assert_eq!(printed["failure"]["message"], WORDS, "{printed}");
    assert_eq!(
        printed["failure"]["name"], "responseStreamDisconnected",
        "{printed}"
    );
    assert_eq!(printed["failure"]["http_status"], 503, "{printed}");
    assert_eq!(printed["failure"]["kind"], Value::Null, "{printed}");
}

#[test]
fn a_turn_the_providers_policy_stopped_ends_with_14_and_goes_to_no_other_member() {
    let words = format!("This request was flagged by a usage policy. {LIMIT_WORDS}");
    let place = two("");
    let output = place
        .start(&format!(
            r#"fail-turn {{"message":"{words}","name":"cyberPolicy","kind":"policy"}}"#
        ))
        .wait_with_output()
        .expect("ended");
    assert_eq!(output.status.code(), Some(14), "{}", said(&output));
    assert!(output.stdout.is_empty(), "{}", said(&output));
    let why = String::from_utf8_lossy(&output.stderr);
    assert!(
        why.contains("the provider's policy stopped the turn")
            && why.contains(&words)
            && why.contains("error cyberPolicy, kind policy"),
        "{why}"
    );
    let (id, row) = the_run(&place);
    assert_eq!(row["state"], "failed", "{row}");
    assert_eq!(row["last_kind"], "policy", "{row}");
    assert!(
        row["member"]
            .as_str()
            .is_some_and(|member| member.starts_with("ana")),
        "{row}"
    );
    let json = place.run(&["task", &id, "--json"]);
    assert_eq!(json.status.code(), Some(14), "{}", said(&json));
    let printed: Value = serde_json::from_slice(&json.stdout).expect("JSON");
    assert_eq!(printed["failure"]["kind"], "policy", "{printed}");
    assert_eq!(printed["failure"]["name"], "cyberPolicy", "{printed}");
}

#[test]
fn a_failure_that_mentions_a_limit_and_is_none_moves_the_run_nowhere() {
    let place = two("");
    let output = place
        .start(&format!(
            r#"fail-turn {{"message":"the tool answered: {LIMIT_WORDS}","name":"other"}}"#
        ))
        .wait_with_output()
        .expect("ended");
    assert_eq!(output.status.code(), Some(1), "{}", said(&output));
    let (_, row) = the_run(&place);
    assert!(
        row["member"]
            .as_str()
            .is_some_and(|member| member.starts_with("ana")),
        "{row}"
    );
}

#[test]
fn a_limit_still_moves_the_run_to_the_next_member() {
    let place = two(&format!(", \"--limit={LIMIT_WORDS}\""));
    let output = place.start("Say done").wait_with_output().expect("ended");
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    let (_, row) = the_run(&place);
    assert!(
        row["member"]
            .as_str()
            .is_some_and(|member| member.starts_with("bo")),
        "{row}"
    );
}

/// An agent that answers "Internal error" and keeps the service's own words in the error's data.
#[test]
fn a_limit_named_only_in_an_errors_data_moves_the_run_to_the_next_member() {
    let place = two("");
    let output = place
        .start(&format!("fail-data {LIMIT_WORDS}"))
        .wait_with_output()
        .expect("ended");
    let (_, row) = the_run(&place);
    assert!(
        row["member"]
            .as_str()
            .is_some_and(|member| member.starts_with("bo")),
        "{} {row}",
        said(&output)
    );
}
