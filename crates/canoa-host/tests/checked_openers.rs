//! An entry of canoa.cfg that names an installed extension's library is refused when the library is not the one recorded,
//! whichever part of the entry opens it.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

mod support;

use std::process::Stdio;

use cabuya::auth::Identity;
use serde_json::json;
use sha2::Digest as _;
use support::{Host, Scratch, cwd, example, host_command, quoted, with_link};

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

/// The text of one turn answering `hello` on the entry `echo`, or why there was none.
fn hello(host: &Host, client: &Identity) -> Result<String, String> {
    let dir = cwd(&host.scratch);
    with_link(host.url("echo"), client, host.peer, |rpc| {
        rpc.initialize().map_err(|error| error.to_string())?;
        let session = rpc
            .request("session/new", json!({"cwd": dir, "mcpServers": []}))
            .map_err(|error| error.to_string())?;
        rpc.prompt(session["sessionId"].as_str().expect("an id"), "hello")
            .map_err(|error| error.to_string())
    })?
}

/// The provider's process checks the library against what canoa.cfg records when its connection starts, not what it
/// recorded when the host did.
#[test]
fn a_provider_process_checks_the_library_against_what_is_recorded_now() {
    let built = example("echo_provider", true);
    let library = quoted(&built.display().to_string());
    let installed = data_encoding::HEXLOWER.encode(&sha2::Sha256::digest(
        std::fs::read(&built).expect("the library"),
    ));
    let config = format!(
        "[host.extensions.echo]\nlibrary = {library}\nprovider = \"echo_provider\"\nsha256 = \"{installed}\"\n\n\
         [host.providers.echo]\nlibrary = {library}\nprovider = \"echo_provider\"\n"
    );
    let host = Host::start_in(Scratch::new(), &config, 1, &[]);
    let client = support::key();
    host.pair(&client);
    assert_eq!(hello(&host, &client), Ok("echo: hello".to_owned()));

    // The record moves while the host runs, as when the Store updates the extension. The host holds the library it
    // loaded, so the test moves the record and leaves the bytes: the process started now must go by it.
    let file = host.scratch.0.join("canoa.cfg");
    let text = std::fs::read_to_string(&file).expect("canoa.cfg");
    std::fs::write(&file, text.replace(&installed, &"00".repeat(32))).expect("another record");
    let refused = hello(&host, &client);
    assert!(
        refused.is_err(),
        "served by what was recorded at the start: {refused:?}"
    );

    std::fs::write(&file, text).expect("the record");
    assert_eq!(hello(&host, &client), Ok("echo: hello".to_owned()));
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
