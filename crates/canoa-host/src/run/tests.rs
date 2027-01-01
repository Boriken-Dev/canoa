//! A runner's serving, in this process: what it opens and what it writes in the home.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "paths, processes and the clock are std's"
)]

use std::collections::BTreeMap;
use std::io::{BufRead as _, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, SystemTime};

use super::records::{Claimed, Run, Runs, state};
use super::runner::{self, Ask};
use crate::config::Config;
use crate::home::Home;

/// A new empty folder of this test process's own.
pub(super) fn scratch(name: &str) -> PathBuf {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let number = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = crate::test_isolation::temp_dir()
        .join(format!("canoa-run-{name}-{}-{number}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("made");
    dir
}

/// The built example `name`, beside this test binary's profile.
pub(super) fn example(name: &str) -> PathBuf {
    let tests = std::env::current_exe().expect("the test knows where it is");
    let profile = tests
        .ancestors()
        .skip(1)
        .find(|dir| dir.join("examples").is_dir())
        .expect("a test binary is under target/<profile>");
    let path = profile
        .join("examples")
        .join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    assert!(
        path.is_file(),
        "build the examples first: {}",
        path.display()
    );
    path
}

/// Every file under `dir` but `runs/`, with its length and when it last changed.
fn files(dir: &Path) -> BTreeMap<PathBuf, (u64, Option<SystemTime>)> {
    let mut found = BTreeMap::new();
    let mut waiting = vec![dir.to_owned()];
    while let Some(next) = waiting.pop() {
        let Ok(entries) = std::fs::read_dir(&next) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path == dir.join("runs") {
                continue;
            }
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_dir() {
                waiting.push(path.clone());
            }
            found.insert(
                path.strip_prefix(dir).expect("below").to_owned(),
                (
                    if meta.is_dir() { 0 } else { meta.len() },
                    meta.modified().ok(),
                ),
            );
        }
    }
    found
}

/// A canoa.cfg with one scripted agent, written in a folder of its own.
fn config(dir: &Path) -> Config {
    let agent = example("stdio_agent");
    let text = format!(
        "[host.agents.ana]\nprogram = {}\nargs = [\"--scripted\", \"--modes=default,bypassPermissions\"]\nlisten = \"127.0.0.1:0\"\n",
        toml::Value::String(agent.display().to_string())
    );
    std::fs::write(dir.join(canoa::brand::CONFIG_FILE), &text).expect("written");
    Config::from_str_in(&text, dir).expect("parses")
}

/// One run of `Say hello`, titled `Greeting`, on `home`, to its end, through the runner's own serving.
fn run_once(home: &Path, cfg: &Path, folder: &Path) -> Run {
    let ask = Ask {
        agent: Some("ana".to_owned()),
        ..Ask::default()
    };
    let served = runner::runner_config(&config(cfg), &ask);
    let identity = Home::at(home).identity(None).expect("the home's key");
    let id = super::new_id();
    let runs_dir = super::dir(home);
    let bound = runner::bind(
        (home, &runs_dir),
        &served,
        identity,
        (host_binary(), Vec::new()),
        (
            &id,
            folder.to_owned(),
            (crate::config::RunLimits::default(), 1, Vec::new(), None),
        ),
        None,
    )
    .expect("the runner's serving binds");
    let runs = Runs::open(&runs_dir).expect("the runs open");
    let row = Run {
        id: id.clone(),
        agent: Some("ana".to_owned()),
        title: Some("Greeting".to_owned()),
        folder: folder.display().to_string(),
        state: state::STARTING.to_owned(),
        created: runner::now_ms(),
        ..Run::default()
    };
    runs.put_new(&row).expect("written");
    let Claimed::Held(row) = runs.claim(&id, "runner-test", (1, None)).expect("claimed") else {
        panic!("the run is this test's");
    };
    let keeper = runner::Keeper::start(runs, &runs_dir, (&id, "runner-test"), None);
    let stopped = AtomicBool::new(false);
    let request = runner::request((&id, row.title.as_deref()), &ask, "Say hello", None);
    let (ended, how) = runner::drive(&bound, &keeper, (&served, *row), (request, None), &stopped);
    assert_eq!(how, runner::Ended::Final);
    bound.stop();
    assert!(keeper.finish(&ended), "the last row is written");
    ended
}

/// The files under `dir` that hold `text`.
fn holding(dir: &Path, text: &[u8]) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).expect("listed").flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(holding(&path, text));
        } else if std::fs::read(&path)
            .is_ok_and(|bytes| bytes.windows(text.len()).any(|part| part == text))
        {
            found.push(path);
        }
    }
    found
}

#[test]
fn a_runner_opens_one_task_in_process_and_writes_nothing_of_the_home_but_runs() {
    let root = scratch("alone");
    let (home, cfg, folder) = (root.join("home"), root.join("cfg"), root.join("work"));
    for dir in [&home, &cfg, &folder] {
        std::fs::create_dir_all(dir).expect("made");
    }
    // The home's key and the empty folder of its accounts are what a run makes outside `runs/` when the home has none yet.
    Home::at(&home).identity(None).expect("the home's key");
    crate::accounts::Accounts::open(&Config::default(), &home).expect("the accounts' folder");
    let before = files(&home);
    let ended = run_once(&home, &cfg, &folder);
    assert_eq!(ended.state, state::COMPLETED, "{ended:?}");
    let task: coqui_a2a::model::Task =
        serde_json::from_str(ended.task.as_deref().expect("the task")).expect("A2A's task");
    assert_eq!(runner::result_text(&task).as_deref(), Some("hello"));
    assert_eq!(files(&home), before, "the run wrote outside runs/");
    let kept = holding(&super::dir(&home), b"Say hello");
    assert!(kept.is_empty(), "the brief is in {kept:?}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn chunks_of_a_reply_are_joined_as_they_are_and_a_part_that_answers_words_begins_another() {
    use coqui_a2a::model::{Artifact, Part};

    let part = |text: &str, answers: Option<&str>| {
        let mut part = Part::text(text);
        part.metadata = answers.map(|words| {
            core::iter::once(("answers".to_owned(), serde_json::Value::from(words))).collect()
        });
        part
    };
    let artifact = |parts| Artifact {
        artifact_id: "result".to_owned(),
        parts,
        ..Artifact::default()
    };
    let chunked = artifact(vec![part("hel", None), part("lo\n", None)]);
    assert_eq!(runner::joined(&chunked), "hello\n");
    let two = artifact(vec![
        part("hel", None),
        part("lo\n", None),
        part("done\n", Some("more")),
    ]);
    assert_eq!(runner::joined(&two), "hello\n\n--- reply to: more\ndone");
    // A turn after one that said nothing still says what it answers.
    let later = artifact(vec![part("done", Some("more"))]);
    assert_eq!(runner::joined(&later), "--- reply to: more\ndone");
    // What a follow-up is told was said last is the last turn's reply alone.
    let task = coqui_a2a::model::Task {
        artifacts: Some(vec![Artifact {
            name: Some("result".to_owned()),
            ..two
        }]),
        ..coqui_a2a::model::Task::default()
    };
    assert_eq!(runner::last_reply(&task).as_deref(), Some("done\n"));
}

#[test]
fn a_runners_pipe_answers_the_homes_key_and_refuses_any_other() {
    use std::sync::Arc;
    use std::sync::atomic::Ordering;

    let root = scratch("pipe");
    let (home, cfg, folder) = (root.join("home"), root.join("cfg"), root.join("work"));
    for dir in [&home, &cfg, &folder] {
        std::fs::create_dir_all(dir).expect("made");
    }
    let ask = Ask {
        agent: Some("ana".to_owned()),
        ..Ask::default()
    };
    let served = runner::runner_config(&config(&cfg), &ask);
    let identity = Home::at(&home).identity(None).expect("the home's key");
    let id = super::new_id();
    let runs_dir = super::dir(&home);
    let bound = runner::bind(
        (&home, &runs_dir),
        &served,
        identity.clone(),
        (host_binary(), Vec::new()),
        (
            &id,
            folder.clone(),
            (crate::config::RunLimits::default(), 1, Vec::new(), None),
        ),
        None,
    )
    .expect("the runner's serving binds");
    // The command that starts a runner makes its run's folder, which holds the socket on Unix.
    crate::control::owned_dir(&super::run_dir(&home, &id)).expect("the run's folder");
    let name = super::pipe_name(&home, &id).expect("a pipe name");
    let listener = super::link::bind(&name).expect("the pipe binds");
    let key = super::link::runner_key(&identity).expect("a key");
    let runner = key.peer_id();
    let stopping = Arc::new(AtomicBool::new(false));
    let serving = {
        let (seat, stopping, home_key) = (
            Arc::clone(&bound.seat),
            Arc::clone(&stopping),
            identity.peer_id(),
        );
        std::thread::spawn(move || {
            super::link::serve(&listener, (&key, home_key), &seat, &stopping)
        })
    };
    fn cancel(
        client: &coqui_a2a::Client<'_, '_, cabuya::auth::Sealed<'_, crate::pipe::PipeChannel>>,
    ) -> String {
        match client.cancel_task(&coqui_a2a::model::CancelTaskRequest {
            id: "task-none".to_owned(),
            ..coqui_a2a::model::CancelTaskRequest::default()
        }) {
            Ok(_) => "canceled".to_owned(),
            Err(error) => format!("{error:?}"),
        }
    }
    // The home's key reaches the run: the call is answered (no task of that id), so the link served it.
    let answered = super::link::dial(&name, (identity.clone(), runner), cancel);
    assert!(
        matches!(&answered, Ok(said) if said.contains("TASK_NOT_FOUND")),
        "the home's key was not answered by the run: {answered:?}"
    );
    // Another key is refused by the runner: its proof ends on the dialling side, and the runner drops the link unserved.
    let stranger = cabuya::auth::Identity::generate(identity.method()).expect("a key");
    let refused = super::link::dial(&name, (stranger, runner), cancel);
    assert!(
        match &refused {
            Ok(said) => said.starts_with("Link("),
            Err(error) => matches!(error, super::link::DialError::Failed(_)),
        },
        "a stranger's key reached the run: {refused:?}"
    );
    // A caller takes only the key the row records at the other end.
    let elsewhere = cabuya::auth::Identity::generate(identity.method()).expect("a key");
    let misplaced = super::link::dial(&name, (identity, elsewhere.peer_id()), cancel);
    assert!(
        matches!(misplaced, Err(super::link::DialError::Failed(_))),
        "a key other than the recorded one was taken: {misplaced:?}"
    );
    stopping.store(true, Ordering::SeqCst);
    serving.join().expect("the pipe ends");
    bound.stop();
    let _ = std::fs::remove_dir_all(&root);
}

/// The host program this test binary was built beside.
fn host_binary() -> PathBuf {
    let tests = std::env::current_exe().expect("the test knows where it is");
    let profile = tests
        .ancestors()
        .skip(1)
        .find(|dir| dir.join("examples").is_dir())
        .expect("a test binary is under target/<profile>");
    let path = profile.join(format!(
        "{}{}",
        canoa::brand::PROGRAM,
        std::env::consts::EXE_SUFFIX
    ));
    assert!(path.is_file(), "build the host first: {}", path.display());
    path
}

#[test]
fn a_runner_runs_beside_a_host_that_holds_the_same_home() {
    let root = scratch("beside");
    let (home, cfg, folder) = (root.join("home"), root.join("cfg"), root.join("work"));
    for dir in [&home, &cfg, &folder] {
        std::fs::create_dir_all(dir).expect("made");
    }
    config(&cfg);
    let mut host = Command::new(host_binary())
        .args(["serve", "--allow-empty", "--until-stdin-closes"])
        .env("AGENTIC_PEER_HOME", &home)
        .env("CANOA_CONFIG", cfg.join(canoa::brand::CONFIG_FILE))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("the host starts");
    let mut lines = BufReader::new(host.stdout.take().expect("its output")).lines();
    let ready = lines
        .by_ref()
        .map_while(Result::ok)
        .any(|line| line.contains("\"ready\":true"));
    assert!(ready, "the host did not say it was ready");
    // The host holds the home; the runner neither takes nor needs it.
    assert!(Home::at(&home).probe().is_err(), "the host holds the home");
    let ended = run_once(&home, &cfg, &folder);
    assert_eq!(ended.state, state::COMPLETED, "{ended:?}");
    assert!(
        Home::at(&home).probe().is_err(),
        "the host still holds the home"
    );
    drop(host.stdin.take());
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    while host.try_wait().expect("waits").is_none() && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    if host.try_wait().expect("waits").is_none() {
        let _ = host.kill();
    }
    let _ = host.wait();
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_runs_strategies_order_its_role_in_place_of_the_roles_own() {
    let root = scratch("strategies");
    let strategies: coqui_acp_pool::Strategies = "priority,headroom".parse().expect("read");
    let ask = Ask {
        strategies: Some(strategies.clone()),
        ..Ask::default()
    };
    let served = runner::runner_config(&config(&root), &ask);
    assert_eq!(served.roles[runner::DEFAULT_ROLE].strategies, strategies);
    let served = runner::runner_config(&config(&root), &Ask::default());
    assert_eq!(
        served.roles[runner::DEFAULT_ROLE].strategies,
        coqui_acp_pool::Strategy::Headroom.into()
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_run_recorded_for_the_role_default_gets_one_of_every_account_when_canoa_cfg_has_none() {
    let text =
        "[host.agents.ana]\nprogram = \"agent\"\n\n[host.agents.person]\nprogram = \"agent\"\n";
    let config = Config::from_str_in(text, Path::new(".")).expect("parses");
    // The caller writes `default` in the row of a run that named no role; the runner reads it back so.
    for role in [None, Some(runner::DEFAULT_ROLE.to_owned())] {
        let served = runner::runner_config(
            &config,
            &Ask {
                role,
                ..Ask::default()
            },
        );
        let members: Vec<&str> = served.roles[runner::DEFAULT_ROLE]
            .members
            .iter()
            .map(|member| member.agent.as_str())
            .collect();
        assert_eq!(members, ["ana", "person"]);
    }
    // A run given to one entry gets no role it did not ask for.
    let served = runner::runner_config(
        &config,
        &Ask {
            agent: Some("ana".to_owned()),
            ..Ask::default()
        },
    );
    assert!(!served.roles.contains_key(runner::DEFAULT_ROLE));
}
