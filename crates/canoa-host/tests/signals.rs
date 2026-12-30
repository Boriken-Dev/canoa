//! What the system's request to end does to `canoa`: the orderly stop, its agents and what they started ended with it,
//! and the status of a program ended by that request.
#![cfg(unix)]
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

mod support;

use std::io::{BufRead as _, BufReader};
use std::os::unix::process::ExitStatusExt as _;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use support::{Host, Scratch, WAIT, example, host_command, method, quoted, running, with_link};

const INTERRUPT: i32 = 2;
const TERMINATE: i32 = 15;

/// Past the host's own limit on an orderly stop, and below the limit after which it ends without one.
const ORDERLY: Duration = Duration::from_secs(7);

fn send(pid: u32, signal: i32) {
    let sent = Command::new("kill")
        .arg(format!("-{signal}"))
        .arg(pid.to_string())
        .status()
        .expect("kill runs");
    assert!(sent.success(), "{sent:?}");
}

fn ends_within(pid: u32, limit: Duration) -> bool {
    let until = Instant::now() + limit;
    while running(pid) && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(50));
    }
    !running(pid)
}

fn status_within(child: &mut Child, limit: Duration) -> ExitStatus {
    let until = Instant::now() + limit;
    loop {
        if let Some(status) = child.try_wait().expect("its status") {
            return status;
        }
        if Instant::now() >= until {
            let _ = child.kill();
            panic!("still running after {limit:?}");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The lines `child` prints, as they come.
fn lines(child: &mut Child) -> mpsc::Receiver<String> {
    let stdout = child.stdout.take().expect("its output");
    let (send, received) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if send.send(line).is_err() {
                return;
            }
        }
    });
    received
}

/// The agent's pid and the pid of the process it started, asked over the link `rpc`.
fn pids<C: coqui_transport::Channel>(rpc: &support::Rpc<'_, C>) -> (u32, u32) {
    rpc.initialize().expect("initialize is answered");
    let [agent, child] = ["_fixture/pid", "_fixture/child"].map(|method| {
        let said = rpc.request(method, json!({})).expect("the agent answers");
        u32::try_from(said["pid"].as_u64().expect("a pid")).expect("a pid")
    });
    (agent, child)
}

/// `serve` ends by `signal` with its link, its agent and what the agent started, within the time of an orderly stop. The
/// agent stays after its input closes, so only the host ending it can end it.
fn ends_in_order_on(signal: i32) {
    let entry = format!(
        "[host.agents.fixture]\nprogram = {}\n",
        quoted(&example("stdio_agent", false).to_string_lossy())
    );
    let mut host = Host::start_with(&entry, 1, &[], &[("CANOA_TEST_AGENT_STAYS", "1")]);
    let client = support::key();
    host.pair(&client);
    let (told, started) = mpsc::channel();
    let (url, peer) = (host.url("fixture").to_owned(), host.peer);
    let link = std::thread::spawn(move || {
        with_link(&url, &client, peer, |rpc| {
            told.send(pids(rpc)).expect("the test waits");
            // Held until the host ends it.
            rpc.next_message(Duration::from_secs(30))
        })
    });
    let (agent, child) = started.recv_timeout(WAIT).expect("the agent's processes");
    assert!(running(agent) && running(child), "both run");

    let asked = Instant::now();
    send(host.pid(), signal);
    let status = host
        .ended_within(ORDERLY)
        .expect("the host ends in the time of an orderly stop");
    assert_eq!(
        status.signal(),
        Some(signal),
        "{status:?} after {:?}",
        asked.elapsed()
    );
    let ended = link.join().expect("the link's thread");
    assert!(
        matches!(ended, Ok(Err(_))),
        "the link ends with the host: {ended:?}"
    );
    assert!(
        ends_within(agent, Duration::from_secs(5)),
        "the agent ended"
    );
    assert!(
        ends_within(child, Duration::from_secs(5)),
        "what the agent started ended"
    );
}

#[test]
fn sigterm_ends_serve_and_every_agent_with_what_it_started() {
    ends_in_order_on(TERMINATE);
}

#[test]
fn sigint_ends_serve_and_every_agent_with_what_it_started() {
    ends_in_order_on(INTERRUPT);
}

#[test]
fn a_signal_ends_serve_program_and_what_it_started() {
    let scratch = Scratch::new();
    let config = scratch.0.join("empty.cfg");
    std::fs::write(&config, "").expect("written");
    let server_key = scratch.0.join("server.key");
    let home = scratch.0.join("home");
    let made = host_command()
        .args(["id", "--identity"])
        .arg(&server_key)
        .args(["--method", method().name()])
        .env("AGENTIC_PEER_HOME", &home)
        .env("CANOA_CONFIG", &config)
        .output()
        .expect("id runs");
    let server_peer = String::from_utf8_lossy(&made.stdout)
        .trim()
        .parse()
        .expect("a peer id");
    let client = support::key();
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .expect("a port")
        .local_addr()
        .expect("its address")
        .port();
    let mut served = host_command()
        .args(["serve", "--program", "--identity"])
        .arg(&server_key)
        .args(["--method", method().name()])
        .args(["--allow", &client.peer_id().to_string()])
        .args(["--listen", &format!("127.0.0.1:{port}"), "--"])
        .arg(example("stdio_agent", false))
        .env("AGENTIC_PEER_HOME", &home)
        .env("CANOA_CONFIG", &config)
        .env("CANOA_TEST_AGENT_STAYS", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::inherit())
        .spawn()
        .expect("serve starts");
    let until = Instant::now() + WAIT;
    while std::net::TcpStream::connect(("127.0.0.1", port)).is_err() {
        assert!(Instant::now() < until, "it never listened");
        std::thread::sleep(Duration::from_millis(50));
    }
    let (told, started) = mpsc::channel();
    let url = format!("ws://127.0.0.1:{port}");
    let link = std::thread::spawn(move || {
        with_link(&url, &client, server_peer, |rpc| {
            told.send(pids(rpc)).expect("the test waits");
            rpc.next_message(Duration::from_secs(30))
        })
    });
    let (agent, child) = started.recv_timeout(WAIT).expect("the agent's processes");

    send(served.id(), TERMINATE);
    let status = status_within(&mut served, ORDERLY);
    assert_eq!(status.signal(), Some(TERMINATE), "{status:?}");
    let _ = link.join();
    assert!(
        ends_within(agent, Duration::from_secs(5)),
        "the agent ended"
    );
    assert!(
        ends_within(child, Duration::from_secs(5)),
        "what the agent started ended"
    );
}

/// The stand-in whose stop never ends, with the pids of its agent and of the agent's child.
fn stuck() -> (Child, mpsc::Receiver<String>, [u32; 2]) {
    let mut standin = Command::new(example("signal_standin", false))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .expect("the stand-in starts");
    let said = lines(&mut standin);
    let line = said.recv_timeout(WAIT).expect("its processes");
    let mut pids = line
        .split_whitespace()
        .map(|pid| pid.parse().expect("a pid"));
    let pids = [(); 2].map(|()| pids.next().expect("two pids"));
    assert!(pids.into_iter().all(running), "both run");
    (standin, said, pids)
}

#[test]
fn a_second_signal_ends_the_process_and_what_it_started_at_once() {
    let (mut standin, said, pids) = stuck();
    send(standin.id(), TERMINATE);
    assert_eq!(said.recv_timeout(WAIT).expect("it stops"), "stopping");
    send(standin.id(), INTERRUPT);
    let status = status_within(&mut standin, Duration::from_secs(4));
    assert!(
        matches!(status.signal(), Some(TERMINATE)),
        "it ends as the first request asked: {status:?}"
    );
    for pid in pids {
        assert!(ends_within(pid, Duration::from_secs(5)), "{pid} ended");
    }
}

#[test]
fn a_stop_that_never_ends_is_ended_after_its_limit() {
    let (mut standin, said, pids) = stuck();
    let asked = Instant::now();
    send(standin.id(), TERMINATE);
    assert_eq!(said.recv_timeout(WAIT).expect("it stops"), "stopping");
    let status = status_within(&mut standin, Duration::from_secs(12));
    assert_eq!(status.signal(), Some(TERMINATE), "{status:?}");
    assert!(
        asked.elapsed() >= Duration::from_secs(7),
        "the stop had its time: {:?}",
        asked.elapsed()
    );
    for pid in pids {
        assert!(ends_within(pid, Duration::from_secs(5)), "{pid} ended");
    }
}

/// A run's runner is a process of its own, in a session of its own: asked to end, it cancels its run, so the row says so.
#[test]
fn a_signal_to_a_runner_cancels_its_run() {
    let scratch = Scratch::new();
    let [home, work] = ["home", "work"].map(|name| {
        let dir = scratch.0.join(name);
        std::fs::create_dir_all(&dir).expect("made");
        dir
    });
    let config = scratch.0.join(canoa::brand::CONFIG_FILE);
    std::fs::write(
        &config,
        format!(
            "[host.agents.ana]\nprogram = {}\nargs = [\"--scripted\", \"--modes=default,bypassPermissions\"]\n",
            quoted(&example("stdio_agent", false).to_string_lossy())
        ),
    )
    .expect("written");
    let canoa = |args: &[&str]| {
        let mut command = host_command();
        command
            .args(args)
            .env("AGENTIC_PEER_HOME", &home)
            .env(canoa::brand::CONFIG, &config)
            .env_remove(canoa::brand::RUN_DEPTH)
            .stdin(Stdio::null());
        command.output().expect("canoa runs")
    };
    let brief = scratch.0.join("brief.txt");
    std::fs::write(&brief, "Wait").expect("written");
    let started = canoa(&[
        "run",
        "--agent",
        "ana",
        "--cwd",
        work.to_str().expect("text"),
        "--brief",
        brief.to_str().expect("text"),
        "--detach",
    ]);
    assert!(started.status.success(), "{started:?}");
    let id = String::from_utf8_lossy(&started.stdout).trim().to_owned();
    let row = |id: &str| -> Value {
        let listed = canoa(&["tasks", "--json", "--all"]);
        serde_json::from_slice::<Vec<Value>>(&listed.stdout)
            .expect("JSON")
            .into_iter()
            .find(|row| row["id"] == id)
            .expect("the run's row")
    };
    let runner = u32::try_from(row(&id)["pid"].as_u64().expect("its runner")).expect("a pid");
    assert!(running(runner), "the runner runs");

    send(runner, TERMINATE);
    let ended = ends_within(runner, ORDERLY + Duration::from_secs(2));
    if !ended {
        send(runner, 9);
    }
    assert!(ended, "the runner ended");
    let row = row(&id);
    assert_eq!(row["state"], "canceled", "{row}");
}
