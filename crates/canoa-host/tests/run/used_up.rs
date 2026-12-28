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

#[test]
fn antigravitys_notice_that_its_quota_is_used_up_is_a_limit_and_not_its_reply() {
    const NOTICE: &str = "Individual quota reached. Please upgrade your subscription to increase your limits. Resets in 3h38m15s.";
    let agent = quoted(&example("stdio_agent", false).to_string_lossy());
    let entry = |name: &str| {
        format!(
            "[host.agents.{name}]\nprogram = {agent}\nargs = [\"--scripted\", \"--modes=default,bypassPermissions\"]\nlisten = \"127.0.0.1:0\"\n\n"
        )
    };
    // The entry's name is what says whose agent a program is.
    let place = Place::new(&format!(
        "{}{}[host.roles.r]\nmembers = [{{ agent = \"Antigravity\", priority = 2 }}, {{ agent = \"other\", priority = 1 }}]\n",
        entry("Antigravity"),
        entry("other")
    ));
    let ran = |args: &[&str], brief: &str| {
        let file = place.scratch.0.join("brief.txt");
        std::fs::write(&file, brief).expect("written");
        let work = place.work();
        let mut all = vec!["run", "--brief", file.to_str().expect("text")];
        all.extend_from_slice(&["--cwd", work.to_str().expect("text")]);
        all.extend_from_slice(args);
        place.run(&all)
    };
    let mentioned = ran(
        &["--agent", "Antigravity"],
        &format!("Say The log says: {NOTICE}"),
    );
    assert_eq!(mentioned.status.code(), Some(0), "{}", said(&mentioned));
    let signed = ran(
        &["--agent", "Antigravity"],
        &format!("Say \u{26a0} {NOTICE}"),
    );
    assert_eq!(signed.status.code(), Some(10), "{}", said(&signed));
    let out = ran(&["--agent", "Antigravity"], &format!("Say {NOTICE}"));
    assert_eq!(out.status.code(), Some(10), "{}", said(&out));
    let why = String::from_utf8_lossy(&out.stderr);
    assert!(
        why.contains("ran out of usage") && why.contains("refills"),
        "{why}"
    );
    assert!(out.stdout.is_empty(), "{}", said(&out));
    // Another agent's same words are its reply; a role goes on with it when Antigravity is the one out.
    let before = place.tasks();
    let moved = ran(&["--role", "r"], &format!("Say {NOTICE}"));
    assert_eq!(moved.status.code(), Some(0), "{}", said(&moved));
    let tasks = place.tasks();
    let (_, row) = tasks
        .iter()
        .find(|(id, _)| !before.contains_key(*id))
        .expect("the role's run");
    assert!(
        row["member"]
            .as_str()
            .is_some_and(|member| member.starts_with("other")),
        "{row}"
    );
}

/// A role of Claude Code and Codex, each a stand-in with a login of its own that keeps its sessions; the one named first is taken
/// while it has room.
pub(super) fn both(first: &str, second: &str) -> Place {
    let place = Place::new("");
    let mut text = FULL_ACCESS.to_owned();
    for harness in ["claude", "codex"] {
        let program = place
            .scratch
            .0
            .join(format!("{harness}{}", std::env::consts::EXE_SUFFIX));
        std::fs::copy(example("harness_standin", false), &program).expect("copied");
        let login = place.scratch.0.join(format!("{harness}-home"));
        std::fs::create_dir_all(&login).expect("made");
        if harness == "codex" {
            std::fs::write(
                login.join("auth.json"),
                r#"{"OPENAI_API_KEY":"sk-not-a-key"}"#,
            )
            .expect("written");
        } else {
            std::fs::write(login.join(".credentials.json"), r#"{"claudeAiOauth":{"accessToken":"CANARY-access-1","refreshToken":"CANARY-refresh-1","expiresAt":4102444800000,"scopes":["user:inference"],"subscriptionType":"max"}}"#)
                .expect("written");
        }
        text.push_str(&format!(
            "[host.agents.{harness}]\nharness = \"{harness}\"\nexecutable = {}\nlogin_dir = {}\nprofiles = [\"full-access\"]\n\n",
            quoted(&program.to_string_lossy()),
            quoted(&login.to_string_lossy())
        ));
    }
    text.push_str(&format!(
        "[host.roles.r]\nmembers = [{{ agent = \"{first}\", priority = 2 }}, {{ agent = \"{second}\", priority = 1 }}]\n"
    ));
    std::fs::write(place.config(), text).expect("written");
    place
}

/// `canoa run --role r` of `brief` with `more` arguments, waited for, its stand-ins keeping their sessions.
pub(super) fn kept_run(place: &Place, brief: &str, more: &[&str]) -> std::process::Output {
    kept_run_with(place, brief, more, &[])
}

/// The same, with `env` beside it.
pub(super) fn kept_run_with(
    place: &Place,
    brief: &str,
    more: &[&str],
    env: &[(&str, &str)],
) -> std::process::Output {
    let file = place.scratch.0.join("brief.txt");
    std::fs::write(&file, brief).expect("written");
    let work = place.work();
    let mut args = vec![
        "run",
        "--role",
        "r",
        "--cwd",
        work.to_str().expect("text"),
        "--brief",
        file.to_str().expect("text"),
    ];
    args.extend_from_slice(more);
    place
        .command(&args)
        .env("STANDIN_TRANSCRIPTS", "1")
        .envs(env.iter().copied())
        .output()
        .expect("ended")
}

/// Waits for the run `id` to end, allowing what its agent asks to do.
pub(super) fn finished(place: &Place, id: &str) -> std::process::Output {
    loop {
        let waited = place
            .command(&["task", "wait", id, "--timeout", "60"])
            .env("STANDIN_TRANSCRIPTS", "1")
            .output()
            .expect("waited");
        if waited.status.code() != Some(5) {
            return waited;
        }
        let answered = place.run(&["task", id, "--answer", "1"]);
        assert_eq!(answered.status.code(), Some(0), "{}", said(&answered));
    }
}

/// The session files the stand-in of `harness` holds, joined.
pub(super) fn sessions(place: &Place, harness: &str) -> String {
    let mut waiting = vec![place.scratch.0.join(format!("{harness}-home"))];
    let mut all = String::new();
    while let Some(dir) = waiting.pop() {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                waiting.push(path);
            } else if path.extension().is_some_and(|kind| kind == "jsonl") {
                all.push_str(&std::fs::read_to_string(path).unwrap_or_default());
            }
        }
    }
    all
}

/// The member that took the task over has the first one's turns and tool results, and none of the limit's words.
fn carried(place: &Place, to: &str, row: &Value) {
    let held = sessions(place, to);
    assert!(
        held.contains("Half of it is done.") && held.contains("half the work is on disk"),
        "{row}\n{held}"
    );
    assert!(
        !held.contains(LIMIT_WORDS) && !held.contains("usage limit"),
        "{held}"
    );
    assert!(
        row["member"]
            .as_str()
            .is_some_and(|member| member.starts_with(to)),
        "the run says who has it: {row}"
    );
    assert!(
        row["login"]
            .as_str()
            .is_some_and(|login| login.starts_with(&format!("local:{to}"))),
        "and under which login: {row}"
    );
}

#[test]
fn a_limit_mid_run_takes_the_session_to_the_next_member_in_both_directions() {
    for (from, to) in [("claude", "codex"), ("codex", "claude")] {
        let place = both(from, to);
        let output = kept_run(&place, "limit, half way", &[]);
        assert_eq!(output.status.code(), Some(5), "{from}: {}", said(&output));
        let tasks = place.tasks();
        let (id, _) = tasks.first_key_value().expect("the run");
        let output = finished(&place, id);
        assert_eq!(output.status.code(), Some(0), "{from}: {}", said(&output));
        assert!(
            String::from_utf8_lossy(&output.stdout)
                .contains("Done: Continue from where you left off."),
            "{from}: {}",
            said(&output)
        );
        let row = place.tasks()[id].clone();
        carried(&place, to, &row);
        // A follow-up goes on with the session of whoever has the run now.
        let session = row["session_id"].as_str().expect("a session");
        assert!(sessions(&place, to).contains(session), "{row}");
    }
}

#[test]
fn a_message_to_a_run_whose_login_ran_out_goes_to_the_next_member_with_the_session() {
    for (from, to) in [("claude", "codex"), ("codex", "claude")] {
        let place = both(from, to);
        // A role that keeps a run where it started ends it on the limit; a message still goes on with another member.
        let config = std::fs::read_to_string(place.config()).expect("read");
        let kept = config.replace("[host.roles.r]\n", "[host.roles.r]\nretry_task = false\n");
        std::fs::write(place.config(), kept).expect("written");
        let output = kept_run(&place, "limit, half way", &[]);
        assert_eq!(output.status.code(), Some(10), "{from}: {}", said(&output));
        let tasks = place.tasks();
        let (id, _) = tasks.first_key_value().expect("the run");
        let sent = place
            .command(&["task", id, "--send", "carry on"])
            .env("STANDIN_TRANSCRIPTS", "1")
            .output()
            .expect("sent");
        assert_eq!(sent.status.code(), Some(0), "{from}: {}", said(&sent));
        let next = String::from_utf8_lossy(&sent.stdout).trim().to_owned();
        let waited = finished(&place, &next);
        assert_eq!(waited.status.code(), Some(0), "{from}: {}", said(&waited));
        assert!(
            String::from_utf8_lossy(&waited.stdout).contains("Done: carry on"),
            "{from}: {}",
            said(&waited)
        );
        carried(&place, to, &place.tasks()[&next]);
    }
}

#[test]
fn a_message_no_member_can_take_is_refused_as_out_of_usage_and_leaves_no_run() {
    let place = both("claude", "codex");
    // With the other member left out, the run and its follow-up have the one login that runs out.
    let output = kept_run(&place, "limit, half way", &["--not", "codex"]);
    assert_eq!(output.status.code(), Some(10), "{}", said(&output));
    let tasks = place.tasks();
    let (id, _) = tasks.first_key_value().expect("the run");
    let refused = place.run(&["task", id, "--send", "carry on"]);
    assert_eq!(refused.status.code(), Some(10), "{}", said(&refused));
    let why = String::from_utf8_lossy(&refused.stderr);
    assert!(
        why.contains("login local:claude")
            && why.contains("ran out of usage")
            && why.contains("refills"),
        "{why}"
    );
    let after = place.tasks();
    assert_eq!(after.len(), 1, "{after:?}");
    assert_eq!(after[id]["followed_by"], Value::Null, "{after:?}");
}
