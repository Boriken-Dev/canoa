//! What a test process started ends with it (Windows): a host a test run left behind after the run was killed used to live on for
//! as long as nobody stopped it.
#![cfg(windows)]
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a test names what it uses from std"
)]

mod support;

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const PID_FILE: &str = "CANOA_TEST_JOB_PID_FILE";

/// The part that runs in the process the driver kills: it starts a program that would outlive it for minutes, says its id and waits.
#[test]
#[allow(
    clippy::zombie_processes,
    reason = "the program is left running on purpose: it is the one the job has to end when this process is killed"
)]
fn the_process_that_is_killed_starts_a_program_and_waits() {
    let Some(file) = std::env::var_os(PID_FILE) else {
        return;
    };
    support::memory_credentials();
    let started = Command::new("ping")
        .args(["-n", "300", "127.0.0.1"])
        .stdout(Stdio::null())
        .spawn()
        .expect("a program that keeps running");
    std::fs::write(&file, started.id().to_string()).expect("its id is written");
    std::thread::sleep(Duration::from_secs(600));
}

#[test]
fn a_program_a_test_process_started_ends_when_that_process_is_killed() {
    let dir = support::Scratch::new();
    let file = dir.0.join("pid");
    let mut parent = Command::new(std::env::current_exe().expect("this test program"))
        .args([
            "--exact",
            "the_process_that_is_killed_starts_a_program_and_waits",
            "--test-threads=1",
        ])
        .env(PID_FILE, &file)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("the process to kill");
    // Both ends are waited for as events (the file appearing, the program ending), and only a program that never does is given up on.
    let until = Instant::now() + support::WAIT;
    let pid = loop {
        if let Ok(text) = std::fs::read_to_string(&file)
            && let Ok(pid) = text.trim().parse::<u32>()
        {
            break pid;
        }
        assert!(
            Instant::now() < until,
            "the process to kill did not start its program"
        );
        std::thread::sleep(Duration::from_millis(20));
    };
    assert!(support::running(pid), "the program should be running");
    parent.kill().expect("the process is killed");
    parent.wait().expect("and is gone");
    let until = Instant::now() + support::WAIT;
    while support::running(pid) {
        assert!(
            Instant::now() < until,
            "the program a killed test process started is still running"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}
