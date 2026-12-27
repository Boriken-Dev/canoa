//! The seats of one home, as two books of this process (two processes' worth of holders) take, keep, renew and give them back.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "paths, processes and the clock are std's"
)]

use std::sync::Arc;
use std::time::Duration;

use coqui_acp_seats::{Error as SeatError, Holder, Room};

use super::{SeatBook, this_machine};

const LOGIN: &str = "claude-ana";

/// Room for one run on the first candidate, refused otherwise.
fn one_at_most(room: &Room) -> Result<usize, String> {
    let first = &room.accounts[0];
    if first.active < 1 {
        Ok(0)
    } else {
        Err(format!("{} of 1 runs are in use", first.active))
    }
}

fn book(dir: &std::path::Path, kind: &str) -> Arc<SeatBook> {
    SeatBook::open(dir, kind, None).expect("the runs' database opens")
}

fn active(book: &SeatBook) -> u32 {
    book.counts(&[LOGIN.to_owned()]).expect("counted").accounts[0].active
}

/// Moves `run`'s seat back by `by` in the database, as if its holder had not renewed it for that long.
fn age(book: &SeatBook, run: &str, by: Duration) {
    let moved = book
        .runs
        .store()
        .write(|tx| -> Result<u64, SeatError> { book.seats.hold(tx, &[])?.age(&[run], by) })
        .expect("aged");
    assert_eq!(moved, 1, "the seat of {run} is there to age");
}

#[test]
fn a_login_with_room_for_one_takes_one_run_across_two_holders() {
    let dir = super::super::tests::scratch("seats-one");
    let host = book(&dir, "host");
    let runner = book(&dir, "runner");
    let candidates = [LOGIN.to_owned()];

    host.take("task-a", Some("p"), &candidates, one_at_most)
        .expect("room for the first");
    match runner.take("task-b", Some("p"), &candidates, one_at_most) {
        Err(super::Refused::Choice(why)) => assert_eq!(why, "1 of 1 runs are in use"),
        other => panic!("the second run on a full login is refused, not {other:?}"),
    }
    host.release("task-a");
    runner
        .take("task-b", Some("p"), &candidates, one_at_most)
        .expect("room once the first ended");
    assert_eq!(active(&host), 1, "both holders count the same seat");
}

#[test]
fn a_login_s_limit_holds_for_every_holder_until_its_time_or_a_later_reading_with_room() {
    let dir = super::super::tests::scratch("seats-limit");
    let host = book(&dir, "host");
    let runner = book(&dir, "runner");
    let now = crate::usage_splice::unix_now();
    assert!(host.note_limit(LOGIN, None, now + 600));
    // An earlier end does not shorten a limit in force.
    assert!(host.note_limit(LOGIN, None, now + 60));
    assert_eq!(runner.limited_until(LOGIN, None, now), Some(now + 600));
    assert_eq!(runner.limited_until(LOGIN, None, now + 600), None, "lapsed");

    // The reading is made after the limit was noted, by the database's clock.
    std::thread::sleep(Duration::from_millis(1100));
    let mut bucket = coqui_acp_api::Bucket::new("window");
    bucket.limit = Some(100);
    bucket.used = Some(100);
    let mut report = coqui_acp_api::UsageReport::new();
    report.observed_at = now;
    report.buckets = vec![bucket];
    runner.record_reading(LOGIN, Ok(&report));
    assert_eq!(
        host.limited_until(LOGIN, None, now),
        Some(now + 600),
        "full"
    );
    report.buckets[0].used = Some(40);
    runner.record_reading(LOGIN, Ok(&report));
    assert_eq!(host.limited_until(LOGIN, None, now), None, "room again");
}

/// A window of `used` out of 100 for `models`, or for every model when none is named.
fn window(id: &str, models: &[&str], used: u64) -> coqui_acp_api::Bucket {
    let mut bucket = coqui_acp_api::Bucket::new(id);
    bucket.limit = Some(100);
    bucket.used = Some(used);
    if !models.is_empty() {
        bucket.models = coqui_acp_api::Coverage::Only {
            models: models.iter().map(|&model| model.to_owned()).collect(),
        };
    }
    bucket
}

fn report(buckets: Vec<coqui_acp_api::Bucket>) -> coqui_acp_api::UsageReport {
    let mut report = coqui_acp_api::UsageReport::new();
    report.buckets = buckets;
    report
}

#[test]
fn a_limit_on_one_model_leaves_the_login_s_other_models_usable() {
    let dir = super::super::tests::scratch("seats-limit-model");
    let host = book(&dir, "host");
    let now = crate::usage_splice::unix_now();
    assert!(host.note_limit(LOGIN, Some("opus"), now + 600));
    assert_eq!(
        host.limited_until(LOGIN, Some("opus"), now),
        Some(now + 600)
    );
    assert_eq!(host.limited_until(LOGIN, Some("sonnet"), now), None);
    // Each model's limit is its own.
    assert!(host.note_limit(LOGIN, Some("sonnet"), now + 60));
    assert_eq!(
        host.limited_until(LOGIN, Some("sonnet"), now),
        Some(now + 60)
    );
    // A turn that named no model may have run out of any: it holds each until a reading shows that one has room.
    assert!(host.note_limit("bo", None, now + 600));
    assert_eq!(host.limited_until("bo", Some("opus"), now), Some(now + 600));
    std::thread::sleep(Duration::from_millis(20));
    host.record_reading(
        "bo",
        Ok(&report(vec![
            window("opus", &["opus"], 100),
            window("sonnet", &["sonnet"], 10),
        ])),
    );
    assert_eq!(host.limited_until("bo", Some("opus"), now), Some(now + 600));
    assert_eq!(host.limited_until("bo", Some("sonnet"), now), None);
}

#[test]
fn a_new_limit_replaces_one_a_reading_lifted_or_that_lapsed() {
    let dir = super::super::tests::scratch("seats-limit-again");
    let host = book(&dir, "host");
    let now = crate::usage_splice::unix_now();
    let opus = Some("opus");
    let read = |used| {
        std::thread::sleep(Duration::from_millis(20));
        host.record_reading(LOGIN, Ok(&report(vec![window("week", &[], used)])));
        std::thread::sleep(Duration::from_millis(20));
    };
    assert!(host.note_limit(LOGIN, opus, now + 86_400));
    read(40);
    assert!(host.note_limit(LOGIN, opus, now + 600));
    assert_eq!(host.limited_until(LOGIN, opus, now), Some(now + 600));
    // Room ends a limit for good: a window used up later says itself until when.
    read(40);
    read(100);
    assert_eq!(host.limited_until(LOGIN, opus, now), None);
    // So does one that lapsed, whose end the new one's is not compared with.
    assert!(host.note_limit("bo", opus, now - 60));
    assert!(host.note_limit("bo", opus, now + 60));
    assert_eq!(host.limited_until("bo", opus, now), Some(now + 60));
}

#[test]
fn a_used_up_window_of_one_model_counts_for_a_member_whose_model_no_window_names() {
    let shows_room = super::super::readings::shows_room;
    let now = crate::usage_splice::unix_now();
    let full = report(vec![
        window("week", &[], 40),
        window("opus", &["opus"], 100),
        window("sonnet", &["sonnet"], 10),
    ]);
    assert!(!shows_room(&full, Some("claude-opus-5-6"), now));
    assert!(!shows_room(&full, None, now));
    // A window that names the model says which are its.
    assert!(!shows_room(&full, Some("opus"), now));
    assert!(shows_room(&full, Some("sonnet"), now));
    let left = report(vec![window("week", &[], 40), window("opus", &["opus"], 90)]);
    assert!(shows_room(&left, Some("claude-opus-5-6"), now));
    assert!(shows_room(&left, None, now));
}

#[test]
fn a_reading_older_than_a_limit_is_made_again() {
    let dir = super::super::tests::scratch("seats-limit-stale");
    let host = book(&dir, "host");
    let fresh = || host.reading(LOGIN).expect("was read").fresh();
    host.record_reading(LOGIN, Ok(&report(vec![window("week", &[], 40)])));
    assert!(fresh());
    std::thread::sleep(Duration::from_millis(20));
    assert!(host.note_limit(LOGIN, Some("opus"), 4_000_000_000));
    assert!(!fresh(), "it says nothing of the limit noted since");
    std::thread::sleep(Duration::from_millis(20));
    host.record_reading(LOGIN, Ok(&report(vec![window("week", &[], 100)])));
    assert!(fresh());
}

#[test]
fn a_person_s_own_session_is_kept_over_the_cap() {
    let dir = super::super::tests::scratch("seats-keep");
    let host = book(&dir, "host");
    let candidates = [LOGIN.to_owned()];
    host.take("task-a", None, &candidates, one_at_most)
        .expect("room");
    host.keep("session:1", None, LOGIN)
        .expect("a person's session is never refused");
    assert_eq!(active(&host), 2);
}

#[test]
fn a_seat_whose_holder_stopped_renewing_lapses_and_a_run_that_goes_on_keeps_its_own() {
    let dir = super::super::tests::scratch("seats-lapse");
    let stalled = book(&dir, "runner");
    let other = book(&dir, "runner");
    let candidates = [LOGIN.to_owned()];
    stalled
        .take("task-a", None, &candidates, one_at_most)
        .expect("room");
    age(&stalled, "task-a", super::TTL + Duration::from_secs(1));
    assert_eq!(active(&other), 0, "a lapsed seat counts for nobody");

    // The run went on: its holder renews late, finds the seat gone, and keeps it again.
    stalled.renew_now();
    assert_eq!(
        active(&other),
        1,
        "the run that goes on holds its seat again"
    );
    match other.take("task-b", None, &candidates, one_at_most) {
        Err(super::Refused::Choice(_)) => {}
        other => panic!("the kept seat counts, not {other:?}"),
    }
}

#[test]
fn a_run_that_ends_while_its_lapsed_seat_is_written_again_leaves_none_behind() {
    let dir = super::super::tests::scratch("seats-ended");
    let host = book(&dir, "host");
    let other = book(&dir, "runner");
    host.take("task-a", None, &[LOGIN.to_owned()], one_at_most)
        .expect("room");
    let kept = host.held()["task-a"].clone();
    host.release("task-a");
    host.keep_lapsed("task-a", &kept)
        .expect("the late write itself goes through");
    assert_eq!(active(&other), 0, "the run has ended, so nothing holds it");
}

#[test]
fn the_seats_of_a_process_that_ended_are_dropped_by_the_next_take() {
    let dir = super::super::tests::scratch("seats-dead");
    let book = book(&dir, "runner");
    let mut ended = if cfg!(windows) {
        std::process::Command::new("cmd")
            .args(["/c", "exit"])
            .spawn()
    } else {
        std::process::Command::new("true").spawn()
    }
    .expect("a process that ends at once");
    let pid = ended.id();
    ended.wait().expect("it ended");
    let gone = Holder::new(format!("runner:{pid}:gone"), this_machine(), pid, 0);
    book.runs
        .store()
        .write(|tx| -> Result<(), SeatError> {
            book.seats
                .hold(tx, &[])?
                .keep("task-gone", &gone, None, LOGIN, book.lifetime)
                .map(drop)
        })
        .expect("kept for the process that ended");
    assert_eq!(active(&book), 1);
    book.take("task-b", None, &[LOGIN.to_owned()], one_at_most)
        .expect("the ended process's seat was dropped first");
}

#[test]
fn a_reading_one_process_kept_is_what_another_lists_and_nothing_is_read_for_a_login_never_read() {
    let dir = super::super::tests::scratch("seats-reading");
    let host = book(&dir, "host");
    let list = book(&dir, "list");
    assert_eq!(
        super::super::standing::left_text(&super::super::standing::kept_reading(&list, "work")),
        "left unknown (never read)"
    );
    let mut report = coqui_acp_api::UsageReport::new();
    report.supported = true;
    let bucket = |id: &str, used| {
        let mut bucket = coqui_acp_api::Bucket::new(id);
        bucket.limit = Some(100);
        bucket.used = Some(used);
        bucket
    };
    report.buckets = vec![bucket("five_hour", 40), bucket("seven_day", 75)];
    host.record_reading("work", Ok(&report));
    let kept = super::super::standing::kept_reading(&list, "work");
    assert!(kept.fresh, "{kept:?}");
    assert_eq!(kept.windows.len(), 2, "{kept:?}");
    let text = super::super::standing::left_text(&kept);
    assert!(text.starts_with("25.0% left (read "), "{text}");
    host.record_reading("work", Err("the program could not be reached"));
    assert!(
        super::super::standing::left_text(&super::super::standing::kept_reading(&list, "work"))
            .starts_with("left unknown (read "),
    );
}
