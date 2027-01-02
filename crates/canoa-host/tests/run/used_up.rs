//! A run whose member runs out of usage during a turn and has nobody to go on: it fails with a status of its own, and the
//! limit's words are nowhere a reader or a model would take them from.

use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value;

use super::{
    FULL_ACCESS, Place, claude_entry, claude_login, claude_program, example, quoted, said,
};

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
            && why.matches(LIMIT_WORDS).count() == line.matches(LIMIT_WORDS).count(),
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
    // The service's words say why the run ended, and are in nothing of the agent's.
    assert!(
        !row["from_agent"].to_string().contains(LIMIT_WORDS),
        "{row}"
    );
    let shown = place.run(&["task", id]);
    assert_eq!(shown.status.code(), Some(10), "{}", said(&shown));
    let shown = String::from_utf8_lossy(&shown.stdout);
    assert!(
        shown.contains("progress")
            && shown.contains("Half of it is done.")
            && shown
                .lines()
                .filter(|line| line.contains(LIMIT_WORDS))
                .all(|line| line.contains("ran out of usage")),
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
    let config = format!(
        "{}{}[host.roles.r]\nmembers = [{{ agent = \"Antigravity\", priority = 2 }}, {{ agent = \"other\", priority = 1 }}]\n",
        entry("Antigravity"),
        entry("other")
    );
    let ran = |place: &Place, args: &[&str], brief: &str| {
        let file = place.scratch.0.join("brief.txt");
        std::fs::write(&file, brief).expect("written");
        let work = place.work();
        let mut all = vec!["run", "--brief", file.to_str().expect("text")];
        all.extend_from_slice(&["--cwd", work.to_str().expect("text")]);
        all.extend_from_slice(args);
        place.run(&all)
    };
    let place = Place::new(&config);
    let mentioned = ran(
        &place,
        &["--agent", "Antigravity"],
        &format!("Say The log says: {NOTICE}"),
    );
    assert_eq!(mentioned.status.code(), Some(0), "{}", said(&mentioned));
    let signed = ran(
        &place,
        &["--agent", "Antigravity"],
        &format!("Say \u{26a0} {NOTICE}"),
    );
    assert_eq!(signed.status.code(), Some(10), "{}", said(&signed));
    let out = ran(
        &place,
        &["--agent", "Antigravity"],
        &format!("Say {NOTICE}"),
    );
    assert_eq!(out.status.code(), Some(10), "{}", said(&out));
    let why = String::from_utf8_lossy(&out.stderr);
    assert!(
        why.contains("ran out of usage") && why.contains("refills"),
        "{why}"
    );
    assert!(out.stdout.is_empty(), "{}", said(&out));
    // The next task of a role does not start on the login a task given to it by name used up.
    let member = |place: &Place, brief: &str| {
        let before = place.tasks();
        let ended = ran(place, &["--role", "r"], brief);
        assert_eq!(ended.status.code(), Some(0), "{}", said(&ended));
        let tasks = place.tasks();
        let (_, row) = tasks
            .iter()
            .find(|(id, _)| !before.contains_key(*id))
            .expect("the role's run");
        row["member"].as_str().unwrap_or_default().to_owned()
    };
    let after = member(&place, "Say hello");
    assert!(after.starts_with("other"), "{after}");
    // Where nothing was used up yet the role starts on Antigravity, and goes on with the other when it runs out: another agent's
    // same words are its reply.
    let fresh = Place::new(&config);
    let first = member(&fresh, "Say hello");
    assert!(first.starts_with("Antigravity"), "{first}");
    let moved = member(&fresh, &format!("Say {NOTICE}"));
    assert!(moved.starts_with("other"), "{moved}");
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

/// What the usage stand-in answers: `None` answers 503, `Some((used, resets_at))` answers 200 with a `five_hour` bucket.
type Reply = Arc<Mutex<Option<(f64, Option<&'static str>)>>>;

/// Stand-in Claude usage endpoint whose response a test changes as it runs.
fn mutable_usage() -> (String, Reply) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("binds");
    let address = format!("http://{}", listener.local_addr().expect("an address"));
    let state = Reply::default();
    let shared = Arc::clone(&state);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let reply = *shared.lock().expect("not poisoned");
            std::thread::spawn(move || {
                let mut head = Vec::new();
                let mut byte = [0_u8; 1];
                while !head.ends_with(b"\r\n\r\n") {
                    if stream.read(&mut byte).unwrap_or(0) == 0 {
                        return;
                    }
                    head.push(byte[0]);
                }
                match reply {
                    None => {
                        let _ = write!(
                            stream,
                            "HTTP/1.1 503 Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        );
                    }
                    Some((used, resets_at)) => {
                        let body = serde_json::json!({
                            "five_hour": { "utilization": used, "resets_at": resets_at }
                        })
                        .to_string();
                        let _ = write!(
                            stream,
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                            body.len()
                        );
                    }
                }
            });
        }
    });
    (address, state)
}

/// Starts `canoa run --agent AGENT` with `brief` and waits for it to end.
fn agent_run(place: &Place, agent: &str, brief: &str) -> std::process::Output {
    let file = place.scratch.0.join(format!("brief-{agent}.txt"));
    std::fs::write(&file, brief).expect("written");
    let work = place.work();
    place
        .command(&[
            "run",
            "--agent",
            agent,
            "--cwd",
            work.to_str().expect("text"),
            "--brief",
            file.to_str().expect("text"),
        ])
        .env("STANDIN_TRANSCRIPTS", "1")
        .output()
        .expect("ended")
}

/// Reads lines from `err` until one contains both `a` and `b`, or panics after 30 s.
fn wait_stderr(err: &mut BufReader<std::process::ChildStderr>, a: &str, b: &str) -> String {
    let until = Instant::now() + Duration::from_secs(30);
    let mut seen = String::new();
    while Instant::now() < until {
        let mut line = String::new();
        let read = err.read_line(&mut line).unwrap_or(0);
        if read == 0 {
            break;
        }
        seen.push_str(&line);
        if seen.contains(a) && seen.contains(b) {
            return seen;
        }
    }
    panic!("stderr never showed {a:?} and {b:?}: {seen}");
}

#[test]
#[cfg_attr(
    not(feature = "test-clock"),
    ignore = "needs the test-clock feature (--all-features)"
)]
fn a_follow_up_to_an_agent_run_that_ran_out_refuses_until_refill_and_waits_with_wait_for_room() {
    let place = Place::new("");
    let program = claude_program(&place);
    let logins = place.scratch.0.join("logins");
    let ana = claude_login(&logins, ".claude-ana", "CANARY-ana-1");
    let bo = claude_login(&logins, ".claude-bo", "CANARY-bo-2");
    let ce = claude_login(&logins, ".claude-ce", "CANARY-ce-3");
    let (usage_ana, reply_ana) = mutable_usage();
    let (usage_bo, reply_bo) = mutable_usage();
    std::fs::write(
        place.config(),
        format!(
            "{FULL_ACCESS}{}{}{}[host.roles.check]\nmembers = [{{ agent = \"claude-ana\" }}]\n",
            claude_entry("claude-ana", &program, &ana, &usage_ana),
            claude_entry("claude-bo", &program, &bo, &usage_bo),
            claude_entry("claude-ce", &program, &ce, "http://127.0.0.1:9"),
        ),
    )
    .expect("written");

    // 1. Named-agent run ends out of usage with a known refill time (2100-01-01T00:00:00Z).
    let out = agent_run(&place, "claude-ana", "limit, half way");
    assert_eq!(out.status.code(), Some(10), "{}", said(&out));
    let id = place.tasks().keys().next().expect("the run").clone();

    // Without --wait-for-room: refused at once with exit 10 and the refill time, leaving no follow-up.
    let refused = place.run(&["task", &id, "--send", "carry on"]);
    assert_eq!(refused.status.code(), Some(10), "{}", said(&refused));
    let why = String::from_utf8_lossy(&refused.stderr);
    assert!(
        why.contains("ran out of usage") && why.contains("2100-01-01T00:00:00Z"),
        "{why}"
    );
    assert_eq!(place.tasks().len(), 1);
    assert_eq!(place.tasks()[&id]["followed_by"], Value::Null);

    // 2. With --wait-for-room: waits, says until when, and starts once the clock passes the refill.
    let mut waiting = place
        .command(&["task", &id, "--send", "carry on", "--wait-for-room"])
        .env("STANDIN_TRANSCRIPTS", "1")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("started");
    let mut err = BufReader::new(waiting.stderr.take().expect("stderr"));
    wait_stderr(&mut err, "waiting for room", "2100-01-01T00:00:00Z");
    assert!(
        waiting.try_wait().expect("checked").is_none(),
        "must still be waiting before refill"
    );
    assert_eq!(place.tasks().len(), 1, "no follow-up before refill");
    // Advance past 2100-01-01T00:00:00Z on the test clock.
    place.ahead(2_500_000_000);
    let output = waiting.wait_with_output().expect("ended");
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    let next = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    let waited = finished(&place, &next);
    assert_eq!(waited.status.code(), Some(0), "{}", said(&waited));
    assert!(
        String::from_utf8_lossy(&waited.stdout).contains("Done: carry on"),
        "{}",
        said(&waited)
    );

    // 3. With --wait-for-room: wakes early when the login's newest reading says there is room.
    place.ahead(0);
    let before = place.tasks();
    let out2 = agent_run(&place, "claude-ana", "limit, half way");
    assert_eq!(out2.status.code(), Some(10), "{}", said(&out2));
    let id2 = place
        .tasks()
        .keys()
        .find(|each| !before.contains_key(*each))
        .expect("the second run")
        .clone();
    let mut waiting2 = place
        .command(&["task", &id2, "--send", "room now", "--wait-for-room"])
        .env("STANDIN_TRANSCRIPTS", "1")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("started");
    let mut err2 = BufReader::new(waiting2.stderr.take().expect("stderr"));
    wait_stderr(&mut err2, "waiting for room", "2100-01-01T00:00:00Z");
    assert!(waiting2.try_wait().expect("checked").is_none());
    // A newer reading reports 80% left -> wakes up even though the clock is still before 2100.
    *reply_ana.lock().expect("not poisoned") = Some((20.0, Some("2100-01-01T00:00:00Z")));
    let listed = place.run(&["roles"]);
    assert_eq!(listed.status.code(), Some(0), "{}", said(&listed));
    let output2 = waiting2.wait_with_output().expect("ended");
    assert_eq!(output2.status.code(), Some(0), "{}", said(&output2));
    let next2 = String::from_utf8_lossy(&output2.stdout).trim().to_owned();
    let waited2 = finished(&place, &next2);
    assert_eq!(waited2.status.code(), Some(0), "{}", said(&waited2));
    assert!(
        String::from_utf8_lossy(&waited2.stdout).contains("Done: room now"),
        "{}",
        said(&waited2)
    );

    // 4. A completed named-agent run whose login's newest reading says 0 left with a future reset
    //    is refused with exit 10 and that time, and starts once the time has passed.
    let before = place.tasks();
    let asked_bo = agent_run(&place, "claude-bo", "Say hello");
    assert_eq!(asked_bo.status.code(), Some(5), "{}", said(&asked_bo));
    let id_bo = place
        .tasks()
        .keys()
        .find(|each| !before.contains_key(*each))
        .expect("bo's run")
        .clone();
    let ok_bo = finished(&place, &id_bo);
    assert_eq!(ok_bo.status.code(), Some(0), "{}", said(&ok_bo));
    *reply_bo.lock().expect("not poisoned") = Some((100.0, Some("2099-01-01T05:00:00Z")));
    let refused_bo = place.run(&["task", &id_bo, "--send", "after full"]);
    assert_eq!(refused_bo.status.code(), Some(10), "{}", said(&refused_bo));
    let why_bo = String::from_utf8_lossy(&refused_bo.stderr);
    assert!(why_bo.contains("2099-01-01T05:00:00Z"), "{why_bo}");
    assert_eq!(place.tasks()[&id_bo]["followed_by"], Value::Null);
    // Once the reset time has passed on the clock, it starts.
    place.ahead(2_400_000_000);
    let sent_bo = place
        .command(&["task", &id_bo, "--send", "after full"])
        .env("STANDIN_TRANSCRIPTS", "1")
        .output()
        .expect("sent");
    assert_eq!(sent_bo.status.code(), Some(0), "{}", said(&sent_bo));
    let next_bo = String::from_utf8_lossy(&sent_bo.stdout).trim().to_owned();
    let waited_bo = finished(&place, &next_bo);
    assert_eq!(waited_bo.status.code(), Some(0), "{}", said(&waited_bo));

    // 5. A run that ran out with no known refill time starts at once.
    place.ahead(0);
    let before = place.tasks();
    let plain = agent_run(&place, "claude-ce", "limit, plainly");
    assert_eq!(plain.status.code(), Some(10), "{}", said(&plain));
    let id_ce = place
        .tasks()
        .keys()
        .find(|each| !before.contains_key(*each))
        .expect("ce's run")
        .clone();
    let sent_ce = place
        .command(&["task", &id_ce, "--send", "carry on"])
        .env("STANDIN_TRANSCRIPTS", "1")
        .output()
        .expect("sent");
    assert_eq!(sent_ce.status.code(), Some(0), "{}", said(&sent_ce));
    let next_ce = String::from_utf8_lossy(&sent_ce.stdout).trim().to_owned();
    let waited_ce = finished(&place, &next_ce);
    assert_eq!(waited_ce.status.code(), Some(0), "{}", said(&waited_ce));
}

/// Before it starts, a follow-up reads the newest usage of the login it goes to: by the route canoa.cfg says, as the run did.
#[test]
fn a_follow_ups_reading_of_its_login_leaves_by_the_route_of_canoa_cfg() {
    let place = Place::new("");
    let program = claude_program(&place);
    let login = claude_login(
        &place.scratch.0.join("logins"),
        ".claude-ana",
        "CANARY-ana-1",
    );
    let (proxy, asked) = usage_proxy();
    let write = |usage: &str| {
        std::fs::write(
            place.config(),
            format!(
                "[network]\nroute = \"corp\"\n\n[network.routes.corp]\nprovider = \"manual\"\n\
                 settings = {{ all_proxy = \"http://{proxy}\" }}\n\n{FULL_ACCESS}{}",
                claude_entry("claude-ana", &program, &login, usage),
            ),
        )
        .expect("written");
    };
    // The run finds nothing to read, so the follow-up has no fresh reading to go by.
    write("http://127.0.0.1:9");
    let out = agent_run(&place, "claude-ana", "Say hello");
    let id = place.tasks().keys().next().expect("the run").clone();
    let ended = finished(&place, &id);
    assert_eq!(
        ended.status.code(),
        Some(0),
        "{} {}",
        said(&out),
        said(&ended)
    );
    asked.lock().expect("not poisoned").clear();

    write("http://usage.service.test");
    let sent = place.run(&["task", &id, "--send", "carry on"]);
    // Out of usage by that reading, which is what the command says: it was the command that read it, and no run was started.
    assert_eq!(sent.status.code(), Some(10), "{}", said(&sent));
    let asked = asked.lock().expect("not poisoned").clone();
    assert!(
        asked.iter().any(|line| line.contains("usage.service.test")),
        "{asked:?}"
    );
}

/// A proxy that answers for every service it is asked for that the login is used up until 2099, and what it was asked.
fn usage_proxy() -> (std::net::SocketAddr, Arc<Mutex<Vec<String>>>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("binds");
    let address = listener.local_addr().expect("an address");
    let asked = Arc::<Mutex<Vec<String>>>::default();
    let kept = Arc::clone(&asked);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let kept = Arc::clone(&kept);
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stream.try_clone().expect("a clone"));
                loop {
                    let mut first = String::new();
                    if reader.read_line(&mut first).unwrap_or(0) == 0 {
                        return;
                    }
                    kept.lock()
                        .expect("not poisoned")
                        .push(first.trim().to_owned());
                    let mut line = String::from("-");
                    while !line.trim().is_empty() {
                        line.clear();
                        if reader.read_line(&mut line).unwrap_or(0) == 0 {
                            return;
                        }
                    }
                    if first.starts_with("CONNECT ") {
                        let _ = write!(stream, "HTTP/1.1 200 Connection established\r\n\r\n");
                        continue;
                    }
                    let body = r#"{"five_hour": {"utilization": 100.0, "resets_at": "2099-01-01T05:00:00Z"}}"#;
                    let _ = write!(
                        stream,
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    return;
                }
            });
        }
    });
    (address, asked)
}
