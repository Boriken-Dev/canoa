//! The test guard is never on in the library an application opens, unless the environment says it is a test's: the feature is
//! built into this test's library, as into any library a `cargo test` builds beside it, and decides at each connection.
//!
//! The library runs in this test's own process; a child of it, started with the environment under test, makes the request, to a
//! name that is not loopback through a proxy of the test's own on loopback, so nothing leaves the computer.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

use std::io::{Read as _, Write as _};
use std::net::TcpListener;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use canoa::network::guard;
use canoa_ffi::exports::{
    STATUS_OK, canoa_ffi_job_free, canoa_ffi_job_read, canoa_ffi_job_start, canoa_ffi_text_free,
};
use serde_json::{Value, json};

/// Set in the child that opens the library.
const CHILD: &str = "CANOA_FFI_GUARD_CHILD";

/// The proxy of the test's own, counting the connections it is asked for.
fn stand_in() -> (u16, Arc<AtomicUsize>) {
    let socket = TcpListener::bind("127.0.0.1:0").expect("a listener");
    let port = socket.local_addr().expect("its address").port();
    let seen = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&seen);
    std::thread::spawn(move || {
        for mut stream in socket.incoming().flatten() {
            let mut buffer = [0_u8; 1024];
            drop(stream.read(&mut buffer));
            count.fetch_add(1, Ordering::SeqCst);
            drop(stream.write_all(b"HTTP/1.1 403 Forbidden\r\ncontent-length: 0\r\n\r\n"));
        }
    });
    (port, seen)
}

/// In the child: the library as an application starts a command in it.
#[test]
fn the_request_of_the_child() {
    let Some(folder) = std::env::var_os(CHILD) else {
        return;
    };
    let folder = std::path::PathBuf::from(folder);
    let config = folder.join("canoa.cfg");
    std::fs::write(&config, "").expect("a configuration");
    let request = json!({"jsonrpc": "2.0", "id": 1, "method": "network/tunnel",
        "params": {"url": "http://not-loopback.example.test:8080/", "seconds": 1}})
    .to_string();
    let text =
        json!({"args": ["control", "--config", config, request], "home": folder.join("home")})
            .to_string();
    let mut job = 0_u64;
    // SAFETY: both point at what lives across the call.
    let status = unsafe { canoa_ffi_job_start(text.as_ptr(), text.len(), &raw mut job) };
    assert_eq!(status, STATUS_OK);
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let (mut out, mut len) = (core::ptr::null_mut(), 0_usize);
        // SAFETY: both point at locals that live across the call.
        let status = unsafe { canoa_ffi_job_read(job, &raw mut out, &raw mut len) };
        assert_eq!(status, STATUS_OK);
        // SAFETY: the library just gave this text of this length.
        let value: Value = serde_json::from_slice(unsafe { core::slice::from_raw_parts(out, len) })
            .expect("the text is JSON");
        // SAFETY: as it was given, once.
        unsafe { canoa_ffi_text_free(out, len) };
        if !value["exit"].is_null() {
            break;
        }
        assert!(Instant::now() < deadline, "the command did not end");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(canoa_ffi_job_free(job), STATUS_OK);
}

/// The child that opens the library, with the proxy variables naming `proxy`; `is_test` is what its environment says.
fn child(proxy: u16, is_test: bool, log: &std::path::Path) {
    let folder =
        std::env::temp_dir().join(format!("canoa-ffi-guard-{}-{is_test}", std::process::id()));
    drop(std::fs::create_dir_all(&folder));
    let mut command = Command::new(std::env::current_exe().expect("this test's program"));
    command
        .args([
            "--exact",
            "the_request_of_the_child",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(CHILD, &folder)
        .env("AGENTIC_PEER_HOME", folder.join("peer"))
        .env("CANOA_CREDENTIAL_STORE", "memory")
        .env(guard::LOG_VARIABLE, log)
        .env_remove("NO_PROXY")
        .env_remove("no_proxy");
    for name in ["ALL_PROXY", "HTTPS_PROXY", "HTTP_PROXY"] {
        command.env(name, format!("http://127.0.0.1:{proxy}"));
    }
    if is_test {
        command.env(guard::TEST_VARIABLE, "1");
    } else {
        command.env_remove(guard::TEST_VARIABLE);
    }
    let output = command.output().expect("runs");
    drop(std::fs::remove_dir_all(&folder));
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn the_library_an_application_opens_connects_as_its_settings_say_and_a_test_s_is_refused() {
    let log = std::env::temp_dir().join(format!("canoa-ffi-guard-log-{}", std::process::id()));
    drop(std::fs::remove_file(&log));
    let (port, seen) = stand_in();
    child(port, false, &log);
    assert_eq!(
        seen.load(Ordering::SeqCst),
        1,
        "the proxy the variables name was not asked"
    );
    assert!(
        !log.exists(),
        "the guard was on in the library: {}",
        std::fs::read_to_string(&log).unwrap_or_default()
    );
    let (port, seen) = stand_in();
    child(port, true, &log);
    assert_eq!(
        seen.load(Ordering::SeqCst),
        0,
        "a library of a test reached the proxy of its settings"
    );
    let written = std::fs::read_to_string(&log).unwrap_or_default();
    drop(std::fs::remove_file(&log));
    assert!(
        written.contains("CONNECT not-loopback.example.test:8080"),
        "{written}"
    );
}
