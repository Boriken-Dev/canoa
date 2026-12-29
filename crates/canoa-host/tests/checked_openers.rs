//! An entry of canoa.cfg that names an installed extension's library is refused when the library is not the one recorded,
//! whichever part of the entry opens it.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

mod support;

use std::process::Stdio;

use support::{Scratch, example, host_command, quoted};

/// What `canoa serve` says when it cannot start with `entry`, whose library is a real one recorded with another digest.
fn refusal_of(entry: &str) -> String {
    let file = example("startup_standin", true);
    let library = quoted(&file.display().to_string());
    let digest = "00".repeat(32);
    let scratch = Scratch::new();
    let config = scratch.0.join("canoa.cfg");
    std::fs::write(
        &config,
        format!(
            "[host.extensions.startup]\nlibrary = {library}\nprovider = \"startup_fixture\"\nsha256 = \"{digest}\"\n\n\
             {}\n",
            entry
                .replace("LIBRARY", &library)
                .replace(
                    "PROGRAM",
                    &quoted(&example("stdio_agent", false).display().to_string()),
                )
        ),
    )
    .expect("a config");
    let mut command = host_command();
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let ended = command
        .args(["serve", "--until-stdin-closes", "--config"])
        .arg(&config)
        .env("AGENTIC_PEER_HOME", scratch.0.join("home"))
        .stdin(Stdio::null())
        .output()
        .expect("it runs");
    assert!(!ended.status.success(), "{ended:?}");
    String::from_utf8_lossy(&ended.stderr).into_owned()
}

fn refuses_by_name(said: &str, part: &str) {
    assert!(
        said.lines().any(|line| line.contains(&format!(
            "host entry sample: its {part} provider is unusable:"
        )) && line.contains("the extension startup")
            && line.contains("changed after it was installed")),
        "{said}"
    );
}

#[test]
fn a_changed_library_of_an_agent_entry_is_refused_by_name() {
    let said = refusal_of("[host.agents.sample]\nharness = \"startup_route\"\nlibrary = LIBRARY");
    refuses_by_name(&said, "harness");
}

#[test]
fn a_changed_library_of_an_entry_transport_is_refused_by_name() {
    let said = refusal_of(
        "[host.agents.sample]\nprogram = PROGRAM\ntransport = \"startup_route\"\ntransport_library = LIBRARY\nlisten = \"sample\"",
    );
    refuses_by_name(&said, "transport");
}
