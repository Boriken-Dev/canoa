//! `canoa setup`: what waits, listed and answered from the command line on a home, with its exit codes.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use canoa_host::cli::{self, Cli, Failed, Front, Program};
use serde_json::Value;

/// A secret no store holds: the proxy extension is told to log in to its upstream with it.
const MISSING: &str = "canoa_test_setup_command_upstream_pw_not_held";

struct Printed {
    home: PathBuf,
    lines: Mutex<Vec<String>>,
}

impl Front for Printed {
    fn print(&self, line: &str) -> std::io::Result<()> {
        self.lines
            .lock()
            .expect("not poisoned")
            .push(line.to_owned());
        Ok(())
    }
    fn say(&self, _line: &str) {}
    fn when_input_closes(
        &self,
        _status: u8,
        _then: Box<dyn FnOnce() + Send>,
    ) -> std::io::Result<()> {
        Ok(())
    }
    fn program(&self) -> std::io::Result<Program> {
        Ok(Program::new(PathBuf::from("canoa"), Vec::new()))
    }
    fn home(&self) -> Option<PathBuf> {
        Some(self.home.clone())
    }
    fn holder(&self) -> &str {
        "a test"
    }
    fn ask(&self, _prompt: &str, _secret: bool) -> std::io::Result<Option<String>> {
        Ok(None)
    }
}

fn home(name: &str, config: &str) -> (PathBuf, String) {
    let dir = std::env::temp_dir().join(format!("canoa-setup-cmd-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("directory");
    let file = dir.join("canoa.cfg");
    std::fs::write(&file, config).expect("a config");
    (dir, file.to_string_lossy().into_owned())
}

/// What the libraries contribute is read into the process once for each canoa.cfg, so the tests of one process take turns.
static TURN: Mutex<()> = Mutex::new(());

fn run(home: &Path, config: &str, args: &[&str]) -> (Result<(), Failed>, Vec<String>) {
    let _turn = TURN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let front = Printed {
        home: home.to_owned(),
        lines: Mutex::new(Vec::new()),
    };
    let mut line = vec!["canoa", "setup"];
    line.extend_from_slice(args);
    line.extend_from_slice(&["--config", config]);
    let cli = Cli::try_parse_from(line).expect("parses");
    let outcome = cli::run(cli, &front);
    let lines = front.lines.lock().expect("not poisoned").clone();
    (outcome, lines)
}

fn waiting() -> String {
    format!(
        "[ext.proxy]\nenabled = true\nupstream = \"corp.example:8080\"\nupstream_user = \"svc\"\nupstream_password_secret = \"{MISSING}\"\n"
    )
}

#[test]
fn a_required_need_that_is_unmet_is_listed_and_ends_the_command_with_status_1() {
    let (home, config) = home("listed", &waiting());
    let (outcome, lines) = run(&home, &config, &["--format", "json"]);
    let failed = outcome.expect_err("a required need waits");
    assert_eq!(failed.status, 1, "{}", failed.why);
    assert!(
        failed.why.contains("proxy.upstream_password"),
        "{}",
        failed.why
    );
    let state: Value = serde_json::from_str(lines.last().expect("the state")).expect("JSON");
    assert_eq!(state["phase"], "needed", "{state}");
    let need = &state["needs"][0];
    assert_eq!(need["id"], "proxy.upstream_password");
    assert_eq!(need["kind"], "secret");
    assert_eq!(need["required"], true);
    assert_eq!(need["state"], "unmet");
    assert_eq!(need["blocks"][0], "daemon:proxy/proxy");
    assert_eq!(state["blocked"][0]["what"], "daemon:proxy/proxy");
    assert!(
        !lines.join("\n").contains(MISSING) || need["target"] == MISSING,
        "the secret's id may be named, never a value"
    );

    let (outcome, lines) = run(&home, &config, &[]);
    assert_eq!(outcome.expect_err("still waiting").status, 1);
    assert!(lines[0].starts_with("setup: needed"), "{lines:?}");
    assert!(
        lines
            .iter()
            .any(|line| line.contains("proxy.upstream_password")),
        "{lines:?}"
    );
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_home_with_nothing_to_set_up_lists_ready_and_ends_with_status_0() {
    let (home, config) = home("ready", "");
    let (outcome, lines) = run(&home, &config, &[]);
    outcome.expect("nothing waits");
    assert_eq!(lines, ["setup: ready"]);
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_need_that_is_not_there_is_a_usage_error_and_a_required_one_cannot_be_left() {
    let (home, config) = home("answers", &waiting());
    let (outcome, _) = run(&home, &config, &["proxy.nothing", "--input", "value=x"]);
    assert_eq!(outcome.expect_err("no such need").status, 2);
    let (outcome, _) = run(&home, &config, &["--skip", "proxy.nothing"]);
    assert_eq!(outcome.expect_err("no such need").status, 2);
    let (outcome, _) = run(&home, &config, &["--skip", "proxy.upstream_password"]);
    let failed = outcome.expect_err("required");
    assert_eq!(failed.status, 1);
    assert!(failed.why.contains("cannot be left"), "{}", failed.why);
    let (outcome, _) = run(&home, &config, &["proxy.upstream_password"]);
    assert_eq!(
        outcome.expect_err("a front that cannot ask").status,
        2,
        "a value comes from the terminal or from --input, never from nothing"
    );
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_file_that_cannot_be_read_is_a_usage_error_naming_it() {
    let (home, config) = home("file", &waiting());
    let missing = home.join("no-such-identity.p12");
    let missing = missing.to_string_lossy().into_owned();
    let (outcome, _) = run(
        &home,
        &config,
        &["proxy.upstream_password", "--file", &missing],
    );
    let failed = outcome.expect_err("no such file");
    assert_eq!(failed.status, 2);
    assert!(
        failed.why.contains("no-such-identity.p12") && failed.why.contains("cannot be read"),
        "{}",
        failed.why
    );
    let _ = std::fs::remove_dir_all(&home);
}
