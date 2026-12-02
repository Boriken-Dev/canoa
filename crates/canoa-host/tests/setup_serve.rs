//! `canoa serve` says what is not set up before it says it is ready, and serves anyway.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

mod support;

use std::io::{BufRead as _, BufReader};
use std::process::Stdio;
use std::time::Instant;

use serde_json::{Value, json};
use support::{Scratch, WAIT, host_command};

/// A secret no store holds: the proxy extension is told to log in to its upstream with it.
const MISSING: &str = "canoa_test_setup_serve_upstream_pw_not_held";

/// The lines `serve` prints until it is ready, for a canoa.cfg of `config`.
fn lines_until_ready(name: &str, config: &str) -> Vec<Value> {
    let scratch = Scratch::new();
    let path = scratch.0.join("canoa.cfg");
    std::fs::write(&path, config).expect("written");
    let mut stays = host_command()
        .args(["serve", "--allow-empty", "--until-stdin-closes", "--config"])
        .arg(&path)
        .env("AGENTIC_PEER_HOME", scratch.0.join("home"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("it starts");
    let out = stays.stdout.take().expect("its output");
    let mut reader = BufReader::new(out);
    let until = Instant::now() + WAIT;
    let mut lines = Vec::new();
    loop {
        assert!(Instant::now() < until, "{name}: no ready line: {lines:?}");
        let mut line = String::new();
        if reader.read_line(&mut line).expect("a line") == 0 {
            break;
        }
        let value: Value = serde_json::from_str(&line).expect("one JSON object per line");
        let ready = value["ready"] == true;
        lines.push(value);
        if ready {
            break;
        }
    }
    drop(stays.stdin.take());
    let _ = stays.wait();
    lines
}

#[test]
fn an_unmet_need_is_said_before_ready_and_the_host_serves_anyway() {
    let lines = lines_until_ready(
        "unmet",
        &format!(
            "[ext.proxy]\nenabled = true\nupstream = \"corp.example:8080\"\nupstream_user = \"svc\"\nupstream_password_secret = \"{MISSING}\"\n"
        ),
    );
    let setup = lines
        .iter()
        .position(|line| line.get("setup").is_some())
        .expect("a setup line");
    let ready = lines
        .iter()
        .position(|line| line["ready"] == true)
        .expect("a ready line");
    assert!(setup < ready, "{lines:?}");
    assert_eq!(
        lines[setup],
        json!({"setup": {"phase": "needed", "unmet": ["proxy.upstream_password"]}})
    );
}

#[test]
fn a_host_with_nothing_to_set_up_prints_no_setup_line() {
    let lines = lines_until_ready("none", "");
    assert!(
        lines.iter().all(|line| line.get("setup").is_none()),
        "{lines:?}"
    );
    assert_eq!(lines.last().expect("ready")["ready"], true);
}
