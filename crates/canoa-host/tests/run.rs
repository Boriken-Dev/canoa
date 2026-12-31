//! `canoa run`, `canoa tasks` and `canoa task`, through the real program on a fresh home: a run with no host running and beside
//! one, its listing after the caller ended, waiting, stopping, a runner killed, and a caller whose whole job is ended.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

#[path = "run/background.rs"]
mod background;
#[path = "run/carried.rs"]
mod carried;
#[path = "run/ends_with.rs"]
mod ends_with;
#[path = "run/failed.rs"]
mod failed;
#[path = "run/limits.rs"]
mod limits;
#[path = "run/mcp_tasks.rs"]
mod mcp_tasks;
#[path = "run/run_both_ways.rs"]
mod run_both_ways;
#[path = "run/silent.rs"]
mod silent;
mod support;
#[path = "run/turns.rs"]
mod turns;
#[path = "run/unsettled.rs"]
mod unsettled;
#[path = "run/used_up.rs"]
mod used_up;

use std::collections::BTreeMap;
use std::io::{BufRead as _, BufReader, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant, SystemTime};

use serde_json::Value;
use support::{Scratch, antigravity_entry, example, host_command, quoted};

/// The variable naming the file whose seconds a `test-clock` build adds to a run's clock.
const TEST_CLOCK: &str = "CANOA_TEST_CLOCK";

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
            .env(TEST_CLOCK, self.scratch.0.join("clock"))
            // Tests run inside a run too, whose depth is none of theirs.
            .env_remove(canoa::brand::RUN_DEPTH)
            .stdin(Stdio::null());
        command
    }

    /// Moves the run's clock `seconds` ahead of the computer's, for every process of this place from now on (a build with the
    /// `test-clock` feature reads it at each look).
    fn ahead(&self, seconds: u64) {
        std::fs::write(self.scratch.0.join("clock"), seconds.to_string()).expect("written");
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
    let shown = String::from_utf8_lossy(&output.stdout);
    assert!(
        shown.starts_with(id) && shown.ends_with("\nhello\n"),
        "{shown}"
    );
}

/// Whether a process runs as `pid`.
fn alive(pid: u64) -> bool {
    if cfg!(windows) {
        Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/NH"])
            .output()
            .is_ok_and(|output| {
                String::from_utf8_lossy(&output.stdout)
                    .split_whitespace()
                    .any(|word| word == pid.to_string())
            })
    } else {
        Command::new("kill")
            .args(["-0", &pid.to_string()])
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    }
}

/// Waits up to `limit` for `pid` to end.
fn ends_within(pid: u64, limit: Duration) -> bool {
    let until = Instant::now() + limit;
    while alive(pid) {
        if Instant::now() >= until {
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    true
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
    // The folder as programs name it, never Windows' verbatim form.
    let folder = row["folder"].as_str().expect("a folder");
    assert!(!folder.starts_with(r"\\?\"), "{folder}");
    assert_eq!(files(&place.home()), before, "the run wrote outside runs/");
    // The runner ended by itself once its task was over.
    let pid = row["pid"].as_u64().expect("the runner's pid");
    assert!(
        ends_within(pid, Duration::from_secs(30)),
        "the runner {pid} still runs"
    );
}

/// A console program that a process with no console starts gets a window of its own on the desktop, for as long as it runs.
#[test]
fn the_agent_of_a_detached_run_has_no_console_window() {
    let place = Place::new(&scripted());
    let id = place.detached("Window", &["--role", "r"]);
    let output = place.run(&["task", &id, "--wait"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("window: false"),
        "{}",
        said(&output)
    );
}

#[test]
fn a_second_runner_for_a_live_run_or_a_finished_one_is_refused() {
    let place = Place::new(&scripted());
    let id = place.detached("Wait", &["--agent", "ana"]);
    let before = place.tasks()[&id].clone();
    let again = place.run(&["run", "--runner", &id]);
    assert_eq!(again.status.code(), Some(2), "{}", said(&again));
    let row = place.tasks()[&id].clone();
    assert!(
        matches!(row["state"].as_str(), Some("submitted" | "working")),
        "{row}"
    );
    assert_eq!(row["pid"], before["pid"], "{row}");
    assert_eq!(row["claimed_by"], before["claimed_by"], "{row}");
    let output = place.run(&["task", &id, "--stop"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    let again = place.run(&["run", "--runner", &id]);
    assert_eq!(again.status.code(), Some(2), "{}", said(&again));
    assert_eq!(place.tasks()[&id]["state"], "canceled");
}

#[test]
fn a_run_that_fails_before_its_runner_answers_ends_with_its_own_status_detached_or_not() {
    // Pi names its folder by no variable, so an entry of it with a login_dir cannot be served: the runner fails as it starts.
    let place = Place::new(&format!(
        "{}\n[host.agents.pi-ana]\nharness = \"pi\"\nlogin_dir = \"logins/ana\"\n",
        scripted()
    ));
    let work = place.work();
    let brief = place.scratch.0.join("brief.txt");
    std::fs::write(&brief, "Say hello").expect("written");
    for detach in [true, false] {
        let mut args = vec![
            "run",
            "--agent",
            "pi-ana",
            "--cwd",
            work.to_str().expect("text"),
            "--brief",
            brief.to_str().expect("text"),
        ];
        if detach {
            args.push("--detach");
        }
        let output = place.run(&args);
        assert_eq!(output.status.code(), Some(1), "{}", said(&output));
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("login_dir"),
            "{}",
            said(&output)
        );
    }
}

/// The modes of what a run made, on a home a run made itself under umask 002.
#[cfg(unix)]
#[test]
fn a_run_under_umask_002_keeps_its_home_and_its_files_to_this_user() {
    use std::os::unix::fs::PermissionsExt as _;
    let place = Place::new(&scripted());
    let home = place.scratch.0.join("new-home");
    let brief = place.scratch.0.join("brief.txt");
    std::fs::write(&brief, "Say hello").expect("written");
    let work = place.work();
    let mut command = Command::new("sh");
    command
        .arg("-c")
        .arg("umask 002; exec \"$0\" \"$@\"")
        .arg(support::host_binary())
        .args([
            "run",
            "--agent",
            "ana",
            "--cwd",
            work.to_str().expect("text"),
            "--brief",
            brief.to_str().expect("text"),
        ])
        .env("AGENTIC_PEER_HOME", &home)
        .env(canoa::brand::CONFIG, place.config())
        .stdin(Stdio::null());
    let output = command.output().expect("runs");
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "hello");
    let mode = |path: &Path| {
        std::fs::metadata(path)
            .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
            .permissions()
            .mode()
            & 0o777
    };
    let runs = home.join("runs");
    assert_eq!(mode(&home), 0o700);
    assert_eq!(mode(&runs), 0o700);
    assert_eq!(mode(&runs.join("runs.sqlite3")), 0o600);
    let run = std::fs::read_dir(&runs)
        .expect("listed")
        .flatten()
        .map(|entry| entry.path())
        .find(|path| path.is_dir())
        .expect("the run's folder");
    assert_eq!(mode(&run), 0o700);
    assert_eq!(mode(&run.join("runner.log")), 0o600);
    assert!(!run.join("brief.txt").exists(), "the brief is never a file");
}

/// Two runs started at once on a home that does not exist yet: both run, and the home ends with one key.
#[test]
fn two_runs_started_at_once_on_a_new_home_make_one_key() {
    let place = Place::new(&scripted());
    let home = place.scratch.0.join("new-home");
    let brief = place.scratch.0.join("brief.txt");
    std::fs::write(&brief, "Say hello").expect("written");
    let work = place.work();
    let start = || {
        place
            .command(&[
                "run",
                "--agent",
                "ana",
                "--cwd",
                work.to_str().expect("text"),
                "--brief",
                brief.to_str().expect("text"),
            ])
            .env("AGENTIC_PEER_HOME", &home)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("starts")
    };
    let (first, second) = (start(), start());
    for child in [first, second] {
        let output = child.wait_with_output().expect("ends");
        assert_eq!(output.status.code(), Some(0), "{}", said(&output));
        assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "hello");
    }
    let keys: Vec<String> = std::fs::read_dir(&home)
        .expect("the home")
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with("identity"))
        .collect();
    assert_eq!(keys.len(), 1, "{keys:?}");
}

/// A run started from a terminal of its own (a pseudo-terminal that is the caller's controlling terminal): its runner has no
/// controlling terminal and leads a session of its own, and it goes on after the terminal closed.
#[cfg(target_os = "linux")]
#[test]
fn a_run_started_from_a_terminal_goes_on_after_it_closes_and_has_none() {
    use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};
    let place = Place::new(&scripted());
    let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).expect("a pseudo-terminal");
    grantpt(&master).expect("granted");
    unlockpt(&master).expect("unlocked");
    let name = ptsname(&master, Vec::new()).expect("its name");
    let terminal = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(name.to_str().expect("a path"))
        .expect("the terminal opens");
    let brief = place.scratch.0.join("brief.txt");
    std::fs::write(&brief, "Wait").expect("written");
    let work = place.work();
    // `setsid -c` makes the caller lead a session whose controlling terminal is its standard input: the pseudo-terminal.
    let mut caller = Command::new("setsid")
        .arg("-c")
        .arg(support::host_binary())
        .args([
            "run",
            "--agent",
            "ana",
            "--cwd",
            work.to_str().expect("text"),
            "--brief",
            brief.to_str().expect("text"),
            "--detach",
        ])
        .env("AGENTIC_PEER_HOME", place.home())
        .env(canoa::brand::CONFIG, place.config())
        .stdin(terminal.try_clone().expect("a copy"))
        .stdout(terminal.try_clone().expect("a copy"))
        .stderr(terminal)
        .spawn()
        .expect("setsid (util-linux) runs");
    let status = caller.wait().expect("the caller ends");
    assert!(status.success(), "{status}");
    // The terminal closes.
    drop(master);
    std::thread::sleep(Duration::from_secs(2));
    let (id, row) = place.tasks().into_iter().next().expect("the run is listed");
    assert_eq!(row["state"], "working", "{row}");
    let pid = row["pid"].as_u64().expect("the runner's pid");
    assert!(alive(pid), "the runner ended with the terminal");
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).expect("its stat");
    let (_, rest) = stat.rsplit_once(')').expect("a stat line");
    let fields: Vec<&str> = rest.split_whitespace().collect();
    // Field 6 is the session, field 7 the controlling terminal (0: none).
    assert_eq!(
        fields[3],
        pid.to_string(),
        "the runner leads its own session: {stat}"
    );
    assert_eq!(
        fields[4], "0",
        "the runner has a controlling terminal: {stat}"
    );
    let output = place.run(&["task", &id, "--stop"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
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
    // The task is over, so its runner ends by itself, nobody stopping it.
    let (_, row) = place.tasks().into_iter().next().expect("the run is listed");
    let runner = row["pid"].as_u64().expect("the runner's pid");
    assert!(
        ends_within(runner, Duration::from_secs(30)),
        "the runner {runner} still runs"
    );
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
    assert!(help.contains("8  --idle passed"), "{help}");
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

/// A usage endpoint on loopback, as Claude Code's provider reads it: each login's token gets the share of its window it has used,
/// after `delay`.
fn usage_standin(used: &'static [(&'static str, f64)], delay: Duration) -> String {
    timed_usage(used, delay).0
}

/// Each usage reading a stand-in was asked for: the login's token, and when.
type Asked = std::sync::Arc<std::sync::Mutex<Vec<(String, Instant)>>>;

/// [`usage_standin`], keeping what it was asked and when.
fn timed_usage(used: &'static [(&'static str, f64)], delay: Duration) -> (String, Asked) {
    use std::io::Read as _;
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("binds");
    let address = format!("http://{}", listener.local_addr().expect("an address"));
    let asked = Asked::default();
    let kept = asked.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let kept = kept.clone();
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
                let token = head
                    .split_once("Bearer ")
                    .and_then(|(_, rest)| rest.split_once('\r'))
                    .map_or_else(String::new, |(token, _)| token.to_owned());
                let used = used.iter().find(|(each, _)| *each == token);
                kept.lock()
                    .expect("not poisoned")
                    .push((token, Instant::now()));
                std::thread::sleep(delay);
                let body = used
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
    (address, asked)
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
         account_settings = {{ usage_endpoint = {}, usage_timeout_ms = 60000 }}\n\n",
        quoted(&program.to_string_lossy()),
        quoted(&folder.to_string_lossy()),
        quoted(usage)
    )
}

/// No sandbox, the network, and a question before each write: the stand-ins ask it, and the tests answer.
const FULL_ACCESS: &str = "[host.profiles.full-access]\naccess = { sandbox = \"none\", network = true, approvals = \"ask\" }\n\n";

/// [`FULL_ACCESS`] asking nothing: the agent is put in its mode that asks none, and what it asks all the same is refused.
const NEVER_ASKS: &str = "[host.profiles.full-access]\naccess = { sandbox = \"none\", network = true, approvals = \"never\" }\n\n";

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
fn a_role_member_without_a_profile_keeps_the_access_of_its_agents_first() {
    let place = Place::new("");
    let program = claude_program(&place);
    let folder = claude_login(
        &place.scratch.0.join("logins"),
        ".claude-ana",
        "fixture-ana",
    );
    let config = format!(
        "{NEVER_ASKS}{}[host.roles.r]\nmembers = [{{ agent = \"claude-ana\" }}]\n",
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
            "--role",
            "r",
            "--cwd",
            work.to_str().expect("text"),
            "--brief",
            brief.to_str().expect("text"),
            "--detach",
        ])
        .env("STANDIN_RECORD", &record)
        .output()
        .expect("runs");
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    let lines = recorded(&record, |lines| {
        lines.iter().any(|line| line["prompt"].is_string())
    });
    // The session is put in the profile's mode before its first words. The stand-in asks before it writes whatever its mode,
    // so what the program was told is what is looked at.
    assert!(
        lines
            .iter()
            .any(|line| line["control"] == "set_permission_mode"
                && line["request"]["mode"] == "bypassPermissions"),
        "its session is not in the profile's mode: {lines:?}"
    );
    let id = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    place.run(&["task", &id, "--stop"]);
}

#[test]
fn a_model_named_with_its_effort_sets_the_sessions_model_and_effort() {
    let place = Place::new("");
    let state = place.scratch.0.join("agent.json");
    // The entry's name is what says whose agent a program is.
    let config = format!(
        "[host.agents.Antigravity]\nprogram = {}\nargs = [\"--scripted\", \"--modes=default,bypassPermissions\", {}]\nlisten = \"127.0.0.1:0\"\n\n\
         [host.roles.r]\nmembers = [{{ agent = \"Antigravity\", model = \"fast-high\" }}]\n",
        quoted(&example("stdio_agent", false).to_string_lossy()),
        quoted(&format!("--state={}", state.display()))
    );
    std::fs::write(place.config(), config).expect("written");
    let brief = place.scratch.0.join("brief.txt");
    std::fs::write(&brief, "Say done").expect("written");
    let work = place.work();
    let ran = |args: &[&str]| {
        let mut all = vec!["run", "--brief", brief.to_str().expect("text")];
        all.extend_from_slice(&["--cwd", work.to_str().expect("text")]);
        all.extend_from_slice(args);
        place.run(&all)
    };
    for args in [
        &["--agent", "Antigravity", "--model", "fast-high"][..],
        &["--role", "r"],
    ] {
        let _ = std::fs::remove_file(&state);
        let output = ran(args);
        assert_eq!(output.status.code(), Some(0), "{args:?}: {}", said(&output));
        let calls = std::fs::read_to_string(&state).expect("kept");
        assert!(
            calls.contains("set model=fast\"") && calls.contains("set effort=high\""),
            "{args:?}: {calls}"
        );
    }
    let refused = ran(&[
        "--agent",
        "Antigravity",
        "--model",
        "fast-low",
        "--effort",
        "high",
    ]);
    assert_eq!(refused.status.code(), Some(2), "{}", said(&refused));
    let why = String::from_utf8_lossy(&refused.stderr);
    assert!(why.contains("low") && why.contains("high"), "{why}");
}

#[test]
fn an_effort_offered_only_once_the_model_is_set_is_taken_and_one_never_offered_is_refused() {
    let place = Place::new("");
    let state = place.scratch.0.join("agent.json");
    let config = format!(
        "[host.agents.ana]\nprogram = {}\nargs = [\"--scripted\", \"--modes=default,bypassPermissions\", \"--effort-with-model\", {}]\nlisten = \"127.0.0.1:0\"\n",
        quoted(&example("stdio_agent", false).to_string_lossy()),
        quoted(&format!("--state={}", state.display()))
    );
    std::fs::write(place.config(), config).expect("written");
    let brief = place.scratch.0.join("brief.txt");
    std::fs::write(&brief, "Say done").expect("written");
    let work = place.work();
    let ran = |effort: &str| {
        let mut args = vec!["run", "--brief", brief.to_str().expect("text")];
        args.extend_from_slice(&["--cwd", work.to_str().expect("text")]);
        args.extend_from_slice(&["--agent", "ana", "--model", "fast", "--effort", effort]);
        place.run(&args)
    };
    let taken = ran("high");
    assert_eq!(taken.status.code(), Some(0), "{}", said(&taken));
    let calls = std::fs::read_to_string(&state).expect("kept");
    assert!(calls.contains("set effort=high\""), "{calls}");
    let refused = ran("max");
    assert_eq!(refused.status.code(), Some(2), "{}", said(&refused));
    let why = String::from_utf8_lossy(&refused.stderr);
    assert!(
        why.contains("\"max\"") && why.contains("low, high"),
        "{why}"
    );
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
        "{NEVER_ASKS}{}",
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
    let output = place.run(&["task", &id, "--wait", "--timeout", "90"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
}

/// What canoa.cfg's top level holds is the default profile, of entries that name none: a run on an entry that names a profile
/// gets that one, whatever the top level has.
#[test]
fn a_run_keeps_the_profile_its_entry_names_beside_a_default_profile() {
    let place = Place::new("");
    let program = claude_program(&place);
    let folder = claude_login(
        &place.scratch.0.join("logins"),
        ".claude-ana",
        "fixture-ana",
    );
    let config = format!(
        "[profile]\ncontext = {{ text = \"Mine.\" }}\n\n{NEVER_ASKS}{}",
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
        .output()
        .expect("runs");
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    let id = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    recorded(&record, |lines| lines.iter().any(bypassed));
    let output = place.run(&["task", &id, "--wait", "--timeout", "90"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
}

/// `text` written to `path`, its folders made.
fn written(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().expect("a folder")).expect("made");
    std::fs::write(path, text).expect("written");
}

/// The overlay `engineering` as a folder of the person's own, shaped as an installed one is: a manifest with routing,
/// variables and a server, a rule and a skill. `manifest` is added to its manifest.
fn folder_overlay(place: &Place, manifest: &str) -> PathBuf {
    let folder = place.scratch.0.join("installed").join("engineering");
    let server = example("mcp_server", false);
    let file = server
        .file_name()
        .expect("a name")
        .to_string_lossy()
        .into_owned();
    std::fs::create_dir_all(folder.join("bin")).expect("made");
    std::fs::copy(&server, folder.join("bin").join(&file)).expect("copied");
    written(
        &folder.join("overlay.cfg"),
        &format!(
            "name = \"engineering\"\nrouting = [\"- ROUTE-HERE\"]\n\n[env]\nENGINEERING_NOTE = \"one\"\n\n\
             [[mcp.servers]]\nname = \"notes\"\ntransport = \"stdio\"\ncommand = \"bin/{file}\"\n{manifest}"
        ),
    );
    written(&folder.join("rules").join("ENGINEERING.md"), "- RULE-ONE\n");
    written(
        &folder.join("skills").join("checks").join("SKILL.md"),
        "---\nname: checks\ndescription: Runs the checks.\n---\nRun them.\n",
    );
    folder
}

/// The extension of a hook these tests make: PowerShell on Windows and a shell script elsewhere. A test's isolated
/// environment leaves Windows' `python` alias no runtime to start.
const SCRIPT: &str = if cfg!(windows) { "ps1" } else { "sh" };

/// The hook `hooks/NAME` of `folder`: it leaves `says` in `hook-ran.txt` of the session's folder, then writes `answer`.
fn mark_hook(folder: &Path, name: &str, says: &str, answer: &str) {
    let text = if cfg!(windows) {
        format!(
            "Set-Content -LiteralPath 'hook-ran.txt' -Value '{says}' -NoNewline\n[Console]::Out.Write('{answer}')\n"
        )
    } else {
        format!("printf '%s' '{says}' > hook-ran.txt\nprintf '%s' '{answer}'\n")
    };
    written(
        &folder.join("hooks").join(format!("{name}.{SCRIPT}")),
        &text,
    );
}

/// A canoa.cfg with `folder` as the overlay `engineering` of the profile the entry `claude-ana` names, `allowed` added
/// to that profile.
fn folder_config(place: &Place, folder: &Path, allowed: &str) -> String {
    let program = claude_program(place);
    let login = claude_login(
        &place.scratch.0.join("logins"),
        ".claude-ana",
        "fixture-ana",
    );
    format!(
        "[overlays]\nengineering = {{ dir = {} }}\n\n{}\noverlays = [\"engineering\"]\n{allowed}\n\n{}",
        quoted(&folder.to_string_lossy()),
        FULL_ACCESS.trim_end(),
        claude_entry("claude-ana", &program, &login, "http://127.0.0.1:9")
    )
}

/// One detached run of `brief`, stopped once `done` holds of what the stand-in recorded in `name`.
fn run_recorded(
    place: &Place,
    name: &str,
    brief: &str,
    done: impl Fn(&[Value]) -> bool,
) -> Vec<Value> {
    let record = place.scratch.0.join(name);
    let file = place.scratch.0.join(format!("{name}.brief"));
    written(&file, brief);
    let work = place.work();
    let output = place
        .command(&[
            "run",
            "--agent",
            "claude-ana",
            "--cwd",
            work.to_str().expect("text"),
            "--brief",
            file.to_str().expect("text"),
            "--detach",
        ])
        .env("STANDIN_RECORD", &record)
        .env("STANDIN_ENV", "ENGINEERING_OVERLAY_ROOT,ENGINEERING_NOTE")
        .output()
        .expect("runs");
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    let id = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    let lines = recorded(&record, done);
    // A run nothing is left to ask of ends by itself, before or while it is told to stop.
    let output = place.run(&["task", &id, "--stop"]);
    let ended = ["is not running", "the task has ended", "had already ended"];
    assert!(
        output.status.code() == Some(0) || ended.iter().any(|why| said(&output).contains(why)),
        "{}",
        said(&output)
    );
    lines
}

/// What the stand-in was started with for the session: the start that was given a system prompt.
fn session_start(lines: &[Value]) -> Option<&Value> {
    lines.iter().find(|line| line["system_prompt"].is_string())
}

/// Whether two paths are one folder.
fn same_folder(named: &Value, folder: &Path) -> bool {
    named.as_str().is_some_and(|named| {
        std::fs::canonicalize(named).ok() == std::fs::canonicalize(folder).ok()
    })
}

/// Whether the stand-in was given the MCP server `name`.
fn serves(line: &Value, name: &str) -> bool {
    line["mcp_servers"]
        .as_array()
        .is_some_and(|servers| servers.iter().any(|server| server == name))
}

/// A folder `[overlays]` names is read where it is, with no install record and no digest, and read again for the next
/// run.
#[test]
fn a_run_reads_a_folder_overlay_where_it_is_and_again_for_the_next_run() {
    let place = Place::new("");
    let folder = folder_overlay(&place, "");
    std::fs::write(place.config(), folder_config(&place, &folder, "")).expect("written");
    let run = |name: &str| {
        let lines = run_recorded(&place, name, "Say hello", |lines| {
            session_start(lines).is_some()
        });
        session_start(&lines).expect("a session").clone()
    };

    let first = run("first.jsonl");
    assert!(
        same_folder(&first["env"]["ENGINEERING_OVERLAY_ROOT"], &folder),
        "{first}"
    );
    assert_eq!(first["env"]["ENGINEERING_NOTE"], "one", "{first}");
    // Beside the run's own task server.
    assert!(serves(&first, "notes"), "{first}");
    assert_eq!(
        first["plugin_skills"],
        serde_json::json!(["canoa-asks", "checks"]),
        "{first}"
    );
    let context = first["system_prompt"].as_str().expect("context");
    assert!(
        context.contains("RULE-ONE") && context.contains("ROUTE-HERE"),
        "{context}"
    );

    // Another tool refreshes the folder in place.
    written(&folder.join("rules").join("ENGINEERING.md"), "- RULE-TWO\n");
    written(
        &folder.join("skills").join("more").join("SKILL.md"),
        "---\nname: more\ndescription: More.\n---\nMore.\n",
    );
    let second = run("second.jsonl");
    let context = second["system_prompt"].as_str().expect("context");
    assert!(
        context.contains("RULE-TWO") && !context.contains("RULE-ONE"),
        "{context}"
    );
    let mut skills: Vec<&str> = second["plugin_skills"]
        .as_array()
        .expect("skills")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    skills.sort_unstable();
    assert_eq!(skills, ["canoa-asks", "checks", "more"], "{second}");
}

/// The hooks of a folder overlay are off until allowed; `true` allows them at whatever the folder holds, a digest only at
/// the files it names.
#[test]
fn a_folder_overlays_hooks_run_when_allowed_with_true_or_at_their_digest() {
    let place = Place::new("");
    let manifest = format!("\n[hooks]\nprompt = {{ run = \"hooks/mark.{SCRIPT}\" }}\n");
    let folder = folder_overlay(&place, &manifest);
    let hook = |says: &str| mark_hook(&folder, "mark", says, "");
    let mark = place.work().join("hook-ran.txt");
    // The prompt hook has run by the time the agent has the prompt.
    let ran = |name: &str, allowed: &str| -> Option<String> {
        let _ = std::fs::remove_file(&mark);
        std::fs::write(place.config(), folder_config(&place, &folder, allowed)).expect("written");
        run_recorded(&place, name, "Say hello", |lines| {
            lines.iter().any(|line| line["prompt"].is_string())
        });
        std::fs::read_to_string(&mark).ok()
    };

    hook("first");
    assert_eq!(ran("off.jsonl", ""), None);
    let any = "allow_hooks = { engineering = true }";
    assert_eq!(ran("any.jsonl", any).as_deref(), Some("first"));
    let (_, digest) =
        coqui_aos::read_tree(&coqui_aos::StdFs, &folder, &coqui_aos::Settings::default())
            .expect("read");
    let pinned = format!("allow_hooks = {{ engineering = \"{}\" }}", digest.digest);
    assert_eq!(ran("pinned.jsonl", &pinned).as_deref(), Some("first"));

    hook("second");
    // At other files than those the digest names, the run is refused and the hook does not run.
    let _ = std::fs::remove_file(&mark);
    std::fs::write(place.config(), folder_config(&place, &folder, &pinned)).expect("written");
    let (output, _) = run_to_the_end(&place);
    assert_ne!(output.status.code(), Some(0), "{}", said(&output));
    assert!(!mark.exists(), "{}", said(&output));
    assert_eq!(ran("changed-any.jsonl", any).as_deref(), Some("second"));
}

/// A folder's server needs no allowance, but `allow_mcp` naming it holds it to one definition; a `pin` holds the folder
/// to one digest of its files, and a folder that is not that is left out.
#[test]
fn a_folder_overlays_server_is_held_by_allow_mcp_and_its_files_by_a_pin() {
    let place = Place::new("");
    let folder = folder_overlay(&place, "");
    let run = |name: &str, config: String| {
        std::fs::write(place.config(), config).expect("written");
        // The run's own task server marks the session's start: with the overlay left out there is no context to tell it by.
        let started = |line: &Value| serves(line, "canoa-task");
        let lines = run_recorded(&place, name, "Say hello", |lines| lines.iter().any(started));
        lines
            .into_iter()
            .find(|line| started(line))
            .expect("a session")
    };

    let other = format!("sha256:{}", "0".repeat(64));
    let held = format!("allow_mcp = {{ notes = \"{other}\" }}");
    let line = run("held.jsonl", folder_config(&place, &folder, &held));
    assert!(!serves(&line, "notes"), "{line}");
    assert_eq!(line["env"]["ENGINEERING_NOTE"], "one", "{line}");

    let (_, digest) =
        coqui_aos::read_tree(&coqui_aos::StdFs, &folder, &coqui_aos::Settings::default())
            .expect("read");
    let pinned = |pin: &str| {
        folder_config(&place, &folder, "").replace(
            "engineering = { dir = ",
            &format!("engineering = {{ pin = \"{pin}\", dir = "),
        )
    };
    let line = run("pinned.jsonl", pinned(&digest.digest.to_string()));
    assert!(serves(&line, "notes"), "{line}");
    assert_eq!(line["env"]["ENGINEERING_NOTE"], "one", "{line}");
    let line = run("other.jsonl", pinned(&other));
    assert!(!serves(&line, "notes"), "{line}");
    assert_ne!(line["env"]["ENGINEERING_NOTE"], "one", "{line}");
}

/// The `pre-tool` hook of the overlays these tests make, as a guard is declared: the kinds of tool it runs for.
const GUARD: &str = if cfg!(windows) {
    "\n[hooks]\npre-tool = { run = \"hooks/guard.ps1\", match = [\"execute\", \"other\"], timeout = 10 }\n"
} else {
    "\n[hooks]\npre-tool = { run = \"hooks/guard.sh\", match = [\"execute\", \"other\"], timeout = 10 }\n"
};

/// `hooks/guard` of `folder`: it leaves `says` in the session's folder and refuses the call.
fn guard(folder: &Path, says: &str) {
    mark_hook(
        folder,
        "guard",
        says,
        r#"{"decision":"deny","reason":"not here"}"#,
    );
}

/// Whether the host refused the call the stand-in asked about; none until it was answered.
fn allowed(lines: &[Value]) -> Option<bool> {
    lines
        .iter()
        .find(|line| line["answered"].is_string())
        .and_then(|line| line["allowed"].as_bool())
}

/// `match` names the kinds of tool a `pre-tool` hook runs for: a command is one of them, a file write is not.
#[test]
fn a_pre_tool_hook_runs_for_the_kinds_of_tool_its_match_names() {
    let place = Place::new("");
    let folder = folder_overlay(&place, GUARD);
    guard(&folder, "ran");
    let config = folder_config(&place, &folder, "allow_hooks = { engineering = true }");
    std::fs::write(place.config(), config).expect("written");
    let mark = place.work().join("hook-ran.txt");

    let lines = run_recorded(&place, "command.jsonl", "command, please", |lines| {
        allowed(lines).is_some()
    });
    assert_eq!(allowed(&lines), Some(false), "{lines:?}");
    assert!(mark.is_file(), "the guard ran");

    // An MCP server's tool is of kind `other`, so it reaches the guard: it could be a shell.
    std::fs::remove_file(&mark).expect("removed");
    let lines = run_recorded(&place, "server.jsonl", "server, please", |lines| {
        allowed(lines).is_some()
    });
    assert_eq!(allowed(&lines), Some(false), "{lines:?}");
    assert!(mark.is_file(), "the guard ran for the server's tool");

    std::fs::remove_file(&mark).expect("removed");
    // No hook answers a write, so the question waits for whoever holds the run.
    let lines = run_recorded(&place, "write.jsonl", "write, please", |_| {
        let output = place.run(&["tasks", "--json", "--all"]);
        serde_json::from_slice::<Vec<Value>>(&output.stdout)
            .is_ok_and(|rows| rows.iter().any(|row| row["state"] == "input_required"))
    });
    assert_eq!(allowed(&lines), None, "{lines:?}");
    assert!(!mark.is_file(), "the guard did not run");
}

/// An installed overlay's folder gives a run its skill, its root variable and its guard, and what another tool changes in
/// it reaches the next run with no other step.
#[test]
fn a_run_gets_a_folder_overlays_skill_root_and_guard_as_the_folder_now_stands() {
    let place = Place::new("");
    let folder = folder_overlay(&place, GUARD);
    guard(&folder, "first");
    let config = folder_config(&place, &folder, "allow_hooks = { engineering = true }");
    std::fs::write(place.config(), config).expect("written");
    let mark = place.work().join("hook-ran.txt");
    let run = |name: &str| {
        let lines = run_recorded(&place, name, "command, please", |lines| {
            allowed(lines).is_some() && session_start(lines).is_some()
        });
        assert_eq!(allowed(&lines), Some(false), "{lines:?}");
        session_start(&lines).expect("a session").clone()
    };

    let first = run("first.jsonl");
    assert!(
        same_folder(&first["env"]["ENGINEERING_OVERLAY_ROOT"], &folder),
        "{first}"
    );
    assert_eq!(
        first["plugin_skills"],
        serde_json::json!(["canoa-asks", "checks"]),
        "{first}"
    );
    assert_eq!(
        std::fs::read_to_string(&mark).ok().as_deref(),
        Some("first")
    );

    std::fs::rename(
        folder.join("skills").join("checks"),
        folder.join("skills").join("gates"),
    )
    .expect("renamed");
    written(
        &folder.join("skills").join("gates").join("SKILL.md"),
        "---\nname: gates\ndescription: Runs the gates.\n---\nRun them.\n",
    );
    guard(&folder, "second");
    let second = run("second.jsonl");
    assert_eq!(
        second["plugin_skills"],
        serde_json::json!(["canoa-asks", "gates"]),
        "{second}"
    );
    assert_eq!(
        std::fs::read_to_string(&mark).ok().as_deref(),
        Some("second")
    );
}

/// One run of `claude-ana` to its end: what the command said, and the run's row. The command it asks about is for a guard
/// to answer, so nothing waits for a person.
fn run_to_the_end(place: &Place) -> (Output, Value) {
    let work = place.work();
    let brief = place.scratch.0.join(format!("brief-{}.txt", nanos()));
    written(&brief, "command, please");
    let before = place.tasks();
    let output = place.run(&[
        "run",
        "--agent",
        "claude-ana",
        "--cwd",
        work.to_str().expect("text"),
        "--brief",
        brief.to_str().expect("text"),
    ]);
    let row = place
        .tasks()
        .into_iter()
        .find(|(id, _)| !before.contains_key(id))
        .map(|(_, row)| row)
        .expect("a row");
    (output, row)
}

/// The folder overlay `engineering` beside `gone`, whose folder is not there, both in the profile `claude-ana` names.
fn config_with_one_gone(place: &Place, folder: &Path, allowed: &str, pin: &str) -> String {
    let gone = place.scratch.0.join("installed").join("gone");
    folder_config(place, folder, allowed)
        .replace(
            "[overlays]\n",
            &format!(
                "[overlays]\ngone = {{ dir = {} }}\n",
                quoted(&gone.to_string_lossy())
            ),
        )
        .replace(
            "overlays = [\"engineering\"]",
            "overlays = [\"engineering\", \"gone\"]",
        )
        .replace(
            "engineering = { dir = ",
            &format!("engineering = {{ {pin}dir = "),
        )
}

/// A guard the person asked for that is not there refuses the run; another overlay that is left out lets it go on, and the
/// run says why in its output and its row.
#[test]
fn a_run_is_refused_without_a_guard_it_allows_and_says_what_else_it_started_without() {
    let place = Place::new("");
    let folder = folder_overlay(&place, GUARD);
    guard(&folder, "ran");
    let set = |allowed: &str, pin: &str| {
        let config = config_with_one_gone(&place, &folder, allowed, pin);
        std::fs::write(place.config(), config).expect("written");
    };

    set("allow_hooks = { engineering = true }", "");
    let (output, row) = run_to_the_end(&place);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    let why = "overlay:gone: left out: [overlays] dir names no folder that is there";
    assert!(
        String::from_utf8_lossy(&output.stderr).contains(why),
        "{}",
        said(&output)
    );
    assert_eq!(row["left_out"], serde_json::json!([why]), "{row}");
    // A wait says it too, on standard error: what it prints is the run.
    let id = row["id"].as_str().expect("an id");
    for args in [
        &["task", id, "--wait"][..],
        &["task", "wait", id],
        &["task", "wait", id, "--json"],
    ] {
        let waited = place.run(args);
        assert_eq!(waited.status.code(), Some(0), "{}", said(&waited));
        assert!(
            String::from_utf8_lossy(&waited.stderr).contains(why),
            "{args:?}: {}",
            said(&waited)
        );
    }

    set("allow_hooks = { gone = true }", "");
    let (output, row) = run_to_the_end(&place);
    assert_ne!(output.status.code(), Some(0), "{}", said(&output));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains(&format!(
            "allow_hooks names an overlay this run cannot have as allowed, so it does not start: {why}"
        )),
        "{}",
        said(&output)
    );
    assert_eq!(row["state"], "failed", "{row}");

    // A folder that is not what its pin names is left out too.
    set(
        "allow_hooks = { engineering = true }",
        &format!("pin = \"sha256:{}\", ", "0".repeat(64)),
    );
    let (output, row) = run_to_the_end(&place);
    assert_ne!(output.status.code(), Some(0), "{}", said(&output));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("overlay:engineering: left out") && stderr.contains("pin"),
        "{}",
        said(&output)
    );
    assert_eq!(row["state"], "failed", "{row}");
}

/// Hooks allowed at a digest the files no longer have refuse the run, whether or not they fail closed. Hooks that were
/// never allowed do not.
#[test]
fn a_run_is_refused_when_an_overlay_changed_since_its_hooks_were_allowed() {
    let closed = GUARD.replace("timeout = 10", "timeout = 10, on_failure = \"refuse\"");
    let why = "overlay:engineering: its files changed since its hooks were allowed";
    for manifest in [GUARD, closed.as_str()] {
        let place = Place::new("");
        let folder = folder_overlay(&place, manifest);
        guard(&folder, "ran");
        let set = |allowed: &str| {
            let config = folder_config(&place, &folder, allowed);
            std::fs::write(place.config(), config).expect("written");
        };
        let (_, digest) =
            coqui_aos::read_tree(&coqui_aos::StdFs, &folder, &coqui_aos::Settings::default())
                .expect("read");
        let pinned = format!("allow_hooks = {{ engineering = \"{}\" }}", digest.digest);

        set(&pinned);
        let (output, _) = run_to_the_end(&place);
        assert_eq!(output.status.code(), Some(0), "{}", said(&output));

        written(&folder.join("rules").join("ENGINEERING.md"), "- RULE-TWO\n");
        let (output, row) = run_to_the_end(&place);
        assert_ne!(output.status.code(), Some(0), "{}", said(&output));
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(why),
            "{}",
            said(&output)
        );
        assert_eq!(row["state"], "failed", "{row}");

        set("");
        run_recorded(&place, "never.jsonl", "command, please", |lines| {
            lines.iter().any(|line| serves(line, "canoa-task"))
        });
    }
}

/// Where no Python is installed, Windows still answers for `python` with a program that only says so: it runs no hook.
#[cfg(windows)]
#[test]
fn windows_placeholder_for_python_is_no_program_for_a_hook() {
    let place = Place::new("");
    let folder = folder_overlay(&place, "");
    written(&folder.join("hook.py"), "print()\n");
    let apps = place.scratch.0.join("Microsoft").join("WindowsApps");
    for name in ["python.cmd", "python3.cmd"] {
        written(&apps.join(name), "@exit /b 9009\r\n");
    }
    let brief = place.scratch.0.join("hello.txt");
    written(&brief, "Say hello");
    let config = folder_config(&place, &folder, "allow_hooks = { engineering = true }");
    std::fs::write(place.config(), config).expect("written");
    let output = place
        .command(&[
            "run",
            "--agent",
            "claude-ana",
            "--cwd",
            place.work().to_str().expect("text"),
            "--brief",
            brief.to_str().expect("text"),
        ])
        .env("PATH", &apps)
        .env("LOCALAPPDATA", place.scratch.0.join("none"))
        .output()
        .expect("the command runs");

    assert_ne!(output.status.code(), Some(0), "{}", said(&output));
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("overlay:engineering: hook.py needs python"),
        "{}",
        said(&output)
    );
}

/// An allowed hook whose program is not on the PATH would never run, so the run is refused, naming the program: a hook the
/// manifest declares, failing closed or not, and a `hook.<ext>` alone. Hooks that were never allowed do not.
#[test]
fn a_run_is_refused_when_no_program_here_runs_an_allowed_hook() {
    let declared = "\n[hooks]\nprompt = { run = \"hooks/guard.py\" }\n";
    let closed = "\n[hooks]\nprompt = { run = \"hooks/guard.py\", on_failure = \"refuse\" }\n";
    for (manifest, script) in [
        (declared, "hooks/guard.py"),
        (closed, "hooks/guard.py"),
        ("", "hook.py"),
    ] {
        let place = Place::new("");
        let folder = folder_overlay(&place, manifest);
        written(&folder.join(script), "print()\n");
        // A PATH with nothing on it: this host has no interpreter.
        let nowhere = place.scratch.0.join("nowhere");
        std::fs::create_dir_all(&nowhere).expect("made");
        let brief = place.scratch.0.join("hello.txt");
        written(&brief, "Say hello");
        let run = |allowed: &str| {
            let config = folder_config(&place, &folder, allowed);
            std::fs::write(place.config(), config).expect("written");
            place
                .command(&[
                    "run",
                    "--agent",
                    "claude-ana",
                    "--cwd",
                    place.work().to_str().expect("text"),
                    "--brief",
                    brief.to_str().expect("text"),
                ])
                .env("PATH", &nowhere)
                // No Store of this computer's either.
                .env("LOCALAPPDATA", &nowhere)
                .env("XDG_DATA_HOME", &nowhere)
                .output()
                .expect("the command runs")
        };

        let output = run("allow_hooks = { engineering = true }");
        assert_ne!(output.status.code(), Some(0), "{}", said(&output));
        let why = format!("overlay:engineering: {script} needs python");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(&why),
            "{}",
            said(&output)
        );

        // Never allowed, it starts, and gets as far as the agent's question, which waits for an answer (status 5).
        let output = run("");
        assert_eq!(output.status.code(), Some(5), "{}", said(&output));
    }
}

#[test]
fn check_says_why_a_named_profile_cannot_be_offered_and_exits_non_zero() {
    let agent = quoted(&example("stdio_agent", false).to_string_lossy());
    let place = Place::new(&format!(
        "[host.agents.ana]\nprogram = {agent}\nprofiles = [\"p\"]\nlisten = \"127.0.0.1:0\"\n\n\
         [host.profiles.p]\noverlays = [\"team\"]\n\n[host.profiles.q]\n\n\
         [host.roles.r]\nmembers = [{{ agent = \"ana\", profile = \"q\" }}]\n"
    ));
    let output = place.run(&["check"]);
    assert_eq!(output.status.code(), Some(2), "{}", said(&output));
    let out = String::from_utf8_lossy(&output.stdout);
    assert!(
        out.contains("problem: ana profile p: overlay:team: left out: it is not installed"),
        "{}",
        said(&output)
    );
    assert!(
        out.contains(
            "problem: ana profile q: [host.roles.r] members[0] runs on it, and the entry names p"
        ),
        "{}",
        said(&output)
    );
    // The last line says the same, without claiming that the profile is not offered at all.
    assert!(
        String::from_utf8_lossy(&output.stderr).contains(
            "a profile would not apply as written: ana, p: overlay:team: left out: it is not installed"
        ),
        "{}",
        said(&output)
    );

    let output = place.run(&["check", "--format", "json"]);
    assert_eq!(output.status.code(), Some(2), "{}", said(&output));
    let line = String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find(|line| line["problem"]["profile"] == "p")
        .unwrap_or_else(|| panic!("a problem line: {}", said(&output)));
    let problem = &line["problem"];
    assert_eq!(problem["entry"], "ana", "{line}");
    assert!(
        problem["why"]
            .as_str()
            .is_some_and(|why| why.starts_with("overlay:team: left out: it is not installed")),
        "{line}"
    );
    assert!(problem.get("named").is_none(), "{line}");
}

#[test]
fn a_run_reads_why_its_profile_cannot_be_applied() {
    let agent = quoted(&example("stdio_agent", false).to_string_lossy());
    let place = Place::new(&format!(
        "[host.agents.ana]\nprogram = {agent}\nargs = [\"--scripted\"]\nprofiles = [\"p\"]\nlisten = \"127.0.0.1:0\"\n\n\
         [host.profiles.p.env.TOKEN]\nfrom_file = \"not-there\"\n"
    ));
    let brief = place.scratch.0.join("brief.txt");
    std::fs::write(&brief, "Say hello").expect("written");
    let work = place.work();
    let output = place.run(&[
        "run",
        "--agent",
        "ana",
        "--cwd",
        work.to_str().expect("text"),
        "--brief",
        brief.to_str().expect("text"),
    ]);
    assert_ne!(output.status.code(), Some(0), "{}", said(&output));
    assert!(
        said(&output).contains("cannot be applied: profile env.TOKEN"),
        "{}",
        said(&output)
    );
}

/// An entry with no login_dir runs the program's usual login: the folder and the key the caller's environment names are not passed
/// on, the row says which login it was, and once the task is stopped the runner and the agent's programs end.
#[test]
fn a_run_on_the_usual_login_takes_no_login_of_the_callers_and_ends_when_stopped() {
    let place = Place::new("");
    let program = claude_program(&place);
    let user = place.scratch.0.join("user");
    claude_login(&user, ".claude", "fixture-own");
    let elsewhere = claude_login(
        &place.scratch.0.join("logins"),
        ".claude-other",
        "fixture-other",
    );
    let config = format!(
        "{FULL_ACCESS}[host.agents.claude-own]\nharness = \"claude\"\nexecutable = {}\nprofiles = [\"full-access\"]\n\
         account_settings = {{ usage_endpoint = \"http://127.0.0.1:9\" }}\n",
        quoted(&program.to_string_lossy())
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
            "claude-own",
            "--cwd",
            work.to_str().expect("text"),
            "--brief",
            brief.to_str().expect("text"),
            "--json",
        ])
        .env("STANDIN_RECORD", &record)
        .env("STANDIN_ENV", "CLAUDE_CONFIG_DIR,ANTHROPIC_API_KEY")
        .env("ANTHROPIC_API_KEY", "not-a-key")
        .env("CLAUDE_CONFIG_DIR", &elsewhere)
        .env("USERPROFILE", &user)
        .env("HOME", &user)
        .output()
        .expect("runs");
    // The stand-in asks before it writes, and nobody answers a run: it ends waiting for an answer (5), then is stopped.
    assert_eq!(output.status.code(), Some(5), "{}", said(&output));
    let row: Value = serde_json::from_slice(&output.stdout).expect("the row");
    assert_eq!(row["login"], "local:claude", "{row}");
    let id = row["id"].as_str().expect("its id");
    let stopped = place.run(&["task", id, "--stop"]);
    assert_eq!(stopped.status.code(), Some(0), "{}", said(&stopped));
    let lines = recorded(&record, |lines| {
        lines.iter().any(|line| line["env"].is_object())
    });
    let mut agents = Vec::new();
    for started in lines.iter().filter(|line| line["env"].is_object()) {
        assert_eq!(
            started["env"]["CLAUDE_CONFIG_DIR"],
            Value::Null,
            "{started}"
        );
        assert_eq!(
            started["env"]["ANTHROPIC_API_KEY"],
            Value::Null,
            "{started}"
        );
        agents.extend(started["pid"].as_u64());
    }
    let runner = row["pid"].as_u64().expect("the runner's pid");
    assert!(
        ends_within(runner, Duration::from_secs(30)),
        "the runner {runner} still runs"
    );
    for agent in agents {
        assert!(
            ends_within(agent, Duration::from_secs(30)),
            "the agent's program {agent} still runs"
        );
    }
}

/// Choosing a member reads each one's usage, which may take longer than a claim lasts: the run is never shown lost meanwhile,
/// and the command waiting for it gets its end.
#[test]
fn a_run_whose_choice_of_member_outlasts_a_claim_is_not_lost() {
    let place = Place::new("");
    let program = claude_program(&place);
    let usage = usage_standin(
        &[("fixture-ana", 10.0), ("fixture-person", 20.0)],
        Duration::from_secs(25),
    );
    let logins = place.scratch.0.join("logins");
    let ana = claude_login(&logins, ".claude-ana", "fixture-ana");
    let person = claude_login(&logins, ".claude-person", "fixture-person");
    std::fs::write(
        place.config(),
        format!(
            "{FULL_ACCESS}{}{}",
            claude_entry("claude-ana", &program, &ana, &usage),
            claude_entry("claude-person", &program, &person, &usage)
        ),
    )
    .expect("written");
    let brief = place.scratch.0.join("brief.txt");
    std::fs::write(&brief, "Say hello").expect("written");
    let work = place.work();
    let mut caller = place
        .command(&[
            "run",
            "--cwd",
            work.to_str().expect("text"),
            "--brief",
            brief.to_str().expect("text"),
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("starts");
    let mut states = Vec::new();
    while caller.try_wait().expect("waits").is_none() {
        let output = place.run(&["tasks", "--json", "--all"]);
        let rows: Vec<Value> = serde_json::from_slice(&output.stdout).unwrap_or_default();
        states.extend(
            rows.iter()
                .filter_map(|row| row["state"].as_str().map(str::to_owned)),
        );
        std::thread::sleep(Duration::from_millis(500));
    }
    // The stand-in asks before it writes, and nobody answers a run: its end is the question (5), reached past the choice.
    let output = caller.wait_with_output().expect("ends");
    assert_eq!(
        output.status.code(),
        Some(5),
        "{}\nstates {states:?}",
        said(&output)
    );
    assert!(!states.iter().any(|state| state == "lost"), "{states:?}");
    let (id, _) = place.tasks().into_iter().next().expect("the run is listed");
    let output = place.run(&["task", &id, "--stop"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
}

/// Antigravity's program takes its access as arguments and lists no mode that asks nothing; `held` sets the variable
/// OpenCode's access goes in, so it cannot be set as the program starts.
#[test]
fn a_run_of_an_agent_started_with_full_access_keeps_the_mode_it_opened_in() {
    let entry = |name: &str, modes: &str| {
        format!(
            "[host.agents.{name}]\nprogram = {}\nargs = [\"--scripted\", \"--modes={modes}\"]\nlisten = \"127.0.0.1:0\"\n\
             profiles = [\"full-access\", \"held\"]\n\n",
            quoted(&example("stdio_agent", false).to_string_lossy())
        )
    };
    let place = Place::new(&format!(
        "{NEVER_ASKS}[host.profiles.held]\naccess = {{ approvals = \"never\" }}\nenv.OPENCODE_PERMISSION = {{ value = \"{{}}\" }}\n\n\
         {}{}\
         [host.roles.agy]\nmembers = [{{ agent = \"Antigravity\", profile = \"full-access\" }}]\n\
         [host.roles.open]\nmembers = [{{ agent = \"OpenCode\", profile = \"full-access\" }}]\n\
         [host.roles.held]\nmembers = [{{ agent = \"OpenCode\", profile = \"held\" }}]\n",
        entry("Antigravity", "default,accept-edits,auto,plan"),
        entry("OpenCode", "build,plan"),
    ));
    for role in ["agy", "open"] {
        let id = place.detached("Say hello", &["--role", role]);
        waits_for_hello(&place, &id);
    }
    // Not detached: a run refused this early may end before `--detach` has printed its id.
    let brief = place.scratch.0.join("held.txt");
    std::fs::write(&brief, "Say hello").expect("written");
    let work = place.work();
    let output = place.run(&[
        "run",
        "--role",
        "held",
        "--cwd",
        work.to_str().expect("text"),
        "--brief",
        brief.to_str().expect("text"),
    ]);
    assert_eq!(output.status.code(), Some(2), "{}", said(&output));
    assert!(said(&output).contains("lists no mode"), "{}", said(&output));
}

/// A role whose only member has no room left ends the run with status 4, naming the member.
#[test]
fn a_role_with_no_room_left_ends_with_its_own_status() {
    let place = Place::new("");
    let program = claude_program(&place);
    let usage = usage_standin(&[("fixture-ana", 100.0)], Duration::ZERO);
    let ana = claude_login(
        &place.scratch.0.join("logins"),
        ".claude-ana",
        "fixture-ana",
    );
    std::fs::write(
        place.config(),
        format!(
            "{FULL_ACCESS}{}[host.roles.r]\nmembers = [{{ agent = \"claude-ana\" }}]\n",
            claude_entry("claude-ana", &program, &ana, &usage)
        ),
    )
    .expect("written");
    let brief = place.scratch.0.join("brief.txt");
    std::fs::write(&brief, "Say hello").expect("written");
    let work = place.work();
    let output = place.run(&[
        "run",
        "--role",
        "r",
        "--cwd",
        work.to_str().expect("text"),
        "--brief",
        brief.to_str().expect("text"),
    ]);
    assert_eq!(output.status.code(), Some(4), "{}", said(&output));
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("claude-ana"),
        "{}",
        said(&output)
    );
}

#[test]
fn with_no_role_a_run_goes_to_the_login_with_the_most_left_that_accounts_list_shows() {
    let place = Place::new("");
    let program = claude_program(&place);
    let usage = usage_standin(
        &[
            ("fixture-ana", 90.0),
            ("fixture-person", 20.0),
            ("fixture-other", 50.0),
        ],
        Duration::ZERO,
    );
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
        line_of(&ana).contains("agent claude-ana 10.0% left (read "),
        "{listed}"
    );
    assert!(
        line_of(&person).contains("agent claude-person 80.0% left (read "),
        "{listed}"
    );
    let found = other.to_string_lossy().into_owned();
    let other_line = listed
        .lines()
        .find(|line| line.starts_with("login-dir claude ") && line.contains(".claude-other"))
        .unwrap_or_else(|| panic!("no line for {found}: {listed}"));
    assert!(
        other_line.contains(&format!(
            "not in {} 50.0% left (read ",
            canoa::brand::CONFIG_FILE
        )),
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
    if cfg!(windows) {
        // taskkill's status says whether every process of the tree was ended, and one may have ended already: the runner's own
        // end is what counts.
        let _ = Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        assert!(
            ends_within(u64::from(pid), Duration::from_secs(30)),
            "the runner {pid} still runs"
        );
    } else {
        // Not waited for: until its parent collects it, an ended process still answers `kill -0`.
        let status = Command::new("kill").args(["-9", &pid.to_string()]).status();
        assert!(
            status.expect("runs").success(),
            "the runner {pid} was not ended"
        );
    }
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

/// A scripted agent `ana` and a role `r` of it whose one member takes `max` runs at once.
fn capped(max: u32) -> String {
    format!(
        "[host.agents.ana]\nprogram = {}\nargs = [\"--scripted\", \"--modes=default,bypassPermissions\"]\nlisten = \"127.0.0.1:0\"\n\n\
         [host.roles.r]\nmembers = [{{ agent = \"ana\", max_concurrent = {max} }}]\n",
        quoted(&example("stdio_agent", false).to_string_lossy())
    )
}

impl Place {
    /// `canoa run --role r` of `brief`, waited for, started now; its caller.
    fn start(&self, brief: &str) -> Child {
        let file = self.scratch.0.join(format!("brief-{}.txt", nanos()));
        std::fs::write(&file, brief).expect("written");
        let work = self.work();
        self.command(&[
            "run",
            "--role",
            "r",
            "--cwd",
            work.to_str().expect("text"),
            "--brief",
            file.to_str().expect("text"),
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("starts")
    }

    /// The row of a run whose agent works on its task, within a minute: its member was chosen and its seat taken.
    fn begun(&self) -> Value {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            if let Some((_, row)) = self
                .tasks()
                .into_iter()
                .find(|(_, row)| row["state"] == "working")
            {
                return row;
            }
            assert!(Instant::now() < deadline, "no run began");
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// `canoa roles r --json`: the role.
    fn role(&self) -> Value {
        let output = self.run(&["roles", "r", "--json"]);
        assert_eq!(output.status.code(), Some(0), "{}", said(&output));
        let listed: Value = serde_json::from_slice(&output.stdout).expect("JSON");
        listed["roles"][0].clone()
    }

    /// The seats of the home's runs, opened as any process of the home opens them.
    fn seats(&self) -> (coqui_db::records::Store, coqui_acp_seats::Seats) {
        let seats = coqui_acp_seats::Seats::new();
        let store = coqui_db::records::Store::open(
            coqui_db::Location::file(&self.home().join("runs").join("runs.sqlite3")),
            seats.schema(),
            coqui_db::Settings::default(),
        )
        .expect("the runs' database opens");
        (store, seats)
    }

    /// Moves every live seat of the home back by `by`, as if its holder had not renewed it for that long.
    fn age_seats(&self, by: Duration) -> u64 {
        let (store, seats) = self.seats();
        store
            .write(|tx| -> Result<u64, coqui_acp_seats::Error> {
                let runs: Vec<String> = seats.live(tx)?.into_iter().map(|seat| seat.run).collect();
                seats.hold(tx, &[])?.age(&runs, by)
            })
            .expect("aged")
    }
}

/// A run of an agent by its name counts on the agent's login, so a role's member on the same login has no room meanwhile.
#[test]
fn a_run_of_an_agent_by_its_name_holds_a_seat_on_its_login() {
    let place = Place::new(&capped(1));
    let id = place.detached("Wait", &["--agent", "ana"]);
    let runs = || place.role()["members"][0]["runs"].clone();
    let deadline = Instant::now() + Duration::from_secs(60);
    let row = place.begun();
    while runs() != 1 {
        assert!(Instant::now() < deadline, "no seat was held: {row}");
        std::thread::sleep(Duration::from_millis(100));
    }
    let output = place.start("Say hi").wait_with_output().expect("ended");
    assert_eq!(output.status.code(), Some(4), "{}", said(&output));

    let stopped = place.run(&["task", &id, "--stop"]);
    assert_eq!(stopped.status.code(), Some(0), "{}", said(&stopped));
    while runs() != 0 {
        assert!(Instant::now() < deadline, "the seat was not given back");
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// A member with room for one run: of two runners started at once, each a process of its own, one runs and the other ends with 4,
/// naming the member's count; once the runner that ran is killed, its seat goes with its process and the next run is taken.
#[test]
fn of_two_runs_started_at_once_on_a_member_with_room_for_one_one_runs_and_the_other_ends_with_4() {
    let place = Place::new(&capped(1));
    let mut first = place.start("Wait");
    let mut second = place.start("Wait");
    let deadline = Instant::now() + Duration::from_secs(90);
    let (refused, mut running) = loop {
        if first.try_wait().expect("waits").is_some() {
            break (first, second);
        }
        if second.try_wait().expect("waits").is_some() {
            break (second, first);
        }
        assert!(Instant::now() < deadline, "both runs went on");
        std::thread::sleep(Duration::from_millis(100));
    };
    let output = refused.wait_with_output().expect("ended");
    assert_eq!(output.status.code(), Some(4), "{}", said(&output));
    let why = String::from_utf8_lossy(&output.stderr);
    assert!(
        why.contains("AtCapacity") && why.contains("1 of 1 runs are in use") && why.contains("ana"),
        "{}",
        said(&output)
    );
    // The other runs: killed, its seat is taken away by the next take on this computer, which finds its process gone.
    let row = place.begun();
    assert_eq!(place.role()["members"][0]["runs"], 1, "{row}");
    let pid = row["pid"].as_u64().expect("the runner's pid");
    kill(u32::try_from(pid).expect("a pid"));
    assert!(
        ends_within(pid, Duration::from_secs(30)),
        "the runner {pid} still runs"
    );
    let mut next = place.start("Say hello");
    let output = loop {
        if next.try_wait().expect("waits").is_some() {
            break next.wait_with_output().expect("ended");
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "hello");
    end(&mut running);
}

/// A seat whose holder stopped renewing it (here one of another computer, which no process table here can answer for) counts
/// until it lapses, and then counts for nobody: the seat is aged in the database, not waited for.
#[test]
fn a_seat_its_holder_stopped_renewing_counts_until_it_lapses() {
    let place = Place::new(&capped(1));
    // Make the home's runs, then hold the member's one place from elsewhere.
    let output = place.run(&["tasks"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    let (store, seats) = place.seats();
    let elsewhere = coqui_acp_seats::Holder::new("runner:1:elsewhere", "another-computer", 1, 1);
    let lifetime = coqui_acp_seats::Lifetime::new(Duration::from_secs(60), Duration::from_secs(20))
        .expect("a lifetime");
    store
        .write(|tx| -> Result<(), coqui_acp_seats::Error> {
            seats
                .hold(tx, &[])?
                .keep("task-elsewhere", &elsewhere, None, "agent:ana", lifetime)
                .map(drop)
        })
        .expect("held");
    let output = place.start("Say hello").wait_with_output().expect("ended");
    assert_eq!(output.status.code(), Some(4), "{}", said(&output));
    assert_eq!(place.age_seats(Duration::from_secs(61)), 1);
    let output = place.start("Say hello").wait_with_output().expect("ended");
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "hello");
}

/// The computer's clock moves forward (or it slept) while a run goes on: its seat lapses by the database's clock, and its runner,
/// renewing late, keeps it again, so a second run still finds the member full.
#[test]
fn a_run_whose_seat_lapsed_while_it_went_on_holds_it_again() {
    let place = Place::new(&capped(1));
    let mut first = place.start("Wait");
    place.begun();
    assert_eq!(place.age_seats(Duration::from_secs(61)), 1);
    assert_eq!(place.role()["members"][0]["runs"], 0, "the seat lapsed");
    // The runner renews every 20 seconds.
    let deadline = Instant::now() + Duration::from_secs(40);
    while place.role()["members"][0]["runs"] != 1 {
        assert!(
            Instant::now() < deadline,
            "the runner did not hold its seat again"
        );
        std::thread::sleep(Duration::from_millis(500));
    }
    let output = place.start("Say hello").wait_with_output().expect("ended");
    assert_eq!(output.status.code(), Some(4), "{}", said(&output));
    let row = place.begun();
    let output = place.run(&["task", row["id"].as_str().expect("an id"), "--stop"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    end(&mut first);
}

/// A member out of usage hands the task to the next, whose brief carries the note.
#[test]
fn a_member_that_runs_out_hands_the_task_over_with_the_note() {
    let agent = quoted(&example("stdio_agent", false).to_string_lossy());
    let place = Place::new(&format!(
        "[host.agents.spent]\nprogram = {agent}\nargs = [\"--scripted\", \"--modes=default,bypassPermissions\", \"--limit=usage limit reached, try again in 5 hours\"]\n\
         listen = \"127.0.0.1:0\"\n\n\
         [host.agents.fresh]\nprogram = {agent}\nargs = [\"--scripted\", \"--modes=default,bypassPermissions\"]\nlisten = \"127.0.0.1:0\"\n\n\
         [host.roles.r]\nmembers = [{{ agent = \"spent\" }}, {{ agent = \"fresh\" }}]\n"
    ));
    let output = place.start("Say hello").wait_with_output().expect("ended");
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    let reply = String::from_utf8_lossy(&output.stdout);
    assert!(reply.starts_with("hello"), "{reply}");
    assert!(
        reply.contains("Another agent began it, the folder may hold half the work, read `git status` and `git log` first."),
        "{reply}"
    );
}

/// `canoa roles r --json` says which member serves, why each other does not, and each window its last reading gave with when it
/// was read; `--spent --project` sums the runs of that project.
#[test]
fn roles_lists_who_serves_why_not_and_the_windows_and_spent_sums_a_project() {
    let place = Place::new("");
    let program = claude_program(&place);
    let usage = usage_standin(
        &[("fixture-ana", 40.0), ("fixture-person", 100.0)],
        Duration::ZERO,
    );
    let logins = place.scratch.0.join("logins");
    let ana = claude_login(&logins, ".claude-ana", "fixture-ana");
    let person = claude_login(&logins, ".claude-person", "fixture-person");
    std::fs::write(
        place.config(),
        format!(
            "{FULL_ACCESS}{}{}[host.roles.r]\nmembers = [{{ agent = \"claude-person\" }}, {{ agent = \"claude-ana\" }}]\n",
            claude_entry("claude-ana", &program, &ana, &usage),
            claude_entry("claude-person", &program, &person, &usage)
        ),
    )
    .expect("written");
    let role = place.role();
    assert_eq!(role["serving"], "claude-ana////", "{role}");
    let members = role["members"].as_array().expect("members");
    assert_eq!(members[0]["why_not"]["kind"], "UsedUp", "{role}");
    assert_eq!(members[1]["serving"], true, "{role}");
    assert_eq!(
        members[1]["usage"]["windows"][0]["left_permille"], 600,
        "{role}"
    );
    assert_eq!(members[1]["usage"]["fresh"], true, "{role}");
    assert!(members[1]["usage"]["read_at"].is_i64(), "{role}");
    assert_eq!(members[1]["runs"], 0, "{role}");
    let text = place.run(&["roles"]);
    let text = String::from_utf8_lossy(&text.stdout);
    assert!(
        text.lines().all(|line| line.chars().count() <= 100),
        "{text}"
    );
    assert!(text.contains("60.0% left"), "{text}");

    std::fs::write(place.config(), capped(2)).expect("written");
    for project in ["p", "q"] {
        let work = place.work();
        let brief = place.scratch.0.join("hello.txt");
        std::fs::write(&brief, "Say hello").expect("written");
        let output = place.run(&[
            "run",
            "--role",
            "r",
            "--project",
            project,
            "--cwd",
            work.to_str().expect("text"),
            "--brief",
            brief.to_str().expect("text"),
        ]);
        assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    }
    let output = place.run(&["roles", "--spent", "--project", "p", "--json"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    let spent: Value = serde_json::from_slice(&output.stdout).expect("JSON");
    assert_eq!(spent["spent"][0]["runs"], 1, "{spent}");
    assert_eq!(spent["spent"][0]["key"], "ana////", "{spent}");
}

#[test]
fn claude_turn_cost_reaches_the_standalone_runs_spent_report() {
    let place = Place::new("");
    let program = claude_program(&place);
    let login = claude_login(
        &place.scratch.0.join("logins"),
        ".claude-ana",
        "fixture-ana",
    );
    let config = format!(
        "{NEVER_ASKS}{}[host.roles.r]\nmembers = [{{ agent = \"ana\" }}]\n",
        claude_entry("ana", &program, &login, "http://127.0.0.1:9")
    );
    std::fs::write(place.config(), config).expect("written");
    let output = place.start("Say hello").wait_with_output().expect("ended");
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    let output = place.run(&["roles", "--spent", "--json"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    let spent: Value = serde_json::from_slice(&output.stdout).expect("JSON");
    assert_eq!(spent["spent"][0]["priced"], 1, "{spent}");
    assert_eq!(spent["spent"][0]["unreported"], 0, "{spent}");
    assert_eq!(spent["spent"][0]["micro_usd"], 0, "{spent}");
}

/// Four members, three at one priority: with `priority, headroom` a run goes to the least used of the three, and to the fourth
/// only once all three are out.
#[test]
fn priority_then_headroom_takes_the_least_used_of_the_first_and_the_fourth_only_when_they_are_out()
{
    let place = Place::new("");
    let program = claude_program(&place);
    let run_on = |used: &'static [(&'static str, f64)]| {
        let usage = usage_standin(used, Duration::ZERO);
        let logins = place.scratch.0.join(format!("logins-{}", nanos()));
        let mut config = FULL_ACCESS.to_owned();
        for name in ["a", "b", "c", "d"] {
            let folder = claude_login(
                &logins,
                &format!(".claude-{name}"),
                &format!("fixture-{name}"),
            );
            config.push_str(&claude_entry(
                &format!("claude-{name}"),
                &program,
                &folder,
                &usage,
            ));
        }
        config.push_str(
            "[host.roles.r]\nstrategy = [\"priority\", \"headroom\"]\nmembers = [\
             { agent = \"claude-a\", priority = 2 }, { agent = \"claude-b\", priority = 2 }, \
             { agent = \"claude-c\", priority = 2 }, { agent = \"claude-d\", priority = 1 }]\n",
        );
        std::fs::write(place.config(), config).expect("written");
        let id = place.detached("Say hello", &["--role", "r"]);
        let deadline = Instant::now() + Duration::from_secs(60);
        let row = loop {
            let row = place.tasks()[&id].clone();
            if row["agent"].is_string() || row["state"] == "rejected" {
                break row;
            }
            assert!(Instant::now() < deadline, "the run chose no agent: {row}");
            std::thread::sleep(Duration::from_millis(100));
        };
        let _ = place.run(&["task", &id, "--stop"]);
        row["agent"].as_str().unwrap_or_default().to_owned()
    };
    assert_eq!(
        run_on(&[
            ("fixture-a", 50.0),
            ("fixture-b", 10.0),
            ("fixture-c", 30.0),
            ("fixture-d", 0.0)
        ]),
        "claude-b"
    );
    assert_eq!(
        run_on(&[
            ("fixture-a", 100.0),
            ("fixture-b", 100.0),
            ("fixture-c", 100.0),
            ("fixture-d", 90.0)
        ]),
        "claude-d"
    );
}

/// A session the person starts on a member's login counts as one of its runs, and is never refused for the count: a second
/// one goes over the cap. The host and a runner count the same runs, so a role's task finds the member full.
#[test]
fn a_persons_sessions_count_on_their_login_go_over_its_cap_and_a_runner_counts_them() {
    use canoa_host::{ServeOptions, Serving};
    let place = Place::new(&capped(1));
    let config = canoa_host::Config::from_str_in(
        &std::fs::read_to_string(place.config()).expect("read"),
        &place.scratch.0.join("cfg"),
    )
    .expect("parses");
    let home = canoa_host::Home::at(place.home());
    let identity = home.identity(Some(support::method())).expect("an identity");
    let options = ServeOptions::new(support::host_binary()).with_state_dir(home.dir());
    let serving = Serving::bind(&config, identity, home.store(), &options).expect("it binds");
    let (local, stopper) = (serving.local(), serving.stopper());
    let running = std::thread::spawn(move || serving.run());
    let work = place.work();
    let session = |id: u64| {
        let link = local.open("ana").expect("a link");
        for message in [
            serde_json::json!({"jsonrpc": "2.0", "id": id, "method": "initialize", "params": {"protocolVersion": 1}}),
            serde_json::json!({"jsonrpc": "2.0", "id": id + 1, "method": "session/new",
                "params": {"cwd": work.to_string_lossy(), "mcpServers": []}}),
        ] {
            link.send(message.to_string().as_bytes()).expect("sent");
            let answer: Value = serde_json::from_slice(
                &link
                    .receive(Some(Duration::from_secs(30)))
                    .expect("an answer")
                    .expect("not closed"),
            )
            .expect("JSON");
            assert!(answer["result"].is_object(), "{answer}");
        }
        link
    };
    let first = session(1);
    assert_eq!(place.role()["members"][0]["runs"], 1);
    let second = session(10);
    assert_eq!(
        place.role()["members"][0]["runs"],
        2,
        "the person's second session is over the cap"
    );
    let output = place.start("Say hello").wait_with_output().expect("ended");
    assert_eq!(output.status.code(), Some(4), "{}", said(&output));
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("2 of 1 runs are in use"),
        "{}",
        said(&output)
    );
    first.close();
    second.close();
    let deadline = Instant::now() + Duration::from_secs(20);
    while place.role()["members"][0]["runs"] != 0 {
        assert!(
            Instant::now() < deadline,
            "the sessions' seats were not given back"
        );
        std::thread::sleep(Duration::from_millis(200));
    }
    stopper.stop();
    running.join().expect("the host ends");
}

/// A host whose runs' database cannot be opened serves as before and says so once in its log; `canoa roles` says so too.
#[test]
fn a_host_whose_runs_cannot_be_opened_serves_and_says_so_once() {
    let place = Place::new(&capped(1));
    std::fs::write(place.home().join("runs"), "not a folder").expect("written");
    let log = place.scratch.0.join("host.log");
    let mut host = place
        .command(&["serve", "--allow-empty", "--until-stdin-closes"])
        .env("CANOA_LOG", "info")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(std::fs::File::create(&log).expect("made"))
        .spawn()
        .expect("the host starts");
    let ready = BufReader::new(host.stdout.take().expect("its output"))
        .lines()
        .map_while(Result::ok)
        .any(|line| line.contains("\"ready\":true"));
    assert!(ready, "the host did not say it was ready");
    drop(host.stdin.take());
    end(&mut host);
    let written = std::fs::read_to_string(&log).expect("read");
    assert_eq!(
        written
            .matches("the runs' database cannot be opened")
            .count(),
        1,
        "{written}"
    );
    let output = place.run(&["roles", "r"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("could not be opened"),
        "{}",
        said(&output)
    );
}

/// `accounts list` shows what the home last read of each login and makes nothing in a home that has no runs.
#[test]
fn accounts_list_makes_no_runs_database_in_a_home_that_has_none() {
    let place = Place::new(&capped(1));
    let output = place.run(&["accounts", "list", "--format", "json"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    assert!(
        !place.home().join("runs").exists(),
        "the listing made the runs' folder"
    );
}

/// Every agent a run starts is told how deep in runs it is, also one whose entry has a profile, which makes its environment.
#[test]
fn a_runs_agent_is_told_how_deep_it_is_with_and_without_a_profile() {
    let entry = |name: &str, profiles: &str| {
        format!(
            "[host.agents.{name}]\nprogram = {}\nargs = [\"--scripted\", \"--modes=default,bypassPermissions\"]\nlisten = \"127.0.0.1:0\"\n{profiles}\n",
            quoted(&example("stdio_agent", false).to_string_lossy())
        )
    };
    let place = Place::new("");
    let program = claude_program(&place);
    let folder = claude_login(
        &place.scratch.0.join("logins"),
        ".claude-ana",
        "fixture-ana",
    );
    std::fs::write(
        place.config(),
        format!(
            "{FULL_ACCESS}{}{}{}",
            entry("plain", ""),
            entry("profiled", "profiles = [\"full-access\"]\n"),
            claude_entry("claude-ana", &program, &folder, "http://127.0.0.1:9"),
        ),
    )
    .expect("written");
    for agent in ["plain", "profiled"] {
        let told = place.scratch.0.join(format!("depth-{agent}"));
        let brief = format!("EnvTo {} {}", canoa::brand::RUN_DEPTH, told.display());
        let id = place.detached(&brief, &["--agent", agent]);
        let output = place.run(&["task", &id, "--wait", "--timeout", "60"]);
        assert_eq!(output.status.code(), Some(0), "{}", said(&output));
        assert_eq!(
            std::fs::read_to_string(&told).expect("written"),
            "1",
            "{agent}"
        );
    }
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
        .env("STANDIN_ENV", canoa::brand::RUN_DEPTH)
        .output()
        .expect("runs");
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    let id = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    // The program that holds the session, which is the one whose shell the agent's commands run in.
    let session = |line: &Value| {
        line["env"].is_object()
            && line["args"].as_array().is_some_and(|args| {
                args.iter()
                    .filter_map(Value::as_str)
                    .any(|arg| arg.starts_with("--session-id"))
            })
    };
    let lines = recorded(&record, |lines| lines.iter().any(session));
    for started in lines.iter().filter(|line| session(line)) {
        assert_eq!(started["env"][canoa::brand::RUN_DEPTH], "1", "{started}");
    }
    let output = place.run(&["task", &id, "--stop"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
}

/// What the agent said before a tool call is no part of the run's reply, which is its last message; the row keeps all of it.
#[test]
fn a_runs_reply_is_what_its_agent_said_after_its_last_tool_call() {
    let place = Place::new(&scripted());
    let row = |id: &str| -> Value {
        let output = place.run(&["task", id, "--json"]);
        assert_eq!(output.status.code(), Some(0), "{}", said(&output));
        serde_json::from_slice(&output.stdout).expect("the row")
    };
    let id = place.detached(
        "Narrate I will look first. | The file is there.",
        &["--role", "r"],
    );
    let output = place.run(&["task", &id, "--wait", "--timeout", "60"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    let shown = String::from_utf8_lossy(&output.stdout);
    // The first line is the run's row, whose title is the brief.
    let (_, after) = shown.split_once('\n').expect("the row");
    let more = format!(
        "[more was said before this reply: {} task {id} --json has all of it, under from_agent.said]",
        canoa::brand::PROGRAM
    );
    assert_eq!(after, format!("The file is there.\n{more}\n"), "{shown}");
    let kept = row(&id);
    assert_eq!(kept["reply"], "The file is there.", "{kept}");
    assert_eq!(
        kept["from_agent"]["said"], "I will look first.\n\nThe file is there.",
        "{kept}"
    );
    // A reply of one message is not kept twice.
    let id = place.detached("Say hello", &["--role", "r"]);
    waits_for_hello(&place, &id);
    assert_eq!(row(&id)["from_agent"]["said"], Value::Null);
}

/// A login folder is shown by its plain path. What the host keeps is the file system's own name of it, which on Windows begins
/// `\\?\`.
#[test]
fn a_login_folder_is_shown_by_its_plain_path() {
    let place = Place::new("");
    let program = claude_program(&place);
    let folder = claude_login(
        &place.scratch.0.join("logins"),
        ".claude-ana",
        "fixture-ana",
    );
    std::fs::write(
        place.config(),
        format!(
            "{FULL_ACCESS}{}[host.roles.r]\nmembers = [{{ agent = \"claude-ana\" }}]\n",
            claude_entry("claude-ana", &program, &folder, "http://127.0.0.1:9")
        ),
    )
    .expect("written");
    let id = place.detached("Say hello", &["--role", "r"]);
    for args in [
        &["tasks"][..],
        &["tasks", "--json", "--all"],
        &["task", &id],
        &["roles"],
        &["roles", "--json"],
        &["accounts", "list"],
        &["accounts", "list", "--format", "json"],
    ] {
        let output = place.run(args);
        // `task ID` ends with 5 when the run waits on its agent's question.
        let asked = args[0] == "task" && output.status.code() == Some(5);
        assert!(
            output.status.success() || asked,
            "{args:?} {}",
            said(&output)
        );
        let shown = String::from_utf8_lossy(&output.stdout);
        // As text, and as JSON writes it.
        assert!(
            !shown.contains(r"\\?\") && !shown.contains(r"\\\\?\\"),
            "{args:?}: {shown}"
        );
        // The login is there to be shown: a narrow listing cuts the folder's end.
        assert!(
            shown.contains("local:claude:") || shown.contains(".claude-ana"),
            "{args:?}: {shown}"
        );
    }
    let output = place.run(&["task", &id, "--stop"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
}

/// A role of four Claude logins: the first by priority has nothing left, the next two share a priority, the last is below them.
fn four_logins(place: &Place, usage: &str) -> String {
    let program = claude_program(place);
    let logins = place.scratch.0.join("logins");
    let mut config = FULL_ACCESS.to_owned();
    for name in ["out", "ana", "person", "low"] {
        let folder = claude_login(
            &logins,
            &format!(".claude-{name}"),
            &format!("fixture-{name}"),
        );
        config.push_str(&claude_entry(
            &format!("claude-{name}"),
            &program,
            &folder,
            usage,
        ));
    }
    config.push_str(
        "[host.roles.r]\nmembers = [{ agent = \"claude-out\", priority = 3 }, { agent = \"claude-ana\", priority = 2 }, \
         { agent = \"claude-person\", priority = 2 }, { agent = \"claude-low\", priority = 1 }]\n",
    );
    config
}

const FOUR: &[(&str, f64)] = &[
    ("fixture-out", 100.0),
    ("fixture-ana", 10.0),
    ("fixture-person", 20.0),
    ("fixture-low", 5.0),
];

/// How long each usage reading of these tests takes: two readings that began closer together than this ran at once.
const READING: Duration = Duration::from_secs(5);

/// When each login's usage was asked for.
fn asked_for(asked: &Asked, token: &str) -> Vec<Instant> {
    asked
        .lock()
        .expect("not poisoned")
        .iter()
        .filter(|(each, _)| each == token)
        .map(|(_, at)| *at)
        .collect()
}

fn apart(first: Instant, second: Instant) -> Duration {
    first
        .saturating_duration_since(second)
        .max(second.saturating_duration_since(first))
}

#[test]
fn a_run_reads_at_once_the_members_that_may_serve_and_no_other_and_starts_one() {
    let (usage, asked) = timed_usage(FOUR, READING);
    let place = Place::new("");
    std::fs::write(place.config(), four_logins(&place, &usage)).expect("written");
    let record = place.scratch.0.join("record.jsonl");
    let brief = place.scratch.0.join("brief.txt");
    std::fs::write(&brief, "Say hello").expect("written");
    let work = place.work();
    let output = place
        .command(&[
            "run",
            "--role",
            "r",
            "--cwd",
            work.to_str().expect("text"),
            "--brief",
            brief.to_str().expect("text"),
            "--detach",
        ])
        .env("STANDIN_RECORD", &record)
        .output()
        .expect("runs");
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    let id = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    let session = |line: &Value| {
        line["args"].as_array().is_some_and(|args| {
            args.iter()
                .filter_map(Value::as_str)
                .any(|arg| arg.starts_with("--session-id"))
        })
    };
    let lines = recorded(&record, |lines| lines.iter().any(session));
    // Each that may serve is read once; the one below them is never read.
    let [out, ana, person, low] = [
        "fixture-out",
        "fixture-ana",
        "fixture-person",
        "fixture-low",
    ]
    .map(|token| asked_for(&asked, token));
    assert_eq!(
        [out.len(), ana.len(), person.len(), low.len()],
        [1, 1, 1, 0]
    );
    assert!(
        apart(ana[0], person[0]) < READING,
        "read one after the other: {:?}",
        apart(ana[0], person[0])
    );
    let started: Vec<&Value> = lines.iter().filter(|line| session(line)).collect();
    assert_eq!(started.len(), 1, "{lines:?}");
    assert_eq!(started[0]["login"], "ana", "{lines:?}");
    let output = place.run(&["task", &id, "--stop"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
}

#[test]
fn a_listing_of_the_roles_reads_each_members_usage_once_and_at_once() {
    let (usage, asked) = timed_usage(FOUR, READING);
    let place = Place::new("");
    std::fs::write(place.config(), four_logins(&place, &usage)).expect("written");
    let output = place.run(&["roles"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    let times: Vec<Vec<Instant>> = FOUR
        .iter()
        .map(|(token, _)| asked_for(&asked, token))
        .collect();
    assert!(times.iter().all(|each| each.len() == 1), "{times:?}");
    let first = times.iter().map(|each| each[0]).min().expect("four");
    let last = times.iter().map(|each| each[0]).max().expect("four");
    assert!(
        apart(first, last) < READING,
        "read one after the other: {:?}",
        apart(first, last)
    );
}

/// A run of the role `r`, whose member's program is given ten seconds to answer its first request and does not answer it the
/// first `silent` times; what the run answered and what the stand-in recorded.
fn silent_run(place: &Place, silent: usize) -> (Output, Vec<Value>) {
    let program = claude_program(place);
    let folder = claude_login(
        &place.scratch.0.join("logins"),
        ".claude-ana",
        "fixture-ana",
    );
    std::fs::write(
        place.config(),
        format!(
            "{FULL_ACCESS}{}[host.agents.claude-ana.settings]\ninitialize_timeout_ms = 10000\n\n\
             [host.roles.r]\nmembers = [{{ agent = \"claude-ana\" }}]\n",
            claude_entry("claude-ana", &program, &folder, "http://127.0.0.1:9")
        ),
    )
    .expect("written");
    let brief = place.scratch.0.join("brief.txt");
    std::fs::write(&brief, "Say hello").expect("written");
    let record = place.scratch.0.join("record.jsonl");
    let work = place.work();
    let output = place
        .command(&[
            "run",
            "--role",
            "r",
            "--cwd",
            work.to_str().expect("text"),
            "--brief",
            brief.to_str().expect("text"),
        ])
        .env("STANDIN_RECORD", &record)
        .env("STANDIN_SILENT_STARTS", silent.to_string())
        .output()
        .expect("runs");
    let lines = recorded(&record, |_| true);
    (output, lines)
}

/// A program that does not answer before it was sent anything is started once more, on the same member and login.
#[test]
fn a_run_whose_program_does_not_answer_is_tried_once_more() {
    let place = Place::new("");
    let (output, lines) = silent_run(&place, 1);
    // The second program was sent the brief and asks before it writes, which nobody answers: 5.
    assert_eq!(output.status.code(), Some(5), "{}", said(&output));
    let count = |key: &str| lines.iter().filter(|line| !line[key].is_null()).count();
    assert_eq!((count("silent"), count("prompt")), (1, 1), "{lines:?}");
    let tasks = place.tasks();
    let (id, row) = tasks.first_key_value().expect("the run");
    assert_eq!(
        (tasks.len(), &row["agent"]),
        (1, &Value::from("claude-ana")),
        "{row}"
    );
    let output = place.run(&["task", id, "--stop"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
}

/// Once: a program silent both times fails the run, and nothing of the brief was sent to either.
#[test]
fn a_run_whose_program_never_answers_fails_after_the_second_start() {
    let place = Place::new("");
    let (output, lines) = silent_run(&place, 9);
    // Nothing was done: a script reads that in one word and a status of its own.
    assert_eq!(output.status.code(), Some(11), "{}", said(&output));
    assert!(
        said(&output).contains("did not answer a control request within 10s"),
        "{}",
        said(&output)
    );
    let tasks = place.tasks();
    let (_, row) = tasks.first_key_value().expect("the run");
    assert_eq!(row["why"], "not started", "{row}");
    let count = |key: &str| lines.iter().filter(|line| !line[key].is_null()).count();
    assert_eq!((count("silent"), count("prompt")), (2, 0), "{lines:?}");
}

/// Two scripted agents, `ana` before `bo` in the role `r`; `bo` takes one run at a time.
fn two_members() -> String {
    let program = quoted(&example("stdio_agent", false).to_string_lossy());
    let agent = |name: &str| {
        format!(
            "[host.agents.{name}]\nprogram = {program}\nargs = [\"--scripted\", \"--modes=default,bypassPermissions\"]\nlisten = \"127.0.0.1:0\"\n\n"
        )
    };
    format!(
        "{}{}[host.roles.r]\nmembers = [\n  {{ agent = \"ana\", priority = 2 }},\n  {{ agent = \"bo\", priority = 1, max_concurrent = 1 }},\n]\n",
        agent("ana"),
        agent("bo")
    )
}

/// `--not` keeps a member out of one run; the next run takes it, and a follow-up goes on as any does.
#[test]
fn a_member_left_out_of_a_run_does_not_take_it() {
    let place = Place::new(&two_members());
    let left = place.detached("Say hello", &["--role", "r", "--not", "ana"]);
    waits_for_hello(&place, &left);
    let usual = place.detached("Say hello", &["--role", "r"]);
    waits_for_hello(&place, &usual);
    let tasks = place.tasks();
    assert_eq!(
        (&tasks[&left]["agent"], &tasks[&usual]["agent"]),
        (&Value::from("bo"), &Value::from("ana"))
    );
    let output = place.run(&["task", &left, "--send", "Say hello"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    let tasks = place.tasks();
    let (next, row) = tasks
        .iter()
        .find(|(_, row)| row["follows"] == left.as_str())
        .expect("the follow-up");
    assert_eq!(row["agent"], "bo", "{row}");
    waits_for_hello(&place, next);
}

/// With every member left out or full the run ends with 4, saying which were left out.
#[test]
fn a_run_with_every_member_left_out_or_full_ends_with_4_and_says_which() {
    let place = Place::new(&two_members());
    let brief = place.scratch.0.join("brief.txt");
    std::fs::write(&brief, "Say hello").expect("written");
    let work = place.work();
    let refused = |not: &[&str]| {
        let mut args = vec![
            "run",
            "--role",
            "r",
            "--cwd",
            work.to_str().expect("text"),
            "--brief",
            brief.to_str().expect("text"),
        ];
        args.extend(not.iter().flat_map(|name| ["--not", name]));
        let output = place.run(&args);
        assert_eq!(output.status.code(), Some(4), "{}", said(&output));
        String::from_utf8_lossy(&output.stderr).into_owned()
    };
    let none = refused(&["ana", "bo"]);
    assert!(
        none.contains("no member of role r is left to take the run; left out of this run: ana, bo"),
        "{none}"
    );
    // `bo` holds its one place while its task waits.
    let held = place.detached("Wait", &["--role", "r", "--not", "ana"]);
    let full = refused(&["ana"]);
    assert!(
        full.contains("AtCapacity") && full.contains("left out of this run: ana"),
        "{full}"
    );
    let output = place.run(&["task", &held, "--stop"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
}

/// `task ID --send --not` sets what the follow-up leaves out anew, `--not none` clears it, and a refusal that a left-out member
/// caused names the option.
#[test]
fn a_follow_up_says_anew_what_it_leaves_out() {
    let place = Place::new(&two_members());
    let first = place.detached("Say hello", &["--role", "r", "--not", "ana"]);
    waits_for_hello(&place, &first);
    // `bo` holds its one place, so the follow-up that still leaves `ana` out has nowhere to go.
    let held = place.detached("Wait", &["--role", "r", "--not", "ana"]);
    let output = place.run(&["task", &first, "--send", "Say hello"]);
    assert_eq!(output.status.code(), Some(4), "{}", said(&output));
    let why = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(
        why.contains("left out of this run: ana") && why.contains("--not none"),
        "{why}"
    );
    let next = |from: &str, more: &[&str]| {
        let mut args = vec!["task", from, "--send", "Say hello"];
        args.extend_from_slice(more);
        let output = place.run(&args);
        assert_eq!(output.status.code(), Some(0), "{}", said(&output));
        let id = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        // A member that takes the run over is told of the task, so its reply is more than the word.
        let output = place.run(&["task", &id, "--wait", "--timeout", "60"]);
        assert_eq!(output.status.code(), Some(0), "{}", said(&output));
        id
    };
    let cleared = next(&first, &["--not", "none"]);
    assert_eq!(place.tasks()[&cleared]["agent"], "ana");
    let output = place.run(&["task", &held, "--stop"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    // The stopped run's seat is given back as its runner ends, which may come just after its row said it was canceled.
    let anew = next(&cleared, &["--not", "ana", "--wait-for-room"]);
    assert_eq!(place.tasks()[&anew]["agent"], "bo");
    // The follow-up's follow-up keeps the list it was given: with `bo` held again, `ana` is still left out.
    let held = place.detached("Wait", &["--role", "r", "--not", "ana"]);
    let output = place.run(&["task", &anew, "--send", "Say hello"]);
    assert_eq!(output.status.code(), Some(4), "{}", said(&output));
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("left out of this run: ana"),
        "{}",
        said(&output)
    );
    let output = place.run(&["task", &held, "--stop"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
}

/// What `--send --not` cannot do is refused with 2, and nothing is sent.
#[test]
fn a_follow_up_refuses_a_list_it_cannot_take() {
    let place = Place::new(&two_members());
    let working = place.detached("Wait", &["--role", "r"]);
    let ended = place.detached("Say hello", &["--role", "r"]);
    waits_for_hello(&place, &ended);
    for (args, why) in [
        (
            vec![&working, "--send", "Say hello", "--not", "ana"],
            "is still going",
        ),
        (
            vec![&ended, "--send", "Say hello", "--not", "Bo"],
            "no agent entry or account \"Bo\"",
        ),
        (
            vec![
                &ended,
                "--send",
                "Say hello",
                "--not",
                "none",
                "--not",
                "bo",
            ],
            "stands alone",
        ),
        (vec![&ended, "--not", "bo"], "--send"),
    ] {
        let mut all = vec!["task"];
        all.extend(args.iter().map(AsRef::<str>::as_ref));
        let output = place.run(&all);
        assert_eq!(output.status.code(), Some(2), "{}", said(&output));
        assert!(said(&output).contains(why), "{}", said(&output));
    }
    assert_eq!(place.tasks().len(), 2);
    let output = place.run(&["task", &working, "--stop"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
}

/// A name the role has no member on leaves nothing out: the run starts, with a warning.
#[test]
fn a_name_left_out_that_no_member_of_the_role_runs_on_is_warned_of() {
    let agent = quoted(&example("stdio_agent", false).to_string_lossy());
    let place = Place::new(&format!(
        "{}[host.agents.cy]\nprogram = {agent}\nargs = [\"--scripted\"]\nlisten = \"127.0.0.1:0\"\n",
        two_members()
    ));
    let brief = place.scratch.0.join("brief.txt");
    std::fs::write(&brief, "Say hello").expect("written");
    let output = place.run(&[
        "run",
        "--role",
        "r",
        "--not",
        "cy",
        "--detach",
        "--cwd",
        place.work().to_str().expect("text"),
        "--brief",
        brief.to_str().expect("text"),
    ]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("no member of role r runs on \"cy\""),
        "{}",
        said(&output)
    );
    let id = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    waits_for_hello(&place, &id);
    assert_eq!(place.tasks()[&id]["agent"], "ana");
}

/// A name canoa.cfg does not have would leave nothing out, and `--not` is a role's.
#[test]
fn a_name_left_out_that_nothing_has_is_refused_and_an_agent_run_takes_none() {
    let place = Place::new(&two_members());
    let brief = place.scratch.0.join("brief.txt");
    std::fs::write(&brief, "Say hello").expect("written");
    let work = place.work();
    for (args, why) in [
        (
            ["--role", "r", "--not", "Bo"],
            "no agent entry or account \"Bo\"",
        ),
        (["--agent", "ana", "--not", "bo"], "cannot be used with"),
    ] {
        let mut all = vec![
            "run",
            "--cwd",
            work.to_str().expect("text"),
            "--brief",
            brief.to_str().expect("text"),
        ];
        all.extend(args);
        let output = place.run(&all);
        assert_eq!(output.status.code(), Some(2), "{}", said(&output));
        assert!(said(&output).contains(why), "{}", said(&output));
    }
    assert!(place.tasks().is_empty());
}
