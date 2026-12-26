//! Whose program asks for a link, by what the system says of it: the process at the other end of the pipe and the processes it
//! was started from, never anything the program says. A program an agent started does not answer for the person, so it gets no
//! link: that is one below this host, other than through what the host started for the person (the shell of a terminal, an
//! editor), or one below a run.
//!
//! What this cannot tell: a program that left the line of its parents (on Unix, one whose parent ended and was given another;
//! on Windows, one whose parent ended) reads as the person's, and nothing here stops a program of the same user from reading
//! the home's keys itself.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a path is std's"
)]

use std::path::Path;

use crate::run::records::{Runs, state};

/// The most runs read to find a runner among a caller's parents.
const MOST_RUNS_READ: usize = 10_000;

const UNKNOWN: &str = "this host cannot tell which program is asking, so it does not link it";
const BY_HOST: &str = "this host does not link a program that it or one of its agents started: what an agent starts does not \
                       answer for the person";
const BY_RUN: &str = "this host does not link a program started below an agent's run: what an agent starts does not answer \
                      for the person";

/// Why the process `peer` may not link to the host of `home`, in words; `None` when it may.
pub(super) fn refusal(home: &Path, peer: Option<u32>) -> Option<&'static str> {
    let Some(line) = peer.and_then(crate::usage_splice::line) else {
        return Some(UNKNOWN);
    };
    let Some(runners) = runners(home) else {
        return Some(UNKNOWN);
    };
    let ledger = crate::activity::ledger();
    judged(
        &line,
        std::process::id(),
        |pid| ledger.is_persons(pid),
        &runners,
    )
}

/// The processes that run the runs of `home` now; `None` when its runs cannot be read.
fn runners(home: &Path) -> Option<Vec<u32>> {
    let dir = crate::run::dir(home);
    if !dir.is_dir() {
        return Some(Vec::new());
    }
    let (runs, _) = Runs::open(&dir).ok()?.list(MOST_RUNS_READ).ok()?;
    Some(
        runs.iter()
            .filter(|run| !state::is_final(&run.state))
            .filter_map(|run| {
                let pid = u32::try_from(run.pid?).ok()?;
                crate::run::seats::alive(pid, run.pid_started.unwrap_or(0)).then_some(pid)
            })
            .collect(),
    )
}

/// The rule over a caller's `line`, the caller first and then what it was started from, nearest first: the first of its
/// processes that says whose it is decides.
fn judged(
    line: &[u32],
    host: u32,
    persons: impl Fn(u32) -> bool,
    runners: &[u32],
) -> Option<&'static str> {
    for &pid in line {
        if persons(pid) {
            return None;
        }
        if pid == host {
            return Some(BY_HOST);
        }
        if runners.contains(&pid) {
            return Some(BY_RUN);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_host_or_a_run_started_is_refused_unless_it_was_started_for_the_person() {
        // The host is 10, a terminal's shell of it 30, a run's runner 20.
        let judged = |line: &[u32]| judged(line, 10, |pid| pid == 30, &[20]);
        assert_eq!(judged(&[50, 2, 1]), None, "the person's own terminal");
        assert_eq!(judged(&[50, 40, 10, 1]), Some(BY_HOST), "an agent's");
        assert_eq!(judged(&[50, 10]), Some(BY_HOST), "the host's own child");
        assert_eq!(judged(&[50, 30, 10]), None, "the host's terminal");
        assert_eq!(judged(&[50, 40, 30, 10]), None, "below that terminal");
        assert_eq!(judged(&[50, 40, 20, 2]), Some(BY_RUN), "a run's agent's");
        assert_eq!(
            judged(&[50, 20, 30, 10]),
            Some(BY_RUN),
            "a run of the terminal"
        );
    }
}
