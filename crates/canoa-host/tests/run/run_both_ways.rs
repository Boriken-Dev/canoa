//! A run both ways: watched and waited for, sent a message and answered, the agent's own reports, questions and files, a
//! follow-up on a run that ended or was lost, and how deep runs may go. Through the real program, as the tests beside it.

use std::process::Stdio;
use std::time::{Duration, Instant};

use serde_json::Value;

use super::{Place, said, scripted};

/// Waits up to a minute for run `id`'s row to read `state`.
pub(super) fn reaches(place: &Place, id: &str, state: &str) -> Value {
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
pub(super) fn raw_control(text: &str) -> bool {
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
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "{:?}",
            started.elapsed()
        );
    }
    let output = place.run(&["task", &id, "--stop"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
}

#[test]
fn watch_follows_two_runs_until_each_ended_and_a_terminal_is_shown_no_control_character_of_theirs()
{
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

/// `canoa ARGS` started now and left running, for a test that runs two at once.
fn started(place: &Place, args: &[&str]) -> std::process::Child {
    place
        .command(args)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("started")
}

#[test]
fn a_run_waiting_on_a_permission_takes_the_first_of_two_answers_and_tells_the_other() {
    let place = Place::new(&scripted());
    let id = place.detached("McpCall", &["--role", "r"]);
    reaches(&place, &id, "input_required");
    // The header says the run holds its seat while it waits.
    let output = place.run(&["task", &id]);
    assert!(
        said(&output).contains("keeps its seat"),
        "{}",
        said(&output)
    );
    let output = place.run(&["task", "wait", &id]);
    assert_eq!(output.status.code(), Some(5), "{}", said(&output));
    let shown = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(shown.contains("asks: marker"), "{shown}");
    assert!(shown.contains("  1  Allow\n  2  Reject"), "{shown}");
    // A run's holder is offered a single allow and the refusals, never an allow for always.
    assert!(!shown.contains("Always allow"), "{shown}");
    // An option the question does not offer is refused, as is the beginning of one it does, and the question goes on waiting.
    for wrong in ["yes-always", "All"] {
        let output = place.run(&["task", &id, "--answer", wrong]);
        assert_eq!(output.status.code(), Some(2), "{wrong}: {}", said(&output));
        let why = String::from_utf8_lossy(&output.stderr);
        assert!(
            why.contains("not an option") && why.contains("(1 Allow, 2 Reject, 3 Always reject)"),
            "{}",
            said(&output)
        );
    }
    assert_eq!(place.tasks()[&id]["state"], "input_required");
    // Words while a permission waits are the agent's next prompt, behind its turn.
    let output = place.run(&["task", &id, "--send", "Say after"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("queued"),
        "{}",
        said(&output)
    );
    // Two answers at once: one wins, and the other is told.
    let first = started(&place, &["task", &id, "--answer", "yes"]);
    let second = started(&place, &["task", &id, "--answer", "yes"]);
    let outputs = [
        first.wait_with_output().expect("ends"),
        second.wait_with_output().expect("ends"),
    ];
    let mut codes: Vec<Option<i32>> = outputs.iter().map(|output| output.status.code()).collect();
    codes.sort_unstable();
    assert_eq!(
        codes,
        [Some(0), Some(2)],
        "{}\n{}",
        said(&outputs[0]),
        said(&outputs[1])
    );
    let told = outputs
        .iter()
        .find(|output| output.status.code() == Some(2))
        .expect("the other");
    let why = String::from_utf8_lossy(&told.stderr);
    // Told it was answered, or, when it came after the run went on to end, that the question ended with it.
    assert!(
        why.contains("answered") || why.contains("asks nothing"),
        "{why}"
    );
    // The queued prompt ran after the turn the answer let end, and its reply is the run's.
    let output = place.run(&["task", &id, "--wait", "--timeout", "60"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    let shown = String::from_utf8_lossy(&output.stdout);
    assert!(shown.ends_with("\nafter\n"), "{shown}");
    // An answer to a question of a run that has ended is refused in words.
    let output = place.run(&["task", &id, "--answer", "yes"]);
    assert_eq!(output.status.code(), Some(2), "{}", said(&output));
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("has ended"),
        "{}",
        said(&output)
    );
}

#[test]
#[cfg_attr(
    not(feature = "test-clock"),
    ignore = "needs the test-clock feature (--all-features)"
)]
fn a_run_permission_no_one_answers_in_15_minutes_is_a_cancel() {
    let place = Place::new(&scripted());
    let id = place.detached("McpCall", &["--role", "r"]);
    reaches(&place, &id, "input_required");
    place.ahead(14 * 60);
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(place.tasks()[&id]["state"], "input_required");
    place.ahead(15 * 60 + 1);
    // The agent is told its question was cancelled, and its turn ends so.
    let row = reaches(&place, &id, "failed");
    assert!(row["task"].to_string().contains("cancelled"), "{row}");
}

#[test]
fn a_runner_killed_while_a_question_waits_is_lost_and_answers_to_it_are_refused() {
    let place = Place::new(&scripted());
    let id = place.detached("McpCall", &["--role", "r"]);
    let row = reaches(&place, &id, "input_required");
    let pid = u32::try_from(row["pid"].as_u64().expect("the runner's pid")).expect("a pid");
    super::kill(pid);
    // Its row reads the question until the runner's claim lapses, then `lost`.
    reaches(&place, &id, "lost");
    let output = place.run(&["task", &id, "--wait", "--timeout", "40"]);
    assert_eq!(output.status.code(), Some(3), "{}", said(&output));
    let output = place.run(&["task", &id, "--answer", "yes"]);
    assert_eq!(output.status.code(), Some(2), "{}", said(&output));
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("has ended (lost)"),
        "{}",
        said(&output)
    );
}

/// The scripted agent `ana` started with `args` beside `--scripted`, and the role `r` of it with `role` (`key = value` lines).
pub(super) fn scripted_with(args: &[&str], role: &str) -> String {
    let given: String = args
        .iter()
        .map(|arg| format!("{}, ", serde_json::to_string(arg).expect("JSON")))
        .collect();
    let config = scripted().replace("\"--scripted\", ", &format!("\"--scripted\", {given}"));
    assert!(config.contains(&given), "{config}");
    format!("{config}{role}")
}

/// A brief of steps, each one of the scripted agent's prompts.
pub(super) fn steps(each: &[String]) -> String {
    format!("Steps {}", each.join(" ;; "))
}

/// A call of the task tool `tool` with `arguments`, through the MCP server the run gave the agent.
pub(super) fn tool(tool: &str, arguments: &Value) -> String {
    format!("CallOn {} {tool} {arguments}", canoa::brand::TASK_SERVER)
}

/// The reply of run `id`, once `canoa task ID --wait` saw it complete.
fn completed(place: &Place, id: &str) -> String {
    let output = place.run(&["task", id, "--wait", "--timeout", "90"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    let output = place.run(&["task", id, "--artifact", "result"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// Every byte under `dir`, as text, for a secret to be looked for.
fn every_file(dir: &std::path::Path) -> String {
    let mut all = String::new();
    let mut waiting = vec![dir.to_owned()];
    while let Some(dir) = waiting.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                waiting.push(path);
            } else if let Ok(bytes) = std::fs::read(&path) {
                all.push_str(&String::from_utf8_lossy(&bytes));
            }
        }
    }
    all
}

#[test]
fn a_run_agent_reports_attaches_and_asks_the_wait_shows_the_question_and_the_answer_lets_it_finish()
{
    let place = Place::new(&scripted_with(&["--mcp-http"], ""));
    std::fs::write(place.work().join("out.txt"), "the work").expect("written");
    let token_file = place.work().join("token.txt");
    let brief = steps(&[
        format!(
            "EnvTo {} {}",
            canoa::brand::TASK_TOKEN,
            token_file.display()
        ),
        tool(
            "report",
            &serde_json::json!({"text": "halfway \u{1b}[2J there", "percent": 50}),
        ),
        tool("attach", &serde_json::json!({"path": "out.txt"})),
        tool(
            "ask",
            &serde_json::json!({"question": "Go on? \u{1b}]0;owned\u{7}", "options": ["yes", "no \u{9b}1m"]}),
        ),
    ]);
    let id = place.detached(&brief, &["--role", "r"]);
    let watch = started(&place, &["task", "watch", &id]);
    let output = place.run(&["task", "wait", &id]);
    assert_eq!(output.status.code(), Some(5), "{}", said(&output));
    let shown = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(!raw_control(&shown), "{shown:?}");
    assert!(
        shown.contains("asks: Go on? \\u{1b}]0;owned\\u{7}"),
        "{shown}"
    );
    assert!(
        shown.contains("yes") && shown.contains("no \\u{9b}1m"),
        "{shown}"
    );
    // --json marks the question as the agent's, and holds no raw control character either.
    let output = place.run(&["task", &id, "--json"]);
    let json = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(!raw_control(&json), "{json:?}");
    let row: Value = serde_json::from_str(&json).expect("JSON");
    assert_eq!(row["from_agent"]["question"]["kind"], "ask", "{row}");
    assert_eq!(
        row["from_agent"]["question"]["text"], "Go on? \u{1b}]0;owned\u{7}",
        "{row}"
    );
    let output = place.run(&["task", &id, "--send", "yes"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    let reply = completed(&place, &id);
    assert!(reply.contains("reported"), "{reply}");
    assert!(reply.contains("attached as"), "{reply}");
    assert!(reply.trim_end().ends_with("yes"), "{reply}");
    let watched = watch.wait_with_output().expect("ends");
    assert_eq!(watched.status.code(), Some(0), "{}", said(&watched));
    let printed = String::from_utf8_lossy(&watched.stdout).into_owned();
    assert!(!raw_control(&printed), "{printed:?}");
    assert!(printed.contains("halfway \\u001b[2J there"), "{printed}");
    assert!(printed.contains("\"percent\":50"), "{printed}");
    assert!(
        printed.contains("out.txt") && printed.contains("the work"),
        "{printed}"
    );
    // An agent that takes an MCP server never has the bearer in its environment.
    assert_eq!(std::fs::read_to_string(&token_file).expect("kept"), "");
}

#[test]
fn a_run_agent_may_ask_max_asks_questions_and_one_more_is_refused() {
    let place = Place::new(&scripted_with(&["--mcp-http"], "max_asks = 1\n"));
    let ask = |question: &str| tool("ask", &serde_json::json!({"question": question}));
    let id = place.detached(&steps(&[ask("first?"), ask("second?")]), &["--role", "r"]);
    let output = place.run(&["task", "wait", &id]);
    assert_eq!(output.status.code(), Some(5), "{}", said(&output));
    let output = place.run(&["task", &id, "--send", "go ahead"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    let reply = completed(&place, &id);
    assert!(reply.contains("go ahead"), "{reply}");
    assert!(
        reply.contains("may ask 1 questions and has asked them"),
        "{reply}"
    );
}

#[test]
#[cfg_attr(
    not(feature = "test-clock"),
    ignore = "needs the test-clock feature (--all-features)"
)]
fn a_question_no_one_answers_in_ask_minutes_answers_itself() {
    let place = Place::new(&scripted_with(&["--mcp-http"], "ask_minutes = 2\n"));
    let id = place.detached(
        &tool("ask", &serde_json::json!({"question": "anyone?"})),
        &["--role", "r"],
    );
    reaches(&place, &id, "input_required");
    place.ahead(60);
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(place.tasks()[&id]["state"], "input_required");
    place.ahead(121);
    reaches(&place, &id, "completed");
    let reply = completed(&place, &id);
    assert!(
        reply.contains("no answer yet: the question stays open")
            && reply.contains("may still come and reach you as a prompt"),
        "{reply}"
    );
}

/// The row of run `id` as `task ID --json` shows it, once it lists a question its agent went on without.
fn went_on(place: &Place, id: &str) -> Value {
    let until = Instant::now() + Duration::from_secs(60);
    loop {
        let output = place.run(&["task", id, "--json"]);
        let row: Value = serde_json::from_slice(&output.stdout).expect("JSON");
        if row["from_agent"]["unanswered"][0]["id"] == "question-1" {
            return row;
        }
        assert!(Instant::now() < until, "run {id} lists no question: {row}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// The step that asks `question` and gives the call up `how` (`CallLeft` or `CallCancelled`) after a moment.
fn given_up(how: &str, question: &str) -> String {
    format!(
        "{how} 1500 {} ask {}",
        canoa::brand::TASK_SERVER,
        serde_json::json!({"question": question})
    )
}

#[test]
fn a_question_whose_call_ended_stays_listed_and_a_late_answer_is_the_agents_next_prompt_once() {
    for how in ["CallLeft", "CallCancelled"] {
        let place = Place::new(&scripted_with(&["--mcp-http"], ""));
        let brief = steps(&[given_up(how, "Which colour?"), "Pause 15000".to_owned()]);
        let id = place.detached(&brief, &["--role", "r"]);
        let row = went_on(&place, &id);
        assert_eq!(row["state"], "working", "{how}: {row}");
        assert_eq!(
            row["from_agent"]["unanswered"][0]["text"], "Which colour?",
            "{how}: {row}"
        );
        assert!(row["from_agent"].get("question").is_none(), "{how}: {row}");
        let shown = place.run(&["task", &id]);
        assert!(
            String::from_utf8_lossy(&shown.stdout)
                .contains("unanswered question-1 (the agent went on without it): Which colour?"),
            "{how}: {}",
            said(&shown)
        );
        let output = place.run(&["task", &id, "--send", "the blue one"]);
        assert_eq!(output.status.code(), Some(0), "{how}: {}", said(&output));
        let told = String::from_utf8_lossy(&output.stdout).into_owned();
        assert!(
            told.contains("went on without question-1") && !told.contains("answered"),
            "{how}: {told}"
        );
        let shown = place.run(&["task", &id]);
        assert!(
            !said(&shown).contains("unanswered question-1"),
            "{how}: {}",
            said(&shown)
        );
        let reply = completed(&place, &id);
        assert!(
            reply.contains("heard: You asked question-1") && reply.contains("> Which colour?"),
            "{how}: {reply}"
        );
        assert!(
            reply.contains("--- reply to your answer to question-1: the blue one\n"),
            "{how}: {reply}"
        );
        assert_eq!(
            reply.matches("says to it now:\nthe blue one").count(),
            1,
            "{how}: {reply}"
        );
    }
}

#[test]
#[cfg_attr(
    not(feature = "test-clock"),
    ignore = "needs the test-clock feature (--all-features)"
)]
fn a_question_whose_wait_passed_takes_a_late_option_once_and_says_so() {
    let place = Place::new(&scripted_with(&["--mcp-http"], "ask_minutes = 2\n"));
    let ask = tool(
        "ask",
        &serde_json::json!({"question": "Go on?", "options": ["yes", "no"]}),
    );
    let id = place.detached(&steps(&[ask, "Pause 20000".to_owned()]), &["--role", "r"]);
    reaches(&place, &id, "input_required");
    place.ahead(121);
    went_on(&place, &id);
    let output = place.run(&["task", &id, "--answer", "2", "--json"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    let taken: Value = serde_json::from_slice(&output.stdout).expect("JSON");
    assert_eq!(taken["late"], "question-1", "{taken}");
    assert_eq!(taken["queued"], true, "{taken}");
    assert_eq!(taken["option"]["name"], "no", "{taken}");
    assert!(taken.get("answered").is_none(), "{taken}");
    let again = place.run(&["task", &id, "--answer", "yes"]);
    assert_eq!(again.status.code(), Some(2), "{}", said(&again));
    let reply = completed(&place, &id);
    assert!(reply.contains("> Go on?"), "{reply}");
    assert!(reply.trim_end().ends_with("\nno"), "{reply}");
}

#[test]
fn an_answer_to_a_question_the_run_ended_without_starts_a_follow_up_that_quotes_it() {
    let place = remembering(&["--mcp-http"], "");
    let id = place.detached(&given_up("CallLeft", "Which colour?"), &["--role", "r"]);
    reaches(&place, &id, "completed");
    let next = followed(&place, &id, "the blue one");
    let reply = completed(&place, &next);
    assert!(
        reply.contains("> Which colour?") && reply.contains("the blue one"),
        "{reply}"
    );
}

#[test]
fn an_answer_given_after_a_long_wait_is_the_calls_result_once() {
    let place = Place::new(&scripted_with(&["--mcp-http"], ""));
    let ask = tool("ask", &serde_json::json!({"question": "Still there?"}));
    let id = place.detached(&ask, &["--role", "r"]);
    reaches(&place, &id, "input_required");
    // Past the time a call is answered whole, so the answer ends an event stream.
    std::thread::sleep(Duration::from_secs(12));
    assert_eq!(place.tasks()[&id]["state"], "input_required");
    let output = place.run(&["task", &id, "--send", "still here"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("answered question-1"),
        "{}",
        said(&output)
    );
    let reply = completed(&place, &id);
    assert_eq!(reply.trim_end(), "still here", "{reply}");
}

/// The step that asks `question` through a call the agent's program reports, which ends it as `how` says after `millis`.
fn asked(how: &str, millis: u32, question: &str) -> String {
    format!("Asked {how} {millis} {question}")
}

#[test]
fn a_question_whose_call_the_program_reports_failed_is_gone_on_without_though_its_connection_stays()
{
    let place = Place::new(&scripted_with(&["--mcp-http"], ""));
    let brief = steps(&[
        asked("left", 1500, "Which colour?"),
        "Pause 15000".to_owned(),
    ]);
    let id = place.detached(&brief, &["--role", "r"]);
    let row = went_on(&place, &id);
    assert_eq!(row["state"], "working", "{row}");
    let output = place.run(&["task", &id, "--send", "the blue one"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    let told = String::from_utf8_lossy(&output.stdout);
    assert!(
        told.contains("went on without question-1") && !told.contains("answered"),
        "{told}"
    );
    let reply = completed(&place, &id);
    assert!(
        reply.contains("heard: You asked question-1") && reply.contains("> Which colour?"),
        "{reply}"
    );
}

#[test]
fn an_answer_the_program_does_not_take_is_the_agents_next_prompt_and_is_said_so() {
    // The program says the call failed, or says nothing of its end before its turn does.
    for how in ["failed", "never"] {
        let place = Place::new(&scripted_with(&["--mcp-http"], ""));
        let id = place.detached(&asked(how, 500, "Which colour?"), &["--role", "r"]);
        reaches(&place, &id, "input_required");
        let output = place.run(&["task", &id, "--send", "the blue one"]);
        assert_eq!(output.status.code(), Some(0), "{how}: {}", said(&output));
        let told = String::from_utf8_lossy(&output.stdout);
        assert!(
            told.contains("went on without question-1") && !told.contains("answered"),
            "{how}: {told}"
        );
        let reply = completed(&place, &id);
        assert_eq!(
            reply.matches("says to it now:\nthe blue one").count(),
            1,
            "{how}: {reply}"
        );
    }
}

#[test]
fn an_answer_is_said_to_be_answered_only_once_the_agent_has_it() {
    // How long after the answer the program ends the call, what `--send` says by then, and whether the words come again.
    for (how, millis, mark, again) in [
        ("completed", 500, "answered", false),
        ("completed", 14_000, "on_its_way", false),
        ("never", 14_000, "on_its_way", true),
    ] {
        let place = Place::new(&scripted_with(&["--mcp-http"], ""));
        let id = place.detached(&asked(how, millis, "Which colour?"), &["--role", "r"]);
        reaches(&place, &id, "input_required");
        let output = place.run(&["task", &id, "--send", "the blue one", "--json"]);
        assert_eq!(output.status.code(), Some(0), "{how}: {}", said(&output));
        let taken: Value = serde_json::from_slice(&output.stdout).expect("JSON");
        assert_eq!(taken[mark], "question-1", "{how} {millis}: {taken}");
        assert_eq!(
            taken.get("answered").is_some(),
            mark == "answered",
            "{how} {millis}: {taken}"
        );
        let reply = completed(&place, &id);
        assert!(reply.contains("the blue one"), "{how} {millis}: {reply}");
        assert_eq!(
            reply.contains("heard: You asked question-1"),
            again,
            "{how} {millis}: {reply}"
        );
    }
}

#[test]
fn an_option_for_a_question_the_run_ended_without_starts_a_follow_up_that_quotes_it() {
    let place = remembering(&["--mcp-http"], "");
    let ask = format!(
        "CallLeft 1500 {} ask {}",
        canoa::brand::TASK_SERVER,
        serde_json::json!({"question": "Which colour?", "options": ["blue", "red"]})
    );
    let id = place.detached(&ask, &["--role", "r"]);
    reaches(&place, &id, "completed");
    let output = place.run(&["task", &id, "--answer", "red"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("ended without an answer to question-1"),
        "{}",
        said(&output)
    );
    let next = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    let reply = completed(&place, &next);
    assert!(
        reply.contains("> Which colour?") && reply.contains("says to it now:\nred"),
        "{reply}"
    );
}

#[test]
#[cfg_attr(
    not(feature = "test-clock"),
    ignore = "needs the test-clock feature (--all-features)"
)]
fn a_permission_that_timed_out_takes_a_late_answer_as_the_agents_next_prompt() {
    let place = Place::new(&scripted());
    let brief = steps(&["Permission".to_owned(), "Pause 20000".to_owned()]);
    let id = place.detached(&brief, &["--role", "r"]);
    reaches(&place, &id, "input_required");
    place.ahead(15 * 60 + 1);
    let row = went_on(&place, &id);
    assert_eq!(
        row["from_agent"]["unanswered"][0]["kind"], "permission",
        "{row}"
    );
    let output = place.run(&["task", &id, "--answer", "yes"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("went on without question-1"),
        "{}",
        said(&output)
    );
    let reply = completed(&place, &id);
    assert!(
        reply.contains("heard: Your request question-1 for permission was refused")
            && reply.contains("says to it now:\nyes"),
        "{reply}"
    );
}

#[test]
fn attach_takes_a_file_inside_the_folder_and_refuses_a_folder_one_past_the_limit_and_one_outside() {
    let place = Place::new(&scripted_with(&["--mcp-http"], "attach_bytes = 16\n"));
    let work = place.work();
    std::fs::create_dir_all(work.join("sub")).expect("made");
    std::fs::write(work.join("small.txt"), "fits").expect("written");
    std::fs::write(work.join("big.txt"), "seventeen bytes!!").expect("written");
    let outside = place.home().join("secret.txt");
    std::fs::write(&outside, "not the agent's").expect("written");
    let mut each = vec![
        tool("attach", &serde_json::json!({"path": "small.txt"})),
        tool("attach", &serde_json::json!({"path": "sub"})),
        tool("attach", &serde_json::json!({"path": "big.txt"})),
        tool("attach", &serde_json::json!({"text": "seventeen bytes!!"})),
        tool(
            "attach",
            &serde_json::json!({"path": outside.to_string_lossy()}),
        ),
        tool(
            "attach",
            &serde_json::json!({"text": "short", "name": "result"}),
        ),
    ];
    // A link inside the folder that leads out of it; Windows makes one only with Developer Mode or elevated, and says so here.
    #[cfg(unix)]
    let linked = std::os::unix::fs::symlink(&outside, work.join("leak.txt")).is_ok();
    #[cfg(windows)]
    let linked = std::os::windows::fs::symlink_file(&outside, work.join("leak.txt")).is_ok();
    if linked {
        each.push(tool("attach", &serde_json::json!({"path": "leak.txt"})));
    } else {
        eprintln!(
            "no link was made (Windows: Developer Mode or elevated): the link that leads out is not tried"
        );
    }
    let id = place.detached(&steps(&each), &["--role", "r"]);
    let reply = completed(&place, &id);
    let lines: Vec<&str> = reply.lines().collect();
    assert!(lines[0].contains("attached as"), "{reply}");
    assert!(
        lines[1].starts_with("error:") && lines[1].contains("folder"),
        "{reply}"
    );
    assert!(lines[2].contains("more than 16 (attach_bytes)"), "{reply}");
    assert!(
        lines[3].contains("at most 16 bytes (attach_bytes)"),
        "{reply}"
    );
    assert!(lines[4].contains("outside the task's folder"), "{reply}");
    assert!(
        lines[5].contains("the name result is the task's reply"),
        "{reply}"
    );
    if linked {
        assert!(lines[6].contains("outside the task's folder"), "{reply}");
    }
    let output = place.run(&["task", &id, "--json"]);
    let row: Value = serde_json::from_slice(&output.stdout).expect("JSON");
    let names = row["from_agent"]["artifacts"].to_string();
    assert!(
        names.contains("small.txt") && !names.contains("secret"),
        "{row}"
    );
    assert!(!every_file(&place.home().join("runs")).contains("not the agent's"));
}

#[test]
fn an_ended_run_shows_its_reply_and_what_it_attached_and_its_task_is_json() {
    let place = Place::new(&scripted());
    let sub = place.work().join("sub");
    std::fs::create_dir_all(&sub).expect("made");
    std::fs::write(sub.join("notes.txt"), "kept in the file").expect("written");
    let long = format!("{}END", "a".repeat(4100));
    let brief = steps(&[
        tool(
            "attach",
            &serde_json::json!({"text": "Updated 25 records.", "name": "Audit"}),
        ),
        tool("attach", &serde_json::json!({"path": "sub/notes.txt"})),
        tool("attach", &serde_json::json!({"text": long})),
        tool("attach", &serde_json::json!({"text": "short"})),
    ]);
    let id = place.detached(&brief, &["--role", "r"]);
    completed(&place, &id);

    let printed = |args: &[&str]| {
        let output = place.run(args);
        assert_eq!(output.status.code(), Some(0), "{}", said(&output));
        String::from_utf8(output.stdout).expect("UTF-8")
    };
    let shown = printed(&["task", &id]);
    assert!(shown.starts_with(&id), "{shown}");
    // A wait that ends at the run's end needs no second call.
    assert_eq!(printed(&["task", "wait", &id]), shown);
    assert_eq!(printed(&["task", &id, "--wait"]), shown);
    assert!(shown.contains("attached as attached-1"), "{shown}");
    assert!(
        shown.contains("--- attached-1: Audit\nUpdated 25 records.\n"),
        "{shown}"
    );
    let file = shown
        .lines()
        .find_map(|line| line.strip_prefix("--- attached-2: notes.txt (file: "))
        .and_then(|rest| rest.strip_suffix(')'))
        .unwrap_or_else(|| panic!("no file in: {shown}"));
    assert_eq!(
        std::fs::read_to_string(file).expect("the file named"),
        "kept in the file"
    );
    assert!(!shown.contains("kept in the file"), "{shown}");
    let rest = format!(
        "[4000 of 4103 characters; all of it: {} task {id} --artifact attached-3]",
        canoa::brand::PROGRAM
    );
    assert!(shown.contains(&rest) && !shown.contains("END"), "{shown}");

    assert_eq!(
        printed(&["task", &id, "--artifact", "attached-3"]).trim(),
        long
    );
    assert_eq!(
        printed(&["task", &id, "--artifact", "Audit"]).trim(),
        "Updated 25 records."
    );
    assert!(printed(&["task", &id, "--artifact", "result"]).starts_with("attached as"));
    for (wanted, why) in [
        ("note", "attached-3, attached-4"),
        ("nothing", "no artifact"),
    ] {
        let output = place.run(&["task", &id, "--artifact", wanted]);
        assert_eq!(output.status.code(), Some(2), "{}", said(&output));
        assert!(said(&output).contains(why), "{}", said(&output));
    }

    let row: Value = serde_json::from_str(&printed(&["task", &id, "--json"])).expect("JSON");
    assert_eq!(row["task"]["artifacts"][0]["name"], "Audit", "{row}");
    assert_eq!(
        row["task"]["artifacts"][1]["metadata"]["path"], "sub/notes.txt",
        "{row}"
    );
    let reply = row["reply"].as_str().expect("a reply");
    assert!(reply.starts_with("attached as"), "{row}");
    assert!(row["from_agent"]["reply"].is_null(), "{row}");
}

/// Through `task attach`'s command line and the task tools, into the record, and out of a pipe as UTF-8.
#[test]
fn text_outside_ascii_comes_back_as_it_was_given_on_a_pipe() {
    let place = Place::new(&scripted_with(&["--no-mcp"], ""));
    let (name, text) = ("Cierre — evidencia", "La sesión — año 2026");
    let words = [
        super::support::host_binary(),
        "task",
        "attach",
        "--name",
        name,
        "--text",
        text,
    ];
    let brief = steps(&[format!(
        "Run {}",
        serde_json::to_string(&words).expect("JSON")
    )]);
    let id = place.detached(&brief, &["--role", "r"]);
    completed(&place, &id);

    let printed = |args: &[&str]| {
        let output = place.run(args);
        assert_eq!(output.status.code(), Some(0), "{}", said(&output));
        String::from_utf8(output.stdout).expect("UTF-8")
    };
    let shown = printed(&["task", &id]);
    assert!(
        shown.contains(&format!("--- attached-1: {name}\n{text}\n")),
        "{shown}"
    );
    assert_eq!(printed(&["task", &id, "--artifact", name]).trim_end(), text);
    let row: Value = serde_json::from_str(&printed(&["task", &id, "--json"])).expect("JSON");
    let kept = &row["task"]["artifacts"][0];
    assert_eq!(kept["name"], name, "{row}");
    assert_eq!(kept["parts"][0]["text"], text, "{row}");
    let record = every_file(&place.home().join("runs"));
    assert!(record.contains(name) && record.contains(text));
}

#[test]
fn an_agent_that_takes_no_mcp_server_reports_asks_and_attaches_from_its_shell_and_only_it_has_the_bearer()
 {
    let place = Place::new(&scripted_with(&["--no-mcp"], ""));
    std::fs::write(place.work().join("out.txt"), "the work").expect("written");
    let token_file = place.work().join("token.txt");
    let program = super::support::host_binary();
    let run = |args: &[&str]| {
        let mut words = vec![program];
        words.extend_from_slice(args);
        format!("Run {}", serde_json::to_string(&words).expect("JSON"))
    };
    let out = place.work().join("out.txt");
    let brief = steps(&[
        format!(
            "EnvTo {} {}",
            canoa::brand::TASK_TOKEN,
            token_file.display()
        ),
        run(&["task", "report", "halfway", "--percent", "50"]),
        run(&["task", "attach", &out.to_string_lossy()]),
        run(&["task", "ask", "Go on?", "--option", "yes", "--option", "no"]),
    ]);
    let id = place.detached(&brief, &["--role", "r"]);
    let watch = started(&place, &["task", "watch", &id]);
    let output = place.run(&["task", "wait", &id]);
    assert_eq!(output.status.code(), Some(5), "{}", said(&output));
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("asks: Go on?"),
        "{}",
        said(&output)
    );
    let output = place.run(&["task", &id, "--send", "yes"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    let reply = completed(&place, &id);
    assert!(reply.contains("exit 0: reported"), "{reply}");
    assert!(reply.contains("exit 0: attached as"), "{reply}");
    assert!(reply.trim_end().ends_with("exit 0: yes"), "{reply}");
    let watched = watch.wait_with_output().expect("ends");
    let printed = String::from_utf8_lossy(&watched.stdout).into_owned();
    assert!(
        printed.contains("halfway") && printed.contains("the work"),
        "{printed}"
    );
    // The bearer was in this agent's environment, and nowhere a person or a log can read it.
    let token = std::fs::read_to_string(&token_file).expect("kept");
    assert!(token.len() >= 32, "{token:?}");
    for args in [
        vec!["tasks", "--json", "--all"],
        vec!["task", id.as_str(), "--json"],
    ] {
        let output = place.run(&args);
        assert!(!said(&output).contains(&token), "{args:?}");
    }
    assert!(
        !every_file(&place.home()).contains(&token),
        "the home holds the bearer"
    );
    assert!(!said(&watched).contains(&token), "watch printed the bearer");
    // Outside a run's agent, the shell form says what it is for.
    let output = place.run(&["task", "report", "nobody hears"]);
    assert_eq!(output.status.code(), Some(2), "{}", said(&output));
    assert!(
        said(&output).contains(canoa::brand::TASK_URL),
        "{}",
        said(&output)
    );
}

#[test]
fn what_an_answer_said_reaches_the_agent_and_is_left_out_of_the_runs_record() {
    let place = Place::new(&scripted_with(&["--mcp-http"], ""));
    let ask = format!(
        "CallOnQuiet {} ask {}",
        canoa::brand::TASK_SERVER,
        serde_json::json!({"question": "Which one?"})
    );
    // The agent goes on for a while once answered, so a watch started then follows a live task.
    let id = place.detached(&steps(&[ask, "Pause 3000".to_owned()]), &["--role", "r"]);
    let output = place.run(&["task", "wait", &id]);
    assert_eq!(output.status.code(), Some(5), "{}", said(&output));
    let watch = started(&place, &["task", "watch", &id]);
    let output = place.run(&["task", &id, "--send", "the zebra-coloured one"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    let late = started(&place, &["task", "watch", &id]);
    assert!(completed(&place, &id).contains("called"));
    // The answer goes to the runner as a message it hands the agent, never into the task (neither its history nor a status):
    // `watch` prints the task's A2A events as JSON lines (its only form), the first being the whole task with its history, and
    // `--json` its row, and none holds it, a watch started after the answer included.
    for watch in [watch, late] {
        let watched = watch.wait_with_output().expect("ends");
        assert_eq!(watched.status.code(), Some(0), "{}", said(&watched));
        assert!(
            !said(&watched).contains("zebra-coloured"),
            "{}",
            said(&watched)
        );
    }
    let output = place.run(&["task", &id, "--json"]);
    assert!(
        !said(&output).contains("zebra-coloured"),
        "{}",
        said(&output)
    );
    let record = every_file(&place.home());
    assert!(
        record.contains("called"),
        "the reply is in the run's record"
    );
    assert!(
        !record.contains("zebra-coloured"),
        "the answer is in the run's record"
    );
}

/// The scripted agent of [`scripted_with`] with `args`, whose conversations are kept in a file of the place's own, so the agent
/// a follow-up's runner starts loads the session the earlier one had.
fn remembering(args: &[&str], role: &str) -> Place {
    let place = Place::new("");
    let state = format!("--state={}", place.scratch.0.join("agent.json").display());
    let mut given = vec![state.as_str()];
    given.extend_from_slice(args);
    std::fs::write(place.config(), scripted_with(&given, role)).expect("written");
    place
}

/// `canoa task ID --send TEXT` to a run that ended: the follow-up's id.
fn followed(place: &Place, id: &str, text: &str) -> String {
    let output = place.run(&["task", id, "--send", text]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    let next = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    assert!(
        !next.is_empty() && next != id && !next.contains(char::is_whitespace),
        "{}",
        said(&output)
    );
    next
}

#[test]
fn a_follow_up_on_a_finished_run_goes_on_with_its_session_and_a_second_is_sent_to_the_first() {
    let place = remembering(&[], "");
    let id = place.detached("Say first", &["--role", "r"]);
    assert_eq!(completed(&place, &id).trim(), "first");
    let next = followed(&place, &id, "Earlier");
    let reply = completed(&place, &next);
    assert!(reply.contains("earlier: Say first"), "{reply}");
    let rows = place.tasks();
    let (earlier, later) = (&rows[&id], &rows[&next]);
    assert!(earlier["context_id"].is_string(), "{earlier}");
    assert_eq!(later["context_id"], earlier["context_id"]);
    assert_eq!(later["session_id"], earlier["session_id"]);
    assert_eq!(later["follows"], id.as_str());
    assert_eq!(earlier["followed_by"], next.as_str());
    // A run is followed up once: words to it again are sent to its follow-up.
    let output = place.run(&["task", &id, "--send", "Earlier"]);
    assert_eq!(output.status.code(), Some(2), "{}", said(&output));
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains(&format!("already followed up by run {next}")),
        "{}",
        said(&output)
    );
}

#[test]
fn two_follow_ups_sent_at_once_to_one_ended_run_start_one_run() {
    let place = remembering(&[], "");
    let id = place.detached("Say first", &["--role", "r"]);
    assert_eq!(completed(&place, &id).trim(), "first");
    let one = started(&place, &["task", &id, "--send", "Say one"]);
    let two = started(&place, &["task", &id, "--send", "Say two"]);
    let outputs = [
        one.wait_with_output().expect("ends"),
        two.wait_with_output().expect("ends"),
    ];
    let mut codes: Vec<Option<i32>> = outputs.iter().map(|output| output.status.code()).collect();
    codes.sort_unstable();
    assert_eq!(
        codes,
        [Some(0), Some(2)],
        "{}\n{}",
        said(&outputs[0]),
        said(&outputs[1])
    );
    let rows = place.tasks();
    let follow_ups: Vec<&String> = rows
        .iter()
        .filter(|(_, row)| row["follows"] == id.as_str())
        .map(|(next, _)| next)
        .collect();
    assert_eq!(follow_ups.len(), 1, "{rows:?}");
    let reply = completed(&place, follow_ups[0]);
    assert!(reply.trim() == "one" || reply.trim() == "two", "{reply}");
}

#[test]
fn a_follow_up_on_a_run_whose_runner_was_killed_goes_on_with_its_session() {
    let place = remembering(&[], "");
    let first = place.detached("Say first", &["--role", "r"]);
    assert_eq!(completed(&place, &first).trim(), "first");
    // A follow-up that waits, whose runner is killed: the run is lost, and the session goes on from it all the same.
    let id = followed(&place, &first, "Wait");
    let until = Instant::now() + Duration::from_secs(60);
    let row = loop {
        let row = place.tasks().remove(&id).unwrap_or_default();
        if row["state"] == "working" && row["session_id"].is_string() {
            break row;
        }
        assert!(
            Instant::now() < until,
            "run {id} never worked in a session: {row}"
        );
        std::thread::sleep(Duration::from_millis(100));
    };
    let pid = u32::try_from(row["pid"].as_u64().expect("the runner's pid")).expect("a pid");
    super::kill(pid);
    let output = place.run(&["task", &id, "--wait", "--timeout", "40"]);
    assert_eq!(output.status.code(), Some(3), "{}", said(&output));
    let next = followed(&place, &id, "Earlier");
    let reply = completed(&place, &next);
    assert!(reply.contains("earlier: Say first"), "{reply}");
    assert_eq!(place.tasks()[&next]["session_id"], row["session_id"]);
}

#[test]
fn a_follow_up_whose_login_is_full_goes_to_another_member_and_with_none_is_refused_leaving_no_run()
{
    let place = Place::new("");
    let state = format!("--state={}", place.scratch.0.join("agent.json").display());
    let program =
        super::support::quoted(&super::support::example("stdio_agent", false).to_string_lossy());
    let mut config = String::new();
    for name in ["ana", "bea"] {
        config.push_str(&format!(
            "[host.agents.{name}]\nprogram = {program}\nargs = [\"--scripted\", {}, \"--modes=default,bypassPermissions\"]\n\
             listen = \"127.0.0.1:0\"\n\n",
            super::support::quoted(&state)
        ));
    }
    config.push_str(
        "[host.roles.r]\nstrategy = [\"priority\"]\nmembers = [{ agent = \"ana\", priority = 2, max_concurrent = 1 }, \
         { agent = \"bea\", priority = 1, max_concurrent = 1 }]\n",
    );
    std::fs::write(place.config(), config).expect("written");
    let id = place.detached("Say first", &["--role", "r"]);
    assert_eq!(completed(&place, &id).trim(), "first");
    assert_eq!(place.tasks()[&id]["agent"], "ana");
    // Two other runs of the role take ana's one seat and bea's.
    let ana = place.detached("Wait", &["--role", "r"]);
    reaches(&place, &ana, "working");
    let bea = place.detached("Wait", &["--role", "r"]);
    reaches(&place, &bea, "working");
    assert_eq!(place.tasks()[&bea]["agent"], "bea");
    let output = place.run(&["task", &id, "--send", "Earlier"]);
    assert_eq!(
        output.status.code(),
        Some(4),
        "{}\n{:#?}",
        said(&output),
        place.tasks()
    );
    let why = said(&output);
    assert!(
        why.contains("was not followed up") && why.contains("ana"),
        "{why}"
    );
    // The refused try is no run, and the first run is followed by none.
    let rows = place.tasks();
    assert_eq!(rows.len(), 3, "{rows:?}");
    assert_eq!(rows[&id]["followed_by"], Value::Null, "{rows:?}");
    // Once bea has room the words go on there, ana's seat still taken. The stopped run's seat is given back as its runner ends,
    // which may come just after its row said it was canceled.
    let output = place.run(&["task", &bea, "--stop"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    let until = Instant::now() + Duration::from_secs(60);
    let next = loop {
        let output = place.run(&["task", &id, "--send", "Earlier"]);
        if output.status.code() == Some(4) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(500));
            continue;
        }
        assert_eq!(output.status.code(), Some(0), "{}", said(&output));
        break String::from_utf8_lossy(&output.stdout).trim().to_owned();
    };
    completed(&place, &next);
    let rows = place.tasks();
    assert_eq!(rows[&next]["agent"], "bea");
    assert_eq!(rows[&id]["followed_by"], next.as_str());
    let output = place.run(&["task", &ana, "--stop"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
}

#[test]
fn a_follow_up_sent_from_a_run_at_max_depth_ends_with_2_naming_it() {
    let place = remembering(&[], "");
    let first = place.detached("Say first", &["--role", "r"]);
    assert_eq!(completed(&place, &first).trim(), "first");
    let program = super::support::host_binary();
    let work = place.work();
    let deepest = work.join("deepest.txt");
    let send = [program, "task", first.as_str(), "--send", "Say deeper"];
    std::fs::write(
        &deepest,
        format!("Run {}", serde_json::to_string(&send).expect("JSON")),
    )
    .expect("written");
    let start = [
        program,
        "run",
        "--role",
        "r",
        "--cwd",
        work.to_str().expect("text"),
        "--brief",
        deepest.to_str().expect("text"),
    ];
    // A person's run (1 deep) starts one from its agent (2 deep, the default max_depth), whose agent sends to a run that ended:
    // the follow-up would be 3 deep, whatever depth the run it follows was.
    let id = place.detached(
        &format!("Run {}", serde_json::to_string(&start).expect("JSON")),
        &["--role", "r"],
    );
    let reply = completed(&place, &id);
    assert!(reply.contains("exit 0: exit 2:"), "{reply}");
    assert!(reply.contains("max_depth is 2"), "{reply}");
    let rows = place.tasks();
    assert!(rows[&first]["followed_by"].is_null(), "{rows:?}");
    assert!(
        rows.values().all(|row| row["follows"].is_null()),
        "{rows:?}"
    );
}

#[test]
fn a_follow_up_goes_on_under_the_canoa_cfg_its_run_was_started_with_and_starts_nothing_once_it_is_gone()
 {
    let place = remembering(&[], "");
    // Another file, whose only role the place's own canoa.cfg, which every command here is given, does not have.
    let other = place.scratch.0.join("other.cfg");
    let text = std::fs::read_to_string(place.config()).expect("read");
    std::fs::write(
        &other,
        text.replace("[host.roles.r]", "[host.roles.elsewhere]"),
    )
    .expect("written");
    let other_name = other.to_str().expect("text");
    let id = place.detached(
        "Say first",
        &["--config", other_name, "--role", "elsewhere"],
    );
    assert_eq!(completed(&place, &id).trim(), "first");
    let next = followed(&place, &id, "Earlier");
    let reply = completed(&place, &next);
    assert!(reply.contains("earlier: Say first"), "{reply}");
    assert_eq!(place.tasks()[&next]["role"], "elsewhere");
    // Once the file is gone, a follow-up says so and starts nothing.
    std::fs::remove_file(&other).expect("removed");
    let output = place.run(&["task", &next, "--send", "Earlier"]);
    assert_eq!(output.status.code(), Some(2), "{}", said(&output));
    let why = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(why.contains("other.cfg") && why.contains("gone"), "{why}");
    assert!(place.tasks()[&next]["followed_by"].is_null());
}

#[test]
fn a_report_beside_a_waiting_question_leaves_the_question_waiting_and_reaches_watch() {
    let place = Place::new(&scripted_with(&["--mcp-http"], ""));
    // The agent asks, and reports from another call of its own while the question waits.
    let brief = format!(
        "Together {} || Steps Pause 1500 ;; {}",
        tool(
            "ask",
            &serde_json::json!({"question": "Go on?", "options": ["yes", "no"]})
        ),
        tool("report", &serde_json::json!({"text": "still looking"})),
    );
    let id = place.detached(&brief, &["--role", "r"]);
    let watch = started(&place, &["task", "watch", &id]);
    let until = Instant::now() + Duration::from_secs(60);
    let row = loop {
        let row = place.tasks().remove(&id).unwrap_or_default();
        if row["task"].to_string().contains("still looking") {
            break row;
        }
        assert!(Instant::now() < until, "run {id} never reported: {row}");
        std::thread::sleep(Duration::from_millis(100));
    };
    assert_eq!(row["state"], "input_required", "{row}");
    assert_eq!(row["from_agent"]["question"]["text"], "Go on?", "{row}");
    let output = place.run(&["task", &id]);
    assert_eq!(output.status.code(), Some(5), "{}", said(&output));
    assert!(said(&output).contains("asks: Go on?"), "{}", said(&output));
    let output = place.run(&["task", &id, "--answer", "yes"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    assert!(said(&output).contains("answered"), "{}", said(&output));
    let reply = completed(&place, &id);
    assert!(
        reply.contains("reported") && reply.contains("yes"),
        "{reply}"
    );
    let watched = watch.wait_with_output().expect("ends");
    assert!(
        said(&watched).contains("still looking"),
        "{}",
        said(&watched)
    );
}

#[test]
#[cfg_attr(
    not(feature = "test-clock"),
    ignore = "needs the test-clock feature (--all-features)"
)]
fn a_permission_asked_while_a_question_waits_takes_its_turn_and_its_15_minutes_start_then() {
    let place = Place::new(&scripted_with(&["--mcp-http"], ""));
    let brief = format!(
        "Together {} || Steps Pause 1000 ;; Permission",
        tool("ask", &serde_json::json!({"question": "Which one?"}))
    );
    let id = place.detached(&brief, &["--role", "r"]);
    let output = place.run(&["task", "wait", &id]);
    assert_eq!(output.status.code(), Some(5), "{}", said(&output));
    assert!(
        said(&output).contains("asks: Which one?"),
        "{}",
        said(&output)
    );
    // The permission's tool call came while the question waited.
    let until = Instant::now() + Duration::from_secs(60);
    loop {
        let row = place.tasks().remove(&id).unwrap_or_default();
        if row["last_kind"] == "tool_call" {
            break;
        }
        assert!(
            Instant::now() < until,
            "run {id} never asked its permission: {row}"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    // Twenty minutes pass while it waits its turn, which count for nothing of its own 15.
    place.ahead(20 * 60);
    std::thread::sleep(Duration::from_secs(1));
    let output = place.run(&["task", &id, "--send", "the left one"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    let output = place.run(&["task", "wait", &id]);
    assert_eq!(output.status.code(), Some(5), "{}", said(&output));
    assert!(said(&output).contains("asks: marker"), "{}", said(&output));
    place.ahead((20 + 14) * 60);
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(place.tasks()[&id]["state"], "input_required");
    let output = place.run(&["task", &id, "--answer", "yes"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    let reply = completed(&place, &id);
    assert!(
        reply.contains("the left one") && reply.contains("allowed"),
        "{reply}"
    );
}

/// Bytes the process `pid` has written so far, as Linux counts them (`wchar` of `/proc/PID/io`), and the clock ticks of processor
/// time it has used (`utime` and `stime` of `/proc/PID/stat`).
#[cfg(target_os = "linux")]
fn spent_by(pid: u64) -> (u64, u64) {
    let io = std::fs::read_to_string(format!("/proc/{pid}/io")).expect("its counts");
    let written = io
        .lines()
        .find_map(|line| line.strip_prefix("wchar:"))
        .and_then(|count| count.trim().parse().ok())
        .expect("wchar");
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).expect("its times");
    let after_name = stat.rsplit_once(')').expect("a name").1;
    let fields: Vec<u64> = after_name
        .split_whitespace()
        .skip(1)
        .map(|field| field.parse().unwrap_or(0))
        .collect();
    (written, fields[10] + fields[11])
}

/// A run whose agent attached a file of `size` bytes, then does what `then` says.
fn attached_large(size: usize, then: &[&str]) -> (Place, String) {
    let place = Place::new(&scripted_with(
        &["--mcp-http"],
        &format!("attach_bytes = {}\n", 4 * 1024 * 1024),
    ));
    std::fs::write(place.work().join("big.txt"), "x".repeat(size)).expect("written");
    let mut each = vec![tool("attach", &serde_json::json!({"path": "big.txt"}))];
    each.extend(then.iter().map(|step| (*step).to_owned()));
    let id = place.detached(&steps(&each), &["--role", "r"]);
    let until = Instant::now() + Duration::from_secs(60);
    loop {
        let row = place.tasks().remove(&id).unwrap_or_default();
        if row["from_agent"]["artifacts"]
            .to_string()
            .contains("big.txt")
        {
            break;
        }
        assert!(Instant::now() < until, "run {id} never attached: {row}");
        std::thread::sleep(Duration::from_millis(100));
    }
    (place, id)
}

#[test]
fn a_run_holding_a_large_artifact_is_stopped_and_the_stop_is_told_so() {
    let (place, id) = attached_large(4 * 1024 * 1024 - 1024, &["Wait"]);
    // The answer to the stop is the whole task: the runner lets it reach the caller before it ends.
    let output = place.run(&["task", &id, "--stop"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    assert_eq!(place.tasks()[&id]["state"], "canceled");
}

#[cfg(target_os = "linux")]
#[test]
fn an_agent_streaming_beside_a_large_artifact_has_its_runner_write_little() {
    let (place, id) = attached_large(4 * 1024 * 1024 - 1024, &["Stream 5", "Pause 4000"]);
    let pid = place.tasks()[&id]["pid"]
        .as_u64()
        .expect("the runner's pid");
    let (written, ticks) = spent_by(pid);
    // The agent streams, then sends nothing: the wait ends as idle once it stopped.
    let output = place.run(&["task", "wait", &id, "--idle", "2", "--timeout", "60"]);
    assert_eq!(output.status.code(), Some(8), "{}", said(&output));
    let (written_after, ticks_after) = spent_by(pid);
    let (written, ticks) = (written_after - written, ticks_after - ticks);
    // While only the agent's updates change, the runner writes their two columns, at most once a second, never the whole row
    // with its task and the artifact: a runner that put the row at each update it saw, five times a second, wrote 136 to
    // 169 KB here.
    println!(
        "while its agent streamed, the runner wrote {written} bytes and used {ticks} clock ticks of processor time"
    );
    assert!(
        written < 96 * 1024,
        "the runner wrote {written} bytes while its agent streamed"
    );
    completed(&place, &id);
}

#[test]
fn a_run_started_from_a_run_at_max_depth_ends_with_2_naming_it() {
    let place = Place::new(&scripted());
    let program = super::support::host_binary();
    let work = place.work();
    let started_from = |brief: &std::path::Path| {
        let words = [
            program,
            "run",
            "--role",
            "r",
            "--cwd",
            work.to_str().expect("text"),
            "--brief",
            brief.to_str().expect("text"),
        ];
        format!("Run {}", serde_json::to_string(&words).expect("JSON"))
    };
    let (middle, last) = (work.join("middle.txt"), work.join("last.txt"));
    std::fs::write(&last, "Say deepest").expect("written");
    std::fs::write(&middle, started_from(&last)).expect("written");
    // A person's run (1 deep) starts one from its agent (2 deep, the default max_depth), whose agent's run would be 3 deep.
    let id = place.detached(&started_from(&middle), &["--role", "r"]);
    let reply = completed(&place, &id);
    assert!(reply.contains("exit 0: exit 2:"), "{reply}");
    assert!(reply.contains("max_depth is 2"), "{reply}");
    assert!(!reply.contains("deepest"), "{reply}");
    let mut depths: Vec<i64> = place
        .tasks()
        .values()
        .filter_map(|row| row["depth"].as_i64())
        .collect();
    depths.sort_unstable();
    assert_eq!(depths, [1, 2]);
}

/// Words sent while a run's turn goes on come back in the answer of its agent's next `report` or `attach`, and are then no
/// prompt of their own.
#[test]
fn words_sent_during_a_turn_come_back_with_the_next_report_or_attach() {
    let place = Place::new(&scripted());
    for call in [
        tool("report", &serde_json::json!({"text": "halfway"})),
        tool(
            "attach",
            &serde_json::json!({"text": "a note", "name": "note"}),
        ),
    ] {
        // A permission holds the turn open while the words are sent.
        let brief = steps(&["Permission".to_owned(), call]);
        let id = place.detached(&brief, &["--role", "r"]);
        let output = place.run(&["task", &id, "--wait", "--timeout", "90"]);
        assert_eq!(output.status.code(), Some(5), "{}", said(&output));
        let output = place.run(&["task", &id, "--send", "Say also the tests"]);
        assert_eq!(output.status.code(), Some(0), "{}", said(&output));
        let sent = String::from_utf8_lossy(&output.stdout);
        assert!(sent.contains("next report or attach"), "{sent}");
        let output = place.run(&["task", &id, "--send", "Say and the docs", "--json"]);
        assert_eq!(output.status.code(), Some(0), "{}", said(&output));
        let sent: Value = serde_json::from_slice(&output.stdout).expect("what was taken");
        assert_eq!(sent["with_report"], true, "{sent}");
        let output = place.run(&["task", &id, "--answer", "yes"]);
        assert_eq!(output.status.code(), Some(0), "{}", said(&output));
        let reply = completed(&place, &id);
        for words in ["Say also the tests", "Say and the docs"] {
            let carried = format!("The one who started you says: {words}");
            assert!(reply.contains(&carried), "{reply}");
        }
    }
}

/// An agent that takes words in its running turn is given them there, once; one that does not take them, or refuses them,
/// is given them as its next prompt.
#[test]
fn words_sent_during_a_turn_reach_an_agent_that_is_steered_in_it() {
    for how in ["now", "not", "refuse"] {
        let place = Place::new(&scripted_with(&[&format!("--steers={how}")], ""));
        // A permission holds the turn open while the words are sent.
        let id = place.detached(&steps(&["Permission".to_owned()]), &["--role", "r"]);
        let output = place.run(&["task", &id, "--wait", "--timeout", "90"]);
        assert_eq!(output.status.code(), Some(5), "{}", said(&output));
        let output = place.run(&["task", &id, "--send", "Say also the tests"]);
        assert_eq!(output.status.code(), Some(0), "{}", said(&output));
        let output = place.run(&["task", &id, "--answer", "yes"]);
        assert_eq!(output.status.code(), Some(0), "{}", said(&output));
        let reply = completed(&place, &id);
        if how == "now" {
            assert_eq!(
                reply.matches("steered: Say also the tests").count(),
                1,
                "{reply}"
            );
            assert!(!reply.contains("reply to:"), "{reply}");
        } else {
            let own = "--- reply to: Say also the tests\nalso the tests";
            assert_eq!(reply.matches(own).count(), 1, "{how}: {reply}");
            assert!(!reply.contains("steered:"), "{how}: {reply}");
        }
    }
}

/// A send that was not answered is sent again: the words that still wait are given to the agent once, and the second send
/// says so.
#[test]
fn words_sent_again_while_they_wait_are_given_once() {
    let place = Place::new(&scripted());
    // A permission holds the turn open while the words are sent.
    let report = tool("report", &serde_json::json!({"text": "halfway"}));
    let brief = steps(&["Permission".to_owned(), report]);
    let id = place.detached(&brief, &["--role", "r"]);
    let output = place.run(&["task", &id, "--wait", "--timeout", "90"]);
    assert_eq!(output.status.code(), Some(5), "{}", said(&output));
    let output = place.run(&["task", &id, "--send", "Say also the tests", "--json"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    let sent: Value = serde_json::from_slice(&output.stdout).expect("what was taken");
    assert_eq!(sent.get("already"), None, "{sent}");
    let output = place.run(&["task", &id, "--send", "Say also the tests"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    let again = String::from_utf8_lossy(&output.stdout);
    assert!(again.contains("already wait"), "{again}");
    let output = place.run(&["task", &id, "--send", "Say also the tests", "--json"]);
    let sent: Value = serde_json::from_slice(&output.stdout).expect("what was taken");
    assert_eq!(sent["already"], true, "{sent}");
    let output = place.run(&["task", &id, "--answer", "yes"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    let reply = completed(&place, &id);
    assert_eq!(reply.matches("Say also the tests").count(), 1, "{reply}");
}

/// `tasks | head`: a reader that leaves ends a command quietly, and a watch ends then, not when its run does.
#[test]
fn a_reader_that_leaves_ends_a_command_quietly() {
    let place = Place::new(&scripted());
    // A permission holds the run open for the whole test.
    let id = place.detached(&steps(&["Permission".to_owned()]), &["--role", "r"]);
    let output = place.run(&["task", &id, "--wait", "--timeout", "90"]);
    assert_eq!(output.status.code(), Some(5), "{}", said(&output));
    // `task ID` of a run that waits for an answer ends with 5, its reader there or not.
    for (args, status) in [
        (&["tasks"][..], 0),
        (&["tasks", "--json"], 0),
        (&["task", &id], 5),
        (&["task", "watch", &id], 0),
    ] {
        let mut command = place.command(args);
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = command.spawn().expect("the command starts");
        // Before the program has started, so its first line has no reader.
        drop(child.stdout.take());
        let until = Instant::now() + Duration::from_secs(60);
        while child.try_wait().expect("asked").is_none() {
            if Instant::now() > until {
                let _ = child.kill();
                panic!("{args:?} went on with no reader");
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let output = child.wait_with_output().expect("ended");
        assert_eq!(
            output.status.code(),
            Some(status),
            "{args:?}: {}",
            said(&output)
        );
        let heard = String::from_utf8_lossy(&output.stderr);
        assert!(!heard.contains("pipe"), "{args:?}: {heard}");
    }
    let output = place.run(&["task", &id, "--stop"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
}

/// Under approvals `never` there is nobody to ask: a permission the agent asks is refused at once, the agent is told that
/// nobody was asked and to go on another way, and the run's record shows the call.
#[test]
fn a_permission_of_a_run_that_asks_nobody_is_refused_at_once_and_the_agent_told_to_go_on() {
    let config = scripted().replace(
        "listen = \"127.0.0.1:0\"\n\n",
        "listen = \"127.0.0.1:0\"\nprofiles = [\"free\"]\n\
         [host.profiles.free]\naccess = { approvals = \"never\" }\n\n",
    );
    let place = Place::new(&config);
    let id = place.detached(&steps(&["Permission".to_owned()]), &["--role", "r"]);
    let output = place.run(&["task", &id, "--wait", "--timeout", "90"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    let reply = String::from_utf8_lossy(&output.stdout);
    // The turn went on past the refusal, and the next prompt said that nobody was asked.
    assert!(reply.contains("refused"), "{reply}");
    assert!(!reply.contains("cancelled"), "{reply}");
    assert!(reply.contains("without anybody being asked"), "{reply}");
    let heard = String::from_utf8_lossy(&output.stderr);
    assert!(
        heard.contains("refused without asking anybody: "),
        "{heard}"
    );
    let output = place.run(&["task", &id, "--json"]);
    let row: Value = serde_json::from_slice(&output.stdout).expect("the run");
    let calls = row["from_agent"]["refused_unasked"]
        .as_array()
        .unwrap_or_else(|| panic!("no refused call: {row}"));
    assert_eq!(calls.len(), 1, "{row}");
}

/// The words go to the agent as a prompt once: one that asks again while answering them, as this stand-in does on every
/// prompt, is only refused, and the run ends.
#[test]
fn an_agent_that_asks_again_after_being_told_nobody_is_asked_is_refused_and_its_run_ends() {
    let place = super::silent::claude_place();
    let config = std::fs::read_to_string(place.config()).expect("read");
    let config = config.replace("approvals = \"ask\"", "approvals = \"never\"");
    std::fs::write(place.config(), config).expect("written");
    let id = place.detached("Say hello", &["--role", "r"]);
    let output = place.run(&["task", &id, "--wait", "--timeout", "90"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    let reply = String::from_utf8_lossy(&output.stdout);
    let told = reply.matches("--- reply to: Your request for").count();
    assert_eq!(told, 1, "{reply}");
}

/// A question's options are answered by their number or their whole name, in any case; a number that is an option's whole
/// name means that option. Any other words are the answer themselves, never an option they begin.
#[test]
fn a_question_s_options_are_answered_by_number_or_whole_name() {
    let place = Place::new(&scripted());
    let options = serde_json::json!({"question": "Which?", "options": ["Now", "(b) 127", "1"]});
    let asked = steps(&[tool("ask", &options)]);
    for (how, said_to, means, key) in [
        ("--answer", "2", "(b) 127", Some(2)),
        ("--send", "now", "Now", Some(1)),
        ("--send", "no", "no", None),
        ("--answer", "(b", "(b", None),
        ("--send", "1", "1", Some(3)),
        ("--answer", "3", "1", Some(3)),
    ] {
        let id = place.detached(&asked, &["--role", "r"]);
        let output = place.run(&["task", &id, "--wait", "--timeout", "90"]);
        assert_eq!(output.status.code(), Some(5), "{}", said(&output));
        let shown = String::from_utf8_lossy(&output.stdout);
        assert!(
            shown.contains("\n  1  Now\n  2  (b) 127\n  3  1\n"),
            "{shown}"
        );
        let json = key == Some(3) || (how == "--send" && key.is_none());
        let mut args = vec!["task", &id, how, said_to];
        args.extend(json.then_some("--json"));
        let output = place.run(&args);
        assert_eq!(output.status.code(), Some(0), "{}", said(&output));
        if json {
            let taken: Value = serde_json::from_slice(&output.stdout).expect("what was taken");
            match key {
                Some(key) => assert_eq!(
                    (&taken["option"]["key"], &taken["option"]["name"]),
                    (&Value::from(key), &Value::from(means)),
                    "{taken}"
                ),
                None => assert_eq!(taken.get("option"), None, "{taken}"),
            }
        } else {
            let line = String::from_utf8_lossy(&output.stdout);
            let what = key.map_or_else(
                || "in your words".to_owned(),
                |key| format!("with option {key} {means}"),
            );
            assert!(line.trim_end().ends_with(&what), "{how} {said_to}: {line}");
        }
        assert_eq!(completed(&place, &id).trim(), means, "{how} {said_to}");
    }
}

/// `--answer` never sends a number as another option's place, nor as words: it is refused with the options, and the question waits
/// on.
#[test]
fn a_number_that_names_no_option_is_refused_with_the_options_there_are() {
    let place = Place::new(&scripted());
    for (options, refused, offered, answer) in [
        (["1", "5", "10"], "3", "(1, 5, 10)", "5"),
        (
            ["Now", "Later", "Never"],
            "4",
            "(1 Now, 2 Later, 3 Never)",
            "Later",
        ),
    ] {
        let asked = serde_json::json!({"question": "Which?", "options": options});
        let id = place.detached(&steps(&[tool("ask", &asked)]), &["--role", "r"]);
        let output = place.run(&["task", &id, "--wait", "--timeout", "90"]);
        assert_eq!(output.status.code(), Some(5), "{}", said(&output));
        let output = place.run(&["task", &id, "--answer", refused]);
        assert_eq!(output.status.code(), Some(2), "{}", said(&output));
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(offered),
            "{}",
            said(&output)
        );
        let output = place.run(&["task", &id, "--answer", answer]);
        assert_eq!(output.status.code(), Some(0), "{}", said(&output));
        assert_eq!(completed(&place, &id).trim(), answer);
    }
}

/// Both replies of a run that was sent words while it worked, as `run`, `--out` and `task ID` give them.
const BOTH: &str = "the report\n\n--- reply to: Say a second answer\na second answer";

/// A first turn that writes its report and ends once the file `gate` is there.
fn reports_then_waits(gate: &std::path::Path) -> String {
    steps(&[
        "Narrate looking | the report".to_owned(),
        format!("Until {}", gate.display()),
    ])
}

/// `canoa run` with `more` arguments, its agent sent `words` while its first turn works; its id and what the command said.
fn run_sent(place: &Place, more: &[&str], words: &str) -> (String, std::process::Output) {
    let file = place
        .scratch
        .0
        .join(format!("brief-{}.txt", super::nanos()));
    let gate = place.scratch.0.join(format!("gate-{}", super::nanos()));
    std::fs::write(&file, reports_then_waits(&gate)).expect("written");
    let work = place.work();
    let mut args = vec!["run", "--role", "r", "--cwd", work.to_str().expect("text")];
    args.extend(["--brief", file.to_str().expect("text")]);
    args.extend_from_slice(more);
    let running = started(place, &args);
    let id = place.begun()["id"].as_str().expect("an id").to_owned();
    let output = place.run(&["task", &id, "--send", words]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("queued"),
        "{}",
        said(&output)
    );
    std::fs::write(&gate, "").expect("written");
    let output = running.wait_with_output().expect("ends");
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    (id, output)
}

#[test]
fn words_sent_while_a_run_works_are_answered_after_its_report_not_over_it() {
    let place = Place::new(&scripted());
    let words = "Say a second answer";
    let stdout =
        |output: &std::process::Output| String::from_utf8_lossy(&output.stdout).into_owned();
    // `run` alone, then `run --out`.
    let (id, output) = run_sent(&place, &[], words);
    assert_eq!(stdout(&output), format!("{BOTH}\n"), "{}", said(&output));
    let file = place.scratch.0.join("reply.txt");
    let (_, output) = run_sent(&place, &["--out", file.to_str().expect("text")], words);
    assert_eq!(stdout(&output), "", "{}", said(&output));
    assert_eq!(std::fs::read_to_string(&file).expect("written"), BOTH);
    for args in [
        &["task", id.as_str()][..],
        &["task", &id, "--wait", "--timeout", "60"],
    ] {
        let output = place.run(args);
        assert_eq!(output.status.code(), Some(0), "{}", said(&output));
        assert!(stdout(&output).contains(BOTH), "{}", said(&output));
    }
    let output = place.run(&["task", &id, "--artifact", "result"]);
    assert_eq!(stdout(&output), format!("{BOTH}\n"), "{}", said(&output));
    let output = place.run(&["task", &id, "--json"]);
    let row: Value = serde_json::from_slice(&output.stdout).expect("JSON");
    assert_eq!(row["reply"], BOTH, "{row}");
    assert_eq!(
        row["replies"],
        serde_json::json!([
            {"reply": "the report\n", "last": false},
            {"reply": "a second answer", "answers": words, "last": true},
        ]),
        "{row}"
    );
    assert_eq!(
        row["from_agent"]["said"], "looking\n\nthe report\n\na second answer",
        "{row}"
    );
    let artifacts = row["task"]["artifacts"].as_array().expect("listed");
    assert_eq!(artifacts.len(), 1, "{row}");
    assert_eq!(
        artifacts[0]["parts"].as_array().map(Vec::len),
        Some(2),
        "{row}"
    );
    // A later turn that never ends takes nothing from the report.
    let gate = place.scratch.0.join("gate");
    let id = place.detached(&reports_then_waits(&gate), &["--role", "r"]);
    reaches(&place, &id, "working");
    let output = place.run(&["task", &id, "--send", "McpCall"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    std::fs::write(&gate, "").expect("written");
    let row = reaches(&place, &id, "input_required");
    assert_eq!(row["reply"], "the report\n", "{row}");
    let output = place.run(&["task", &id, "--stop"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    reaches(&place, &id, "canceled");
    let output = place.run(&["task", &id]);
    assert!(stdout(&output).contains("the report"), "{}", said(&output));
    // A run of one turn is as it was.
    let id = place.detached("Say only this", &["--role", "r"]);
    assert_eq!(completed(&place, &id), "only this\n");
    let output = place.run(&["task", &id, "--json"]);
    let row: Value = serde_json::from_slice(&output.stdout).expect("JSON");
    assert_eq!(row["reply"], "only this", "{row}");
    assert!(row.get("replies").is_none(), "{row}");
    assert!(
        row["task"]["artifacts"][0]["parts"][0]
            .get("metadata")
            .is_none(),
        "{row}"
    );
}
