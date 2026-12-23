//! The one clock a run's waits read: when an unanswered question gives up, how long `task wait --idle` has seen nothing, when
//! `--timeout` passes, and the times a run's row records. It is the computer's clock; a build with the `test-clock` feature adds
//! the seconds written in the file `CANOA_TEST_CLOCK` names, read at each call, so a test moves time on rather than sleeping.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "the clock is std's"
)]

use std::time::Duration;

/// The variable naming the file whose seconds a test build adds to the clock.
#[cfg(feature = "test-clock")]
pub(crate) const TEST_CLOCK: &str = "CANOA_TEST_CLOCK";

/// Unix milliseconds now.
pub(crate) fn now_ms() -> i64 {
    let since = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    i64::try_from(since.as_millis())
        .unwrap_or(i64::MAX)
        .saturating_add(ahead_ms())
}

/// How far a test moved the clock on, in milliseconds; none in a build without `test-clock`.
#[cfg(feature = "test-clock")]
fn ahead_ms() -> i64 {
    std::env::var_os(TEST_CLOCK)
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|text| text.trim().parse::<i64>().ok())
        .map_or(0, |seconds| seconds.saturating_mul(1000))
}

#[cfg(not(feature = "test-clock"))]
const fn ahead_ms() -> i64 {
    0
}

/// A time `after` from now on this clock, in Unix milliseconds.
pub(crate) fn after(after: Duration) -> i64 {
    now_ms().saturating_add(i64::try_from(after.as_millis()).unwrap_or(i64::MAX))
}

/// Whether the time `at` (Unix milliseconds) has come.
pub(crate) fn passed(at: i64) -> bool {
    now_ms() >= at
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_after_now_has_not_come_and_one_before_has() {
        assert!(!passed(after(Duration::from_secs(60))));
        assert!(passed(now_ms() - 1));
    }
}
