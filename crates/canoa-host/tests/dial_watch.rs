//! A suite that chooses to have the one test fail when it dials: every test here holds a watch of the guard, so a request is
//! answered `403` and the process goes on. `dial_guard.rs` has the default, where the first request ends the process.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

mod support;

use std::io::{Read as _, Write as _};
use std::net::TcpStream;
use std::process::Command;

use canoa::network::{Network, guard};

/// Asks for `port` of an address kept for documentation, which is no machine's.
fn dial(port: u16) -> Result<(), String> {
    support::memory_credentials();
    let agent = Network::current()
        .agent(ureq::Agent::config_builder().build())
        .map_err(|error| error.to_string())?;
    agent
        .get(&format!("http://203.0.113.9:{port}/"))
        .call()
        .map(|_| ())
        .map_err(|error| error.to_string())
}

/// What a client of the proxy variables `pairs` hears when it asks for `target`.
fn ask_as_a_client(pairs: &[(&'static str, String)], target: &str) -> String {
    let (_, proxy) = pairs
        .iter()
        .find(|(name, _)| *name == "HTTPS_PROXY")
        .expect("a proxy");
    let mut stream = TcpStream::connect(proxy.trim_start_matches("http://")).expect("the guard");
    write!(stream, "CONNECT {target} HTTP/1.1\r\n\r\n").expect("asked");
    let mut said = String::new();
    drop(stream.read_to_string(&mut said));
    said
}

fn failure(run: impl FnOnce() + std::panic::UnwindSafe) -> String {
    let panic = std::panic::catch_unwind(run).expect_err("the test was to fail");
    panic.downcast_ref::<String>().cloned().unwrap_or_default()
}

#[test]
fn a_watched_test_that_dials_is_refused_and_the_process_goes_on() {
    let watch = guard::watch();
    assert!(dial(41_001).is_err(), "the request was answered");
    let dials = watch.take();
    assert_eq!(dials.len(), 1, "{dials:?}");
    assert!(dials[0].request.starts_with("CONNECT 203.0.113.9:41001 "));
    assert_eq!(
        dials[0].test.as_deref(),
        Some("a_watched_test_that_dials_is_refused_and_the_process_goes_on")
    );
}

#[test]
fn a_watch_dropped_with_a_dial_fails_its_test_and_says_which() {
    // The code under test swallowed the refusal and the test never looked: the watch still fails it.
    let said = failure(|| {
        let _watch = guard::watch();
        drop(dial(41_002));
    });
    assert!(
        said.contains("this test dialled out") && said.contains("CONNECT 203.0.113.9:41002"),
        "{said}"
    );
}

#[test]
fn a_dial_is_charged_to_the_test_that_made_it() {
    let both = std::sync::Barrier::new(2);
    std::thread::scope(|scope| {
        let run = |name: &str, port: u16| {
            let both = &both;
            std::thread::Builder::new()
                .name(name.to_owned())
                .spawn_scoped(scope, move || {
                    let watch = guard::watch();
                    both.wait();
                    drop(dial(port));
                    both.wait();
                    watch.take()
                })
                .expect("a thread")
        };
        let one = run("one", 41_003);
        let other = run("other", 41_004);
        for (dials, port, name) in [
            (one.join().expect("ends"), 41_003, "one"),
            (other.join().expect("ends"), 41_004, "other"),
        ] {
            assert_eq!(dials.len(), 1, "{dials:?}");
            assert!(dials[0].request.contains(&format!(":{port} ")), "{dials:?}");
            assert_eq!(dials[0].test.as_deref(), Some(name));
        }
    });
}

#[test]
fn a_client_of_a_watch_s_proxy_variables_is_charged_to_that_watch() {
    let watch = guard::watch();
    let said = ask_as_a_client(&watch.variables(), "not-loopback.example.test:443");
    assert!(said.starts_with("HTTP/1.1 403"), "{said}");
    let dials = watch.take();
    assert_eq!(dials.len(), 1, "{dials:?}");
    assert!(
        dials[0]
            .request
            .starts_with("CONNECT not-loopback.example.test:443 ")
    );
}

/// A program a test starts has a guard of its own, which writes to the watch's log in place of ending the program.
#[test]
fn a_program_a_watched_test_starts_is_refused_and_charged_to_it() {
    support::memory_credentials();
    let folder = std::env::temp_dir().join(format!("canoa-dial-watch-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("a folder");
    let config = folder.join("canoa.cfg");
    std::fs::write(&config, "").expect("a configuration");
    let request = serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "network/tunnel",
        "params": {"url": "http://watched.example.test:8080/", "seconds": 1}})
    .to_string();
    let said = failure(|| {
        let watch = guard::watch();
        let output = Command::new(env!("CARGO_BIN_EXE_canoa"))
            .args(["control", "--config"])
            .arg(&config)
            .arg(&request)
            .envs(watch.variables())
            .env("AGENTIC_PEER_HOME", folder.join("home"))
            .env("CANOA_CREDENTIAL_STORE", "memory")
            .env_remove("NO_PROXY")
            .env_remove("no_proxy")
            .output()
            .expect("runs");
        assert!(
            output.status.code().is_some(),
            "the program was ended: {output:?}"
        );
    });
    drop(std::fs::remove_dir_all(&folder));
    assert!(said.contains("CONNECT watched.example.test:8080"), "{said}");
}
