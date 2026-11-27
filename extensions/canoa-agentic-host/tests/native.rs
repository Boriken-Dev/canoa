//! This machine through Bohío's native sources, offered as Canoa's `environment` kind: what the adapter says of it, its files
//! and the programs its spawner starts. It touches nothing but a folder the test makes under the temporary directory, so it runs
//! the same on every platform.
#![cfg(feature = "native")]
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

mod common;

use canoa::environment::{Call, Environment, ReadFile, State, WriteFile, capability};
use coqui_acp_api::guatiao::Status;

fn native() -> impl Environment {
    common::made(
        canoa_agentic_host::native::LIBRARY,
        canoa_agentic_host::native::library,
        "native",
        &serde_json::json!({}),
    )
}

/// A folder of this test's own, removed when it goes out of scope.
struct Scratch(std::path::PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("canoa-agentic-host-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("a folder");
        Self(path)
    }

    fn path(&self) -> String {
        self.0.to_string_lossy().into_owned()
    }

    fn at(&self, name: &str) -> String {
        self.0.join(name).to_string_lossy().into_owned()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn this_machine_is_described_with_what_the_native_sources_offer() {
    let info = native().describe().expect("a description");
    assert_eq!(info.problem(), None);
    assert!(info.local);
    assert_eq!(info.state, State::Ready);
    assert_eq!(info.os, std::env::consts::OS);
    assert_eq!(info.arch, std::env::consts::ARCH);
    for name in [
        capability::EXEC,
        capability::TERMINAL,
        capability::FS_READ,
        capability::FS_WRITE,
        capability::FS_LIST,
    ] {
        assert!(info.offers(name), "offers {name}");
    }
}

#[test]
fn a_file_is_written_read_and_listed_and_the_folders_on_the_way_are_made() {
    let scratch = Scratch::new("files");
    common::files_work(&native(), &scratch.path().replace('\\', "/"));
}

#[test]
fn a_file_longer_than_asked_for_a_missing_one_and_a_relative_path_are_refused_with_their_status() {
    let env = native();
    let scratch = Scratch::new("refused");
    let file = scratch.at("long.txt");
    env.write_file(WriteFile::new(file.clone(), vec![b'x'; 64]))
        .expect("written");
    let longer = env.read_file(ReadFile::new(file, 8)).expect_err("too long");
    assert_eq!(longer.status, Status::GUATIAO_ERR_BAD_VALUE, "{longer}");
    let missing = env
        .read_file(ReadFile::new(scratch.at("none.txt"), 8))
        .expect_err("missing");
    assert_eq!(missing.status, Status::GUATIAO_ERR_NOT_FOUND, "{missing}");
    let relative = env
        .read_file(ReadFile::new("long.txt", 8))
        .expect_err("relative");
    assert_eq!(relative.status, Status::GUATIAO_ERR_BAD_VALUE, "{relative}");
}

#[test]
fn a_capability_this_machine_does_not_declare_is_unsupported() {
    let refused = native()
        .call(Call::new("snapshot", "{}"))
        .expect_err("not declared");
    assert_eq!(refused.status, Status::GUATIAO_ERR_UNSUPPORTED, "{refused}");
}

#[test]
fn the_spawner_starts_a_program_and_its_output_and_exit_come_back() {
    let env = native();
    let text = if cfg!(windows) {
        common::run_text(&env, "cmd", &["/d", "/c", "echo spawned"])
    } else {
        common::run_text(&env, "sh", &["-c", "echo spawned"])
    };
    assert!(text.contains("spawned"), "{text:?}");
    assert!(
        env.spawner()
            .expect("a spawner")
            .describe()
            .expect("described")
            .local
    );
}
