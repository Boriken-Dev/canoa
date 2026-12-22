//! `canoa run`, `canoa tasks` and `canoa task`, through the real program on a fresh home: a run with no host running and beside
//! one, its listing after the caller ended, waiting, stopping, a runner killed, and a caller whose whole job is ended.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

mod support;

use std::collections::BTreeMap;
use std::io::{BufRead as _, BufReader, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant, SystemTime};

use serde_json::Value;
use support::{Scratch, antigravity_entry, example, host_command, quoted};

/// A home, a folder to work in and a canoa.cfg of the test's own.
struct Place {
    scratch: Scratch,
}

impl Drop for Place {
    /// Ends every runner of the home that its row says still runs, by the process id the row recorded, so a test that fails
    /// leaves none behind. A row that ended or was lost names no live runner, and its process id is left alone.
    fn drop(&mut self) {
        let Ok(output) = self.command(&["tasks", "--json", "--all"]).output() else {
            return;
        };
        let rows: Vec<Value> = serde_json::from_slice(&output.stdout).unwrap_or_default();
        for row in rows {
            let running = matches!(
                row["state"].as_str(),
                Some("starting" | "submitted" | "working" | "input_required")
            );
            if let (true, Some(pid)) = (
                running,
                row["pid"].as_u64().and_then(|pid| u32::try_from(pid).ok()),
            ) {
                let _ = if cfg!(windows) {
                    Command::new("taskkill")
                        .args(["/PID", &pid.to_string(), "/T", "/F"])
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .status()
                } else {
                    Command::new("kill").args(["-9", &pid.to_string()]).status()
                };
            }
        }
    }
}

/// Puts this test process in a job of its own that lets a process leave it, once: a test harness may run the tests inside a job
/// that does not, which refuses every detached run. A process leaves every job of its chain that lets it, so a run started from
/// here leaves this one; the job is never closed and limits nothing else.
#[cfg(windows)]
fn in_a_job_that_lets_go() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let mut limits = win32job::ExtendedLimitInfo::new();
        limits.limit_breakaway_ok();
        let job = win32job::Job::create_with_limit_info(&limits).expect("a job");
        job.assign_current_process()
            .expect("this process is in the job");
        let _ = job.into_handle();
    });
}

impl Place {
    fn new(config: &str) -> Self {
        #[cfg(windows)]
        in_a_job_that_lets_go();
        let scratch = Scratch::new();
        for dir in ["home", "work", "cfg"] {
            std::fs::create_dir_all(scratch.0.join(dir)).expect("made");
        }
        std::fs::write(
            scratch.0.join("cfg").join(canoa::brand::CONFIG_FILE),
            config,
        )
        .expect("written");
        Self { scratch }
    }

    fn home(&self) -> PathBuf {
        self.scratch.0.join("home")
    }

    fn work(&self) -> PathBuf {
        self.scratch.0.join("work")
    }

    fn config(&self) -> PathBuf {
        self.scratch.0.join("cfg").join(canoa::brand::CONFIG_FILE)
    }

    /// `canoa ARGS` on this home and canoa.cfg.
    fn command(&self, args: &[&str]) -> Command {
        let mut command = host_command();
        command
            .args(args)
            .env("AGENTIC_PEER_HOME", self.home())
            .env(canoa::brand::CONFIG, self.config())
            .stdin(Stdio::null());
        command
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command(args).output().expect("the command runs")
    }

    /// `canoa run --detach` of `brief` with `more` arguments; its id.
    fn detached(&self, brief: &str, more: &[&str]) -> String {
        let file = self.scratch.0.join(format!("brief-{}.txt", nanos()));
        std::fs::write(&file, brief).expect("written");
        let work = self.work();
        let mut args = vec![
            "run",
            "--cwd",
            work.to_str().expect("text"),
            "--brief",
            file.to_str().expect("text"),
            "--detach",
        ];
        args.extend_from_slice(more);
        let output = self.run(&args);
        assert_eq!(output.status.code(), Some(0), "{}", said(&output));
        let id = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        assert!(
            !id.is_empty() && !id.contains(char::is_whitespace),
            "{}",
            said(&output)
        );
        id
    }

    /// `canoa tasks --json --all`, by id.
    fn tasks(&self) -> BTreeMap<String, Value> {
        let output = self.run(&["tasks", "--json", "--all"]);
        assert_eq!(output.status.code(), Some(0), "{}", said(&output));
        let rows: Vec<Value> = serde_json::from_slice(&output.stdout).expect("JSON");
        rows.into_iter()
            .map(|row| (row["id"].as_str().expect("an id").to_owned(), row))
            .collect()
    }
}

fn nanos() -> u128 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos())
}

fn said(output: &Output) -> String {
    format!(
        "status {:?}\nout: {}\nerr: {}",
        output.status.code(),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

/// A scripted agent `ana` and a role `r` of it.
fn scripted() -> String {
    format!(
        "[host.agents.ana]\nprogram = {}\nargs = [\"--scripted\", \"--modes=default,bypassPermissions\"]\nlisten = \"127.0.0.1:0\"\n\n\
         [host.roles.r]\nmembers = [{{ agent = \"ana\" }}]\n",
        quoted(&example("stdio_agent", false).to_string_lossy())
    )
}

/// Every file under `dir` but `runs/`, with its length and when it last changed. The home's account store, made empty when a
/// run on a home that never served opens it, is no change; a file in it is.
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
            if path == dir.join("accounts")
                && std::fs::read_dir(&path).is_ok_and(|mut inside| inside.next().is_none())
            {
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

/// Waits for the run `id` to end and checks it said `hello`.
fn waits_for_hello(place: &Place, id: &str) {
    let output = place.run(&["task", id, "--wait", "--timeout", "60"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "hello");
}

#[test]
fn a_detached_run_is_listed_after_its_caller_ended_and_waited_for_with_no_host_running() {
    let place = Place::new(&scripted());
    // The home's key, which a run makes when the home has none, as `canoa id` does.
    assert_eq!(place.run(&["id"]).status.code(), Some(0));
    let before = files(&place.home());
    let id = place.detached("Say hello", &["--role", "r"]);
    let listed = place.run(&["tasks"]);
    assert_eq!(listed.status.code(), Some(0), "{}", said(&listed));
    assert!(
        String::from_utf8_lossy(&listed.stdout).contains(&id),
        "{}",
        said(&listed)
    );
    waits_for_hello(&place, &id);
    let row = &place.tasks()[&id];
    assert_eq!(row["state"], "completed");
    assert_eq!(row["role"], "r");
    assert_eq!(row["agent"], "ana");
    assert_eq!(files(&place.home()), before, "the run wrote outside runs/");
}

#[test]
fn a_run_reads_its_brief_from_standard_input_and_waits_without_detach() {
    let place = Place::new(&scripted());
    let work = place.work();
    let mut child = place
        .command(&[
            "run",
            "--agent",
            "ana",
            "--cwd",
            work.to_str().expect("text"),
            "--brief",
            "-",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("starts");
    child
        .stdin
        .take()
        .expect("its input")
        .write_all(b"Say hello")
        .expect("written");
    let output = child.wait_with_output().expect("ends");
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "hello");
}

#[test]
fn a_run_goes_on_beside_a_host_that_holds_the_same_home() {
    let place = Place::new(&scripted());
    let mut host = place
        .command(&["serve", "--allow-empty", "--until-stdin-closes"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("the host starts");
    let ready = BufReader::new(host.stdout.take().expect("its output"))
        .lines()
        .map_while(Result::ok)
        .any(|line| line.contains("\"ready\":true"));
    assert!(ready, "the host did not say it was ready");
    let id = place.detached("Say hello", &["--role", "r"]);
    waits_for_hello(&place, &id);
    drop(host.stdin.take());
    end(&mut host);
}

#[test]
fn a_stopped_run_is_canceled_and_a_killed_runner_is_lost() {
    let place = Place::new(&scripted());
    let stopped = place.detached("Wait", &["--agent", "ana"]);
    let output = place.run(&["task", &stopped, "--stop"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    assert_eq!(place.tasks()[&stopped]["state"], "canceled");
    let output = place.run(&["task", &stopped, "--wait"]);
    assert_eq!(output.status.code(), Some(6), "{}", said(&output));

    let killed = place.detached("Wait", &["--agent", "ana"]);
    let pid = place.tasks()[&killed]["pid"]
        .as_u64()
        .expect("the runner's pid");
    kill(u32::try_from(pid).expect("a pid"));
    let started = Instant::now();
    let output = place.run(&["task", &killed, "--wait", "--timeout", "40"]);
    assert_eq!(output.status.code(), Some(3), "{}", said(&output));
    assert!(
        started.elapsed() < Duration::from_secs(30),
        "lost only after {:?}",
        started.elapsed()
    );
    assert_eq!(place.tasks()[&killed]["state"], "lost");
}

#[test]
fn a_run_with_a_timeout_that_passes_says_so_and_goes_on() {
    let place = Place::new(&scripted());
    let id = place.detached("Wait", &["--agent", "ana"]);
    let output = place.run(&["task", &id, "--wait", "--timeout", "1"]);
    assert_eq!(output.status.code(), Some(7), "{}", said(&output));
    let output = place.run(&["task", &id, "--stop"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
}

#[test]
fn the_help_says_what_a_success_means() {
    let place = Place::new(&scripted());
    let output = place.run(&["run", "--help"]);
    let help = String::from_utf8_lossy(&output.stdout);
    assert!(
        help.contains("0  completed: the agent ended its turn"),
        "{help}"
    );
    assert!(help.contains("7  --timeout passed"), "{help}");
}

#[test]
fn a_role_or_an_agent_canoa_cfg_does_not_have_is_refused() {
    let place = Place::new(&scripted());
    let work = place.work();
    let brief = place.scratch.0.join("brief.txt");
    std::fs::write(&brief, "Say hello").expect("written");
    for (flag, name) in [("--role", "nobody"), ("--agent", "nobody")] {
        let output = place.run(&[
            "run",
            flag,
            name,
            "--cwd",
            work.to_str().expect("text"),
            "--brief",
            brief.to_str().expect("text"),
        ]);
        assert_eq!(output.status.code(), Some(2), "{}", said(&output));
    }
}

/// A usage endpoint on loopback, as Claude Code's provider reads it: each login's token gets the share of its window it has used.
fn usage_standin(used: &'static [(&'static str, f64)]) -> String {
    use std::io::Read as _;
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("binds");
    let address = format!("http://{}", listener.local_addr().expect("an address"));
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            std::thread::spawn(move || {
                let mut head = Vec::new();
                let mut byte = [0_u8; 1];
                while !head.ends_with(b"\r\n\r\n") {
                    if stream.read(&mut byte).unwrap_or(0) == 0 {
                        return;
                    }
                    head.push(byte[0]);
                }
                let head = String::from_utf8_lossy(&head).into_owned();
                let body = used
                    .iter()
                    .find(|(token, _)| head.contains(&format!("Bearer {token}\r\n")))
                    .map_or_else(
                        || serde_json::json!({}),
                        |(_, used)| {
                            serde_json::json!({"five_hour": {"utilization": used, "resets_at": "2099-01-01T05:00:00Z"}})
                        },
                    )
                    .to_string();
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            });
        }
    });
    address
}

/// A login folder of Claude Code's, `name` under `dir`, holding a login whose token is `token`.
fn claude_login(dir: &Path, name: &str, token: &str) -> PathBuf {
    let folder = dir.join(name);
    std::fs::create_dir_all(&folder).expect("made");
    std::fs::write(
        folder.join(".credentials.json"),
        serde_json::json!({"claudeAiOauth": {
            "accessToken": token,
            "refreshToken": format!("{token}-refresh"),
            "expiresAt": 4_102_444_800_000_i64,
            "scopes": ["user:inference", "user:profile"],
        }})
        .to_string(),
    )
    .expect("written");
    folder
}

/// The canoa.cfg entry `name` of Claude Code (the stand-in at `program`) on the login in `folder`, reading usage at `usage`, with
/// the profile `full-access`.
fn claude_entry(name: &str, program: &Path, folder: &Path, usage: &str) -> String {
    format!(
        "[host.agents.{name}]\nharness = \"claude\"\nexecutable = {}\nlogin_dir = {}\nprofiles = [\"full-access\"]\n\
         account_settings = {{ usage_endpoint = {} }}\n\n",
        quoted(&program.to_string_lossy()),
        quoted(&folder.to_string_lossy()),
        quoted(usage)
    )
}

const FULL_ACCESS: &str = "[host.profiles.full-access]\naccess = { sandbox = \"none\", network = true, approvals = \"never\" }\n\n";

/// The stand-in copied in as Claude Code's program.
fn claude_program(place: &Place) -> PathBuf {
    let program = place
        .scratch
        .0
        .join(format!("claude{}", std::env::consts::EXE_SUFFIX));
    std::fs::copy(example("harness_standin", false), &program).expect("copied");
    program
}

/// The lines the stand-in recorded, once one satisfies `done`, within a minute.
fn recorded(record: &Path, done: impl Fn(&[Value]) -> bool) -> Vec<Value> {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let lines: Vec<Value> = std::fs::read_to_string(record)
            .unwrap_or_default()
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect();
        if done(lines.as_slice()) {
            return lines;
        }
        assert!(Instant::now() < deadline, "the stand-in recorded {lines:?}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Whether the stand-in was put in `bypassPermissions`, on its command line or by a request.
fn bypassed(line: &Value) -> bool {
    let by_request =
        line["control"] == "set_permission_mode" && line["request"]["mode"] == "bypassPermissions";
    let by_argument = line["args"].as_array().is_some_and(|args| {
        args.iter().any(|arg| {
            arg.as_str().is_some_and(|arg| {
                arg == "bypassPermissions" || arg.ends_with("=bypassPermissions")
            })
        })
    });
    by_request || by_argument
}

#[test]
fn a_run_on_an_entry_with_a_login_dir_runs_there_with_full_access_and_no_key_of_the_shell() {
    let place = Place::new("");
    let program = claude_program(&place);
    let folder = claude_login(
        &place.scratch.0.join("logins"),
        ".claude-ana",
        "fixture-ana",
    );
    let config = format!(
        "{FULL_ACCESS}{}",
        claude_entry("claude-ana", &program, &folder, "http://127.0.0.1:9")
    );
    std::fs::write(place.config(), config).expect("written");
    let record = place.scratch.0.join("record.jsonl");
    let brief = place.scratch.0.join("brief.txt");
    std::fs::write(&brief, "Say hello").expect("written");
    let work = place.work();
    let output = place
        .command(&[
            "run",
            "--agent",
            "claude-ana",
            "--cwd",
            work.to_str().expect("text"),
            "--brief",
            brief.to_str().expect("text"),
            "--detach",
        ])
        .env("STANDIN_RECORD", &record)
        .env("STANDIN_ENV", "CLAUDE_CONFIG_DIR,ANTHROPIC_API_KEY")
        .env("ANTHROPIC_API_KEY", "not-a-key")
        .output()
        .expect("runs");
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    let id = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    let lines = recorded(&record, |lines| {
        lines.iter().any(|line| line["env"].is_object()) && lines.iter().any(bypassed)
    });
    // Every program the entry started was told the folder and given no key of the shell's.
    for started in lines.iter().filter(|line| line["env"].is_object()) {
        let named = started["env"]["CLAUDE_CONFIG_DIR"]
            .as_str()
            .map(PathBuf::from);
        assert_eq!(
            named.map(|dir| std::fs::canonicalize(dir).expect("there")),
            Some(std::fs::canonicalize(&folder).expect("there")),
            "{started}"
        );
        assert_eq!(
            started["env"]["ANTHROPIC_API_KEY"],
            Value::Null,
            "{started}"
        );
        assert_eq!(started["login"], "ana", "{started}");
    }
    let output = place.run(&["task", &id, "--stop"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
}

#[test]
fn with_no_role_a_run_goes_to_the_login_with_the_most_left_that_accounts_list_shows() {
    let place = Place::new("");
    let program = claude_program(&place);
    let usage = usage_standin(&[
        ("fixture-ana", 90.0),
        ("fixture-person", 20.0),
        ("fixture-other", 50.0),
    ]);
    let logins = place.scratch.0.join("logins");
    let ana = claude_login(&logins, ".claude-ana", "fixture-ana");
    let person = claude_login(&logins, ".claude-person", "fixture-person");
    // The person's home, with Claude Code's own folder and another beside it that canoa.cfg does not name.
    let user = place.scratch.0.join("user");
    claude_login(&user, ".claude", "fixture-own");
    let other = claude_login(&user, ".claude-other", "fixture-other");
    let config = format!(
        "{FULL_ACCESS}{}{}",
        claude_entry("claude-ana", &program, &ana, &usage),
        claude_entry("claude-person", &program, &person, &usage)
    );
    // Listing asks every bundled agent whether it is signed in: Antigravity is given a folder of the test's own, so the
    // keyring is never looked at.
    std::fs::write(
        place.config(),
        format!("{config}{}", antigravity_entry(&place.scratch.0, &program)),
    )
    .expect("written");

    let output = place
        .command(&["accounts", "list"])
        .env("USERPROFILE", &user)
        .env("HOME", &user)
        .output()
        .expect("runs");
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    let listed = String::from_utf8_lossy(&output.stdout);
    let line_of = |folder: &Path| {
        listed
            .lines()
            .find(|line| {
                line.starts_with("login-dir claude ") && line.contains(&*folder.to_string_lossy())
            })
            .unwrap_or_else(|| panic!("no line for {}: {listed}", folder.display()))
            .to_owned()
    };
    assert!(
        line_of(&ana).ends_with("agent claude-ana 10.0% left"),
        "{listed}"
    );
    assert!(
        line_of(&person).ends_with("agent claude-person 80.0% left"),
        "{listed}"
    );
    let found = other.to_string_lossy().into_owned();
    let other_line = listed
        .lines()
        .find(|line| line.starts_with("login-dir claude ") && line.contains(".claude-other"))
        .unwrap_or_else(|| panic!("no line for {found}: {listed}"));
    assert!(
        other_line.ends_with(&format!("not in {} 50.0% left", canoa::brand::CONFIG_FILE)),
        "{listed}"
    );
    // The agent's own folder is its usual login, not one beside it.
    let own = format!("{} ", user.join(".claude").display());
    assert!(
        !listed
            .lines()
            .any(|line| line.starts_with("login-dir") && line.contains(&own)),
        "{listed}"
    );

    // With no role in canoa.cfg and none asked, the run goes to the login with the most left: the person's.
    std::fs::write(place.config(), &config).expect("written");
    let id = place.detached("Say hello", &[]);
    let deadline = Instant::now() + Duration::from_secs(60);
    let row = loop {
        let row = place.tasks()[&id].clone();
        if row["agent"].is_string() {
            break row;
        }
        assert!(Instant::now() < deadline, "the run chose no agent: {row}");
        std::thread::sleep(Duration::from_millis(100));
    };
    assert_eq!(row["agent"], "claude-person", "{row}");
    let output = place.run(&["task", &id, "--stop"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));

    // The folder found is added with no sign-in, and is then canoa.cfg's own; a second time it is refused.
    let output = place
        .command(&["accounts", "add", "claude-other", "--login-dir", &found])
        .output()
        .expect("runs");
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    let written = std::fs::read_to_string(place.config()).expect("read");
    assert!(written.contains("[host.agents.claude-other]"), "{written}");
    assert!(written.contains("login_dir"), "{written}");
    let output = place
        .command(&["accounts", "add", "claude-other", "--login-dir", &found])
        .output()
        .expect("runs");
    assert_eq!(output.status.code(), Some(2), "{}", said(&output));
}

/// Ends a process this test started, by its process id, and waits for it.
fn end(child: &mut Child) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while child.try_wait().expect("waits").is_none() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    if child.try_wait().expect("waits").is_none() {
        let _ = child.kill();
    }
    let _ = child.wait();
}

/// Ends the runner a test's own command started, by the process id its row recorded.
fn kill(pid: u32) {
    let status = if cfg!(windows) {
        Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .stdout(Stdio::null())
            .status()
    } else {
        Command::new("kill").args(["-9", &pid.to_string()]).status()
    };
    assert!(
        status.expect("runs").success(),
        "the runner {pid} was not ended"
    );
}

/// A caller in a job that ends every process in it when closed: the runner left the job and goes on after the job is closed
/// with the caller in it; a job that lets no process leave refuses a detached run in words, and runs inside it a run its
/// caller waits for.
#[cfg(windows)]
#[test]
fn a_run_outlives_its_callers_job_and_a_job_that_forbids_leaving_refuses_it() {
    use std::os::windows::io::AsRawHandle as _;
    let place = Place::new(&scripted());
    let start = |breakaway: bool, detach: bool, brief: &[u8]| {
        let mut limits = win32job::ExtendedLimitInfo::new();
        limits.limit_kill_on_job_close();
        if breakaway {
            limits.limit_breakaway_ok();
        }
        let job = win32job::Job::create_with_limit_info(&limits).expect("a job");
        let work = place.work();
        let mut args = vec![
            "run",
            "--agent",
            "ana",
            "--cwd",
            work.to_str().expect("text"),
            "--brief",
            "-",
        ];
        if detach {
            args.push("--detach");
        }
        // The caller reads its brief first, so it is in the job before it starts anything.
        let mut caller = place
            .command(&args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("starts");
        job.assign_process(caller.as_raw_handle() as isize)
            .expect("the caller is in the job");
        caller
            .stdin
            .take()
            .expect("its input")
            .write_all(brief)
            .expect("written");
        (job, caller)
    };
    let (job, mut caller) = start(true, false, b"Wait");
    let deadline = Instant::now() + Duration::from_secs(60);
    let id = loop {
        let running = place
            .tasks()
            .into_iter()
            .find(|(_, row)| row["state"] == "working" || row["state"] == "submitted");
        if let Some((id, _)) = running {
            break id;
        }
        assert!(Instant::now() < deadline, "the run did not start");
        std::thread::sleep(Duration::from_millis(100));
    };
    // The whole job ends, the caller with it; the runner left it.
    drop(job);
    let _ = caller.wait();
    std::thread::sleep(Duration::from_secs(1));
    let output = place.run(&["task", &id, "--stop"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));

    let (job, caller) = start(false, true, b"Wait");
    let output = caller.wait_with_output().expect("ends");
    drop(job);
    assert_eq!(output.status.code(), Some(2), "{}", said(&output));
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("job"),
        "{}",
        said(&output)
    );

    let (job, caller) = start(false, false, b"Say hello");
    let output = caller.wait_with_output().expect("ends");
    drop(job);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "hello");
}
