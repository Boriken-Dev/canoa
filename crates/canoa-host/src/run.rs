//! A run: one brief handed to an agent with nothing else running, by a process of its own (the runner) that outlives the command
//! that started it. Its row is in `HOME/runs/runs.sqlite3`; its working files are under `HOME/runs/ID/`; while it runs it answers
//! on a pipe only the home's own key may use. Words sent to a working run are written to its inbox and the runner queues them; the
//! pipe is still how a question is answered. Nothing else of the home is written: the runner takes no lock of the home, binds
//! no address and keeps no host state, so it runs beside a `canoa serve` on the same home as well as alone.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "paths are std's"
)]

pub(crate) mod clock;
pub(crate) mod detach;
#[cfg(test)]
mod exit_tests;
pub(crate) mod inbox;
pub(crate) mod link;
pub(crate) mod readings;
pub(crate) mod records;
pub(crate) mod runner;
pub(crate) mod said;
pub(crate) mod seats;
pub(crate) mod spending;
pub(crate) mod standing;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};

use sha2::{Digest as _, Sha256};

use crate::pipe::{self, PipeName};

/// How a run's command ends: the agent ended its turn (which says nothing of whether its work is right).
pub(crate) const EXIT_COMPLETED: i32 = 0;
/// The task failed.
pub(crate) const EXIT_FAILED: i32 = 1;
/// The command was used wrongly, or refused.
pub(crate) const EXIT_USAGE: i32 = 2;
/// The runner ended without a final state.
pub(crate) const EXIT_LOST: i32 = 3;
/// No member of the role had room.
pub(crate) const EXIT_NO_ROOM: i32 = 4;
/// The agent asked a question and waits for its answer.
pub(crate) const EXIT_INPUT: i32 = 5;
/// The task was canceled or rejected.
pub(crate) const EXIT_CANCELED: i32 = 6;
/// `--timeout` passed first.
pub(crate) const EXIT_TIMEOUT: i32 = 7;
/// `task wait --idle` saw no update from the agent for that long.
pub(crate) const EXIT_IDLE: i32 = 8;
/// `task --stop` asked the run to stop, and it had not ended when the command stopped waiting.
pub(crate) const EXIT_STOPPING: i32 = 9;
/// The run's member ran out of usage and no other could go on with it.
pub(crate) const EXIT_USED_UP: i32 = 10;
/// The agent never took its task, so nothing was done.
pub(crate) const EXIT_NOT_STARTED: i32 = 11;
/// The row's `last_kind` and `why` of a run whose agent never took its task.
pub(crate) const NOT_STARTED: &str = "not_started";
pub(crate) const NOT_STARTED_WHY: &str = "not started";
/// A wait could not read the runs for too long to say how they stand.
pub(crate) const EXIT_UNREADABLE: i32 = 12;
/// The agent's turn ended after a tool call with no final message.
pub(crate) const EXIT_STOPPED_SHORT: i32 = 13;
/// The row's `last_kind` and `why` of such a run.
pub(crate) const STOPPED_SHORT: &str = "stopped_half_way";
pub(crate) const STOPPED_SHORT_WHY: &str = "stopped half way";
/// The `last_kind` of a run that failed for lack of usage.
pub(crate) const USED_UP: &str = "used_up";
/// The provider's policy stopped the agent's turn.
pub(crate) const EXIT_POLICY: i32 = 14;
/// The row's `last_kind` and `why` of such a run.
pub(crate) const POLICY: &str = "policy";
pub(crate) const POLICY_WHY: &str = "stopped by the provider's policy";

/// How `canoa run` and `canoa task` end: the one table, which `--help` prints and the docs repeat line for line.
pub(crate) const EXIT_CODES: &str = "Exit status:
  0  completed: the agent ended its turn (not that its work is right; read its reply)
  1  failed
  2  usage, or refused (an answer to a question that has ended, a run deeper than max_depth)
  3  lost: the run's runner ended without a final state
  4  no member of the role has room (a follow-up: the login its session is on has none)
  5  the agent asked a question and waits for its answer
  6  canceled or rejected
  7  --timeout passed (the run goes on)
  8  --idle passed with no update from the agent (the run goes on)
  9  --stop: the run was asked to stop and had not ended 30 seconds later (it may still be ending)
  10  out of usage: the run ran out and no member of the role could go on (a run that never began for lack of room is 4)
  11  not started: the agent never took its task, so nothing was done and it may be begun again
  12  a wait could not read the runs for a minute (the runs go on)
  13  stopped half way: the turn ended after a tool call with no final message, or the reply lacks the --ends-with word
  14  stopped by the provider's policy: handed to no other agent, account or model, so whoever started the run decides";

/// What [`EXIT_CODES`] says `status` means, from its table.
pub(crate) fn exit_meaning(status: i32) -> Option<&'static str> {
    EXIT_CODES.lines().skip(1).find_map(|line| {
        let (code, words) = line.trim_start().split_once("  ")?;
        (code.parse::<i32>().ok()? == status).then(|| words.trim())
    })
}

/// The folder of a home's runs.
pub(crate) fn dir(home: &Path) -> PathBuf {
    home.join("runs")
}

/// The folder of one run: its log and, on Unix, its socket.
pub(crate) fn run_dir(home: &Path, id: &str) -> PathBuf {
    dir(home).join(id)
}

/// A new run id: the time in seconds and four random bytes, as hex, so ids sort by when they were made.
pub(crate) fn new_id() -> String {
    let mut random = [0_u8; 4];
    let _ = getrandom::fill(&mut random);
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    format!("{seconds:x}{}", data_encoding::HEXLOWER.encode(&random))
}

/// Whether `id` could be a run's: what [`new_id`] makes, so a command line never names a path.
pub(crate) fn is_id(id: &str) -> bool {
    (8..=32).contains(&id.len())
        && id
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
}

/// Where the runner of run `id` answers: on Windows `canoa-run-H-ID`, H the first 8 hex digits of the home path's digest; elsewhere
/// `HOME/runs/ID/a2a.sock`.
///
/// # Errors
///
/// The system has no place for it.
pub(crate) fn pipe_name(home: &Path, id: &str) -> Result<PipeName, pipe::Error> {
    if cfg!(windows) {
        let path = std::fs::canonicalize(home)
            .or_else(|_| std::path::absolute(home))
            .unwrap_or_else(|_| home.to_owned());
        let text = path.to_string_lossy().to_lowercase();
        let digest = Sha256::digest(text.as_bytes());
        let hex = data_encoding::HEXLOWER.encode(&digest[..4]);
        return PipeName::named(&format!("{}-run-{hex}-{id}", canoa::brand::PROGRAM));
    }
    PipeName::at(run_dir(home, id).join("a2a.sock"))
}

/// Why a run's task never began, as its row's `last_kind` names it beside the state `rejected`.
pub(crate) mod refusal {
    /// The run asked for what may not be had: a role or an agent the run may not use, a choice the agent refuses.
    pub(crate) const REFUSED: &str = "refused";
    /// No member of the role had room.
    pub(crate) const NO_ROOM: &str = "no_room";
    /// The same, with usage among the reasons.
    pub(crate) const USED_UP: &str = "used_up";
    /// The choice of a member failed (the accounts could not be read, the serving was stopping).
    pub(crate) const FAILED: &str = "pick_failed";
}

/// The exit status a run's final state gives, and `None` while it goes on: the one table of what each ending means.
///
/// | state | why it never began | status |
/// | --- | --- | --- |
/// | `completed` | | 0 |
/// | `failed` | | 1 |
/// | `failed` | `used_up` | 10 |
/// | `failed` | `not_started` | 11 |
/// | `failed` | `stopped_half_way` | 13 |
/// | `failed` | `policy` | 14 |
/// | `rejected` | `refused`, or none said | 2 |
/// | `lost` | | 3 |
/// | `rejected` | `no_room` | 4 |
/// | `input_required` | | 5 |
/// | `canceled` | | 6 |
/// | `rejected` | `pick_failed` | 6 |
pub(crate) fn exit_of(state: &str, last_kind: Option<&str>) -> Option<i32> {
    use records::state;
    match (state, last_kind) {
        (state::COMPLETED, _) => Some(EXIT_COMPLETED),
        (state::FAILED, Some(USED_UP)) => Some(EXIT_USED_UP),
        (state::FAILED, Some(NOT_STARTED)) => Some(EXIT_NOT_STARTED),
        (state::FAILED, Some(STOPPED_SHORT)) => Some(EXIT_STOPPED_SHORT),
        (state::FAILED, Some(POLICY)) => Some(EXIT_POLICY),
        (state::FAILED, _) => Some(EXIT_FAILED),
        (state::LOST, _) => Some(EXIT_LOST),
        (state::INPUT_REQUIRED, _) => Some(EXIT_INPUT),
        (state::REJECTED, Some(refusal::NO_ROOM | refusal::USED_UP)) => Some(EXIT_NO_ROOM),
        (state::REJECTED, Some(refusal::FAILED)) | (state::CANCELED, _) => Some(EXIT_CANCELED),
        (state::REJECTED, _) => Some(EXIT_USAGE),
        _ => None,
    }
}

/// Whether the process that answers for the run `row` of `home` is gone: the process its row names, told apart from one that
/// later took its id by when it started; where the system cannot say, the runner's pipe, which nothing answers once it ended.
pub(crate) fn runner_gone(home: &Path, row: &records::Run) -> bool {
    use crate::usage_splice::{Started, started};
    let pid = row.pid.and_then(|pid| u32::try_from(pid).ok());
    let by_process = match (pid, row.pid_started) {
        (Some(pid), Some(at)) => match started(pid) {
            Started::At(now) => Some(i64::try_from(now).ok() != Some(at)),
            Started::Gone => Some(true),
            Started::Unknown => None,
        },
        (Some(pid), None) => (started(pid) == Started::Gone).then_some(true),
        (None, _) => None,
    };
    by_process.unwrap_or_else(|| {
        if row.pipe.is_none() {
            return true;
        }
        pipe_name(home, &row.id).ok().is_none_or(|name| {
            matches!(
                pipe::PipeChannel::connect(&name, 64),
                Err(pipe::Error::NotListening)
            )
        })
    })
}

/// When this process started, as [`runner_gone`] reads it of another.
pub(crate) fn own_start() -> Option<i64> {
    match crate::usage_splice::started(std::process::id()) {
        crate::usage_splice::Started::At(at) => i64::try_from(at).ok(),
        _ => None,
    }
}
