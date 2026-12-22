//! A run: one brief handed to an agent with nothing else running, by a process of its own (the runner) that outlives the command
//! that started it. Its row is in `HOME/runs/runs.sqlite3`; its working files are under `HOME/runs/ID/`; while it runs it answers
//! on a pipe only the home's own key may use. Nothing else of the home is written: the runner takes no lock of the home, binds
//! no address and keeps no host state, so it runs beside a `canoa serve` on the same home as well as alone.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "paths are std's"
)]

pub(crate) mod detach;
pub(crate) mod link;
pub(crate) mod records;
pub(crate) mod runner;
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

/// The folder of a home's runs.
pub(crate) fn dir(home: &Path) -> PathBuf {
    home.join("runs")
}

/// The folder of one run: its log, its brief and, on Unix, its socket.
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

/// The exit status a run's final state gives, and `None` while it goes on.
pub(crate) fn exit_of(state: &str, last_kind: Option<&str>) -> Option<i32> {
    use records::state;
    match state {
        state::COMPLETED => Some(EXIT_COMPLETED),
        state::FAILED => Some(EXIT_FAILED),
        state::LOST => Some(EXIT_LOST),
        state::INPUT_REQUIRED => Some(EXIT_INPUT),
        state::REJECTED if last_kind == Some("no_room") => Some(EXIT_NO_ROOM),
        state::CANCELED | state::REJECTED => Some(EXIT_CANCELED),
        _ => None,
    }
}
