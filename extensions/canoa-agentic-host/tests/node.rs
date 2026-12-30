//! The Bohío node provider, which `agentic-host-bohio` offers and this crate re-exports: it registers under its id and a table of
//! settings is made into an environment through the host's registry, with no connection. Against a real `bohio serve` the
//! provider is `agentic-host-bohio`'s own to test.
#![cfg(feature = "node")]
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

mod common;

use canoa_agentic_host::node::{LIBRARY, library};
use serde_json::json;

#[test]
fn the_library_registers_under_its_name_and_offers_the_bohio_environment() {
    let registry = common::registry_of(LIBRARY, library);
    assert_eq!(common::offered(&registry), ["bohio"]);
}

#[test]
fn a_table_of_settings_is_made_into_a_node_environment_without_a_connection() {
    let dir = std::env::temp_dir().join(format!("canoa-agentic-host-node-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a folder");
    let settings = json!({
        "endpoint": "tcp://127.0.0.1:1",
        "server": format!("sha256:{}", "0".repeat(64)),
        "identity": dir.join("client-identity").to_string_lossy(),
    });
    let made = common::try_made(LIBRARY, library, "bohio", &settings);
    let _ = std::fs::remove_dir_all(&dir);
    if let Err(why) = made {
        panic!("a table of settings makes the environment: {why}");
    }
}

#[test]
fn settings_without_an_endpoint_are_refused() {
    let refused = common::try_made(LIBRARY, library, "bohio", &json!({}));
    assert!(refused.is_err(), "a node needs an endpoint");
}

#[test]
fn an_endpoint_that_opens_a_device_or_starts_a_program_is_refused_when_the_environment_is_made() {
    for endpoint in ["serial://COM1", "stdio://bohio serve --stdio"] {
        let refused = common::try_made(
            LIBRARY,
            library,
            "bohio",
            &json!({"endpoint": endpoint, "identity": "client-identity", "unpinned": true}),
        );
        let why = refused.err().expect(endpoint).to_string();
        assert!(why.contains("is not dialed"), "{why}");
    }
}
