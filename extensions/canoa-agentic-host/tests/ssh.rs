//! The secure-shell provider, made from settings the way the host makes one. Nothing here leaves loopback: a machine that is not
//! there is described as down, and the settings it refuses are refused before any connection.
#![cfg(feature = "ssh")]
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

mod common;

use agentic_host::Environment;
use agentic_host::environment::State;
use guatiao::library::Instance;
use serde_json::json;

use canoa_agentic_host::ssh::{LIBRARY, library};

fn made(settings: &serde_json::Value) -> Result<Instance<dyn Environment>, String> {
    common::try_made(LIBRARY, library, "ssh", settings)
}

#[test]
fn the_library_registers_and_offers_the_ssh_environment() {
    let registry = common::registry_of(LIBRARY, library);
    assert_eq!(common::offered(&registry), ["ssh"]);
}

#[test]
fn an_ordinary_host_and_user_make_an_environment_without_a_connection() {
    for client in ["russh", "openssh"] {
        made(&json!({"host": "host.invalid", "user": "someone", "client": client}))
            .unwrap_or_else(|why| panic!("{client}: {why}"));
    }
}

#[test]
fn a_host_or_user_the_secure_shell_would_read_as_an_option_is_refused_for_both_clients() {
    for client in ["russh", "openssh"] {
        for (host, user) in [
            ("-oProxyCommand=touch x", "someone"),
            ("-h", "someone"),
            ("host.invalid", "-oProxyCommand=x"),
            ("host.invalid", " -x"),
        ] {
            let refused = made(&json!({"host": host, "user": user, "client": client}))
                .err()
                .unwrap_or_else(|| panic!("{client} {host:?} {user:?} was made"));
            assert!(!refused.is_empty(), "{client} {host:?} {user:?}");
        }
    }
}

#[test]
fn a_machine_nobody_answers_for_is_described_as_down_with_the_reason() {
    let settings = json!({
        "host": "127.0.0.1",
        "port": 1,
        "user": "someone",
        "agent": false,
        "reconnect_after": "0s",
    });
    let env = made(&settings).expect("made");
    let info = env.describe().expect("a description");
    assert_eq!(info.state, State::Down, "{:?}", info.detail);
    assert!(info.detail.is_some());
    assert!(!info.local);
    assert!(info.exec.is_none() && info.files.is_none() && info.terminal.is_none());
}
