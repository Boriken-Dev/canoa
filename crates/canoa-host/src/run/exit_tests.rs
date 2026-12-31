//! How a run's ending reads: its exit status for each reason, the reason a refused start names, the login its row says, and
//! whether a runner whose claim lapsed is still there.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "processes and paths are std's"
)]

use std::path::Path;
use std::process::{Command, Stdio};

use super::records::{Run, state};
use super::{refusal, runner};
use crate::delegate::role::NoPick;

#[test]
fn each_ending_has_its_status_and_the_reason_a_start_was_refused_decides_it() {
    let cases = [
        (state::COMPLETED, None, Some(0)),
        (state::FAILED, None, Some(1)),
        (state::FAILED, Some(super::POLICY), Some(14)),
        (state::REJECTED, Some(refusal::REFUSED), Some(2)),
        (state::REJECTED, None, Some(2)),
        (state::LOST, None, Some(3)),
        (state::REJECTED, Some(refusal::NO_ROOM), Some(4)),
        (state::INPUT_REQUIRED, None, Some(5)),
        (state::CANCELED, None, Some(6)),
        (state::REJECTED, Some(refusal::FAILED), Some(6)),
        (state::WORKING, None, None),
        (state::STARTING, None, None),
    ];
    for (state, why, status) in cases {
        assert_eq!(super::exit_of(state, why), status, "{state} {why:?}");
    }
    // What a role's pick answers comes to the reason the row records, and so to its status.
    let refused = NoPick::Refused("role \"r\" is not one this session may use".to_owned());
    let no_room = NoPick::NoRoom("no member of pool r can take a turn".to_owned());
    let failed = NoPick::Failed("the host is stopping".to_owned());
    assert_eq!(runner::refusal_of(&refused.error()), refusal::REFUSED);
    assert_eq!(runner::refusal_of(&no_room.error()), refusal::NO_ROOM);
    assert_eq!(runner::refusal_of(&failed.error()), refusal::FAILED);
    // An agent's own refusal (a source the run may not name, a model it does not list) is a refusal.
    let named = coqui_a2a::error::A2aError::new(
        coqui_a2a::error::ErrorKind::InvalidParams,
        "no entry nobody",
    );
    assert_eq!(runner::refusal_of(&named), refusal::REFUSED);
    let broken = coqui_a2a::error::A2aError::new(coqui_a2a::error::ErrorKind::Internal, "broken");
    assert_eq!(runner::refusal_of(&broken), refusal::FAILED);
}

#[test]
fn the_row_names_the_login_the_agent_ran_on() {
    let dir = super::tests::scratch("logins");
    let text = format!(
        "[host.agents.usual]\nharness = \"claude\"\n\n\
         [host.agents.folder]\nharness = \"claude\"\nlogin_dir = {}\n\n\
         [host.agents.plain]\nprogram = \"agent\"\n",
        toml::Value::String(dir.join("ana").display().to_string())
    );
    let config = crate::config::Config::from_str_in(&text, &dir).expect("parses");
    assert_eq!(
        super::seats::login_of(&config, "usual", None).as_deref(),
        Some("local:claude")
    );
    assert_eq!(
        super::seats::login_of(&config, "usual", Some("work")).as_deref(),
        Some("work")
    );
    assert_eq!(
        super::seats::login_of(&config, "folder", Some(coqui_acp_api::LOCAL_ACCOUNT)),
        Some(crate::kind::login_dir::usage_id(&dir.join("ana"), "claude"))
    );
    assert_eq!(
        super::seats::login_of(&config, "plain", None).as_deref(),
        Some("agent:plain")
    );
}

/// A row held by the process `pid` that started at `started`, whose claim lapsed an hour before `now`.
fn lapsed(pid: u32, started: Option<i64>, now: f64) -> Run {
    Run {
        id: "1234abcd".to_owned(),
        state: state::WORKING.to_owned(),
        pid: Some(i64::from(pid)),
        pid_started: started,
        claimed_by: Some("runner".to_owned()),
        claimed_until: Some(now - 3600.0),
        ..Run::default()
    }
}

#[test]
fn a_claim_that_lapsed_while_its_runner_lives_is_no_lost_run() {
    let home = Path::new("/nowhere");
    let now = 2_000_000_000.0;
    // This process stands for a runner whose clock moved forward (or that slept) past its claim: it is there, so the run is not lost.
    let own = lapsed(std::process::id(), super::own_start(), now);
    assert!(!super::runner_gone(home, &own));
    assert_eq!(
        own.shown_state(now, |row| super::runner_gone(home, row)),
        state::WORKING
    );
    // A process that ended is gone, and so is a process now holding an id with another start time.
    let mut child = if cfg!(windows) {
        Command::new("cmd")
            .args(["/C", "exit 0"])
            .stdin(Stdio::null())
            .spawn()
    } else {
        Command::new("true").stdin(Stdio::null()).spawn()
    }
    .expect("a process starts");
    let pid = child.id();
    let started = match crate::usage_splice::started(pid) {
        crate::usage_splice::Started::At(at) => i64::try_from(at).ok(),
        _ => None,
    };
    child.wait().expect("it ends");
    let ended = lapsed(pid, started, now);
    assert!(super::runner_gone(home, &ended));
    assert_eq!(
        ended.shown_state(now, |row| super::runner_gone(home, row)),
        state::LOST
    );
    if let Some(at) = super::own_start() {
        let reused = lapsed(std::process::id(), Some(at + 1), now);
        assert!(
            super::runner_gone(home, &reused),
            "another process took the id"
        );
    }
}

#[test]
fn the_exit_table_is_one_and_the_docs_say_it_line_for_line() {
    // Read from the repository at test time: the crate carries no file from outside its folder.
    let docs =
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/host.md"))
            .expect("docs/host.md beside the crate");
    let codes = [
        super::EXIT_COMPLETED,
        super::EXIT_FAILED,
        super::EXIT_USAGE,
        super::EXIT_LOST,
        super::EXIT_NO_ROOM,
        super::EXIT_INPUT,
        super::EXIT_CANCELED,
        super::EXIT_TIMEOUT,
        super::EXIT_IDLE,
        super::EXIT_STOPPING,
        super::EXIT_USED_UP,
        super::EXIT_NOT_STARTED,
        super::EXIT_UNREADABLE,
        super::EXIT_STOPPED_SHORT,
        super::EXIT_POLICY,
    ];
    let lines: Vec<&str> = super::EXIT_CODES.lines().skip(1).collect();
    assert_eq!(lines.len(), codes.len(), "{}", super::EXIT_CODES);
    for (line, code) in lines.iter().zip(codes) {
        assert!(line.trim().starts_with(&format!("{code}  ")), "{line}");
        assert!(docs.contains(line.trim()), "docs/host.md lacks: {line}");
    }
}
