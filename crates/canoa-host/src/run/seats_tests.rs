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
    assert!(host.note_limit(LOGIN, None, Some(now + 600)));
    // An earlier end does not shorten a limit in force.
    assert!(host.note_limit(LOGIN, None, Some(now + 60)));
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
    assert!(host.note_limit(LOGIN, Some("opus"), Some(now + 600)));
    assert_eq!(
        host.limited_until(LOGIN, Some("opus"), now),
        Some(now + 600)
    );
    assert_eq!(host.limited_until(LOGIN, Some("sonnet"), now), None);
    // Each model's limit is its own.
    assert!(host.note_limit(LOGIN, Some("sonnet"), Some(now + 60)));
    assert_eq!(
        host.limited_until(LOGIN, Some("sonnet"), now),
        Some(now + 60)
    );
    // A turn that named no model may have run out of any: it holds each until a reading shows that one has room.
    assert!(host.note_limit("bo", None, Some(now + 600)));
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
    assert!(host.note_limit(LOGIN, opus, Some(now + 86_400)));
    read(40);
    assert!(host.note_limit(LOGIN, opus, Some(now + 600)));
    assert_eq!(host.limited_until(LOGIN, opus, now), Some(now + 600));
    // Room ends a limit for good: a window used up later says itself until when.
    read(40);
    read(100);
    assert_eq!(host.limited_until(LOGIN, opus, now), None);
    // So does one that lapsed, whose end the new one's is not compared with.
    assert!(host.note_limit("bo", opus, Some(now - 60)));
    assert!(host.note_limit("bo", opus, Some(now + 60)));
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
    assert!(host.note_limit(LOGIN, Some("opus"), Some(4_000_000_000)));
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
    let read_at = kept.read_at;
    assert_eq!(kept.windows.len(), 2, "{kept:?}");
    let text = super::super::standing::left_text(&kept);
    assert!(text.starts_with("25.0% left (read "), "{text}");
    host.record_reading("work", Err("the program could not be reached"));
    let kept = super::super::standing::kept_reading(&list, "work");
    assert!(!kept.fresh, "{kept:?}");
    assert_eq!(kept.read_at, read_at, "the failure has its own timestamp");
    assert_eq!(kept.windows.len(), 2, "{kept:?}");
    let json = serde_json::to_value(&kept).expect("usage row");
    assert_eq!(json["windows"][1]["left_permille"], 250);
    assert!(json["age_seconds"].is_number());
    assert!(json["failed"].is_string());
    let text = super::super::standing::left_text(&kept);
    assert!(text.starts_with("25.0% left"), "{text}");
    assert!(text.contains("the newest reading failed"), "{text}");
}

#[test]
fn a_reading_one_process_kept_counts_only_windows_that_have_not_reset() {
    use coqui_acp_api::Refill;

    let dir = super::super::tests::scratch("seats-reading-reset");
    let host = book(&dir, "host");
    let list = book(&dir, "list");
    let now = crate::usage_splice::unix_now();
    let mut hour = window("hour", &[], 100);
    hour.refill = Refill::FixedWindow {
        length: None,
        resets_at: Some(now + 30),
    };
    let mut week = window("week", &[], 82);
    week.refill = Refill::FixedWindow {
        length: None,
        resets_at: Some(now + 60),
    };
    host.record_reading(LOGIN, Ok(&report(vec![hour, week])));
    host.record_reading(LOGIN, Err("the server could not be reached"));
    let last = list.reading(LOGIN).expect("an attempt");
    let report = last.report.expect("the earlier reading");
    assert!(super::super::readings::blocker(&report, None, now).is_some());
    assert!(super::super::readings::shows_room(&report, None, now + 30));
    assert!(!super::super::readings::shows_room(&report, None, now + 60));
}

#[test]
fn a_reading_one_process_kept_is_waited_for_by_one_that_asks_meanwhile() {
    let dir = super::super::tests::scratch("seats-reading-meanwhile");
    let (inside, entered) = std::sync::mpsc::channel();
    let home = dir.clone();
    let first = std::thread::spawn(move || {
        book(&home, "first")
            .ask_usage("work", false, || {
                inside.send(()).expect("the second asks now");
                std::thread::sleep(std::time::Duration::from_millis(500));
                Ok(crate::options::UsageRead {
                    report: report(vec![window("week", &[], 82)]),
                    account: None,
                    keep: true,
                })
            })
            .map(|read| read.report.buckets[0].used)
    });
    entered.recv().expect("the first is asking");
    let second = book(&dir, "second")
        .ask_usage("work", false, || {
            panic!("one process asks the provider at a time")
        })
        .map(|read| read.report.buckets[0].used);
    assert_eq!(second, Ok(Some(82)));
    assert_eq!(first.join().expect("no panic"), Ok(Some(82)));
}

#[test]
fn a_reading_one_process_kept_holds_the_next_one_off_only_after_a_429() {
    let dir = super::super::tests::scratch("seats-reading-retry");
    let host = book(&dir, "host");
    let now = crate::usage_splice::unix_now();
    host.record_reading("work", Err("the server answered status 429"));
    let until = host.reading("work").and_then(|last| last.retry_at);
    assert!(until.is_some_and(|until| until > now), "{until:?}");
    assert!(
        host.ask_usage("work", true, || panic!("asked again too soon"))
            .is_err()
    );
    host.record_reading("home", Err("the server could not be reached"));
    let again = host
        .ask_usage("home", true, || {
            Ok(crate::options::UsageRead {
                report: report(vec![window("week", &[], 82)]),
                account: None,
                keep: true,
            })
        })
        .map(|read| read.report.buckets[0].used);
    assert_eq!(
        again,
        Ok(Some(82)),
        "a refresh after any other failure asks"
    );
}

#[test]
fn a_reading_one_process_kept_serves_a_login_folder_listing() {
    let dir = crate::pools::gather::tests::Dir::new();
    let folder = dir.0.join("login");
    std::fs::create_dir(&folder).expect("login folder");
    let host = book(&dir.0.join("runs"), "host");
    let list = book(&dir.0.join("runs"), "list");
    let harness = "stand-in";
    let login = crate::kind::login_dir::usage_id(&folder, harness);
    host.record_reading(&login, Ok(&report(vec![window("week", &[], 82)])));
    let config = crate::config::Config::from_str_in("", &dir.0).expect("empty configuration");
    let root = dir.0.join("accounts");
    let store = crate::accounts::Accounts::in_files(&root);
    let report = super::super::readings::through(&list, || {
        crate::options::usage_in_folder(&config, harness, &folder, &store)
    })
    .expect("the listing used the reading from the other book");
    assert_eq!(report.buckets[0].used, Some(82));
}

#[test]
fn a_reading_one_process_kept_warns_once_per_login_and_reason_with_safe_text() {
    let dir = crate::pools::gather::tests::Dir::new();
    let first = book(&dir.0, "first");
    let second = book(&dir.0, "second");
    let log = crate::log_capture_tests::Captured::from(tracing::Level::INFO);
    let reason = "the server answered status 503 at https://example.invalid/?token=sample-secret";
    first.record_reading("ana", Err(reason));
    second.record_reading("ana", Err(reason));
    second.record_reading("person", Err(reason));
    first.record_reading("ana", Err("the server answered status 502"));
    let log = log.text();
    assert_eq!(log.matches("WARN").count(), 3, "{log}");
    assert_eq!(log.matches("status 503").count(), 2, "{log}");
    assert_eq!(log.matches("status 502").count(), 1, "{log}");
    assert!(!log.contains("sample-secret"), "{log}");
    assert!(log.contains("https://example.invalid/"), "{log}");
}

#[test]
fn a_limit_that_said_no_time_holds_twice_as_long_each_time_it_comes_back() {
    use super::super::readings::untimed_until;
    let hour = 60 * 60;
    let mut had = None;
    let mut now = 1_000_000;
    for held in [hour / 4, hour / 2, hour, 2 * hour, 4 * hour, 4 * hour] {
        let until = untimed_until(had, now).expect("the one before lapsed");
        assert_eq!(until - now, held);
        assert_eq!(untimed_until(Some((now, until)), now + 1), None, "it holds");
        had = Some((now, until));
        now = until + 60;
    }
    // One that named its own end, days away, says nothing of this one.
    assert_eq!(
        untimed_until(Some((now - 90 * hour, now - 1)), now),
        Some(now + hour / 4)
    );
}

#[test]
fn a_login_refused_with_no_word_since_says_when_until_a_turn_on_it_ends_well() {
    let dir = super::super::tests::scratch("seats-untimed");
    let host = book(&dir, "host");
    let runner = book(&dir, "runner");
    let now = crate::usage_splice::unix_now();
    assert_eq!(runner.refused_at(LOGIN, None, now), None);
    assert!(host.note_limit(LOGIN, None, None));
    let held = runner.limited_until(LOGIN, None, now).expect("it holds");
    assert!((now + 899..=now + 905).contains(&held), "{held} from {now}");
    // A second refusal while it holds, as of two runs at once, is the same one.
    assert!(runner.note_limit(LOGIN, None, None));
    assert_eq!(host.limited_until(LOGIN, None, now), Some(held));

    assert_eq!(runner.limited_until(LOGIN, None, held), None, "lapsed");
    assert!(runner.refused_at(LOGIN, None, held).is_some());
    host.lift_limit(LOGIN, None);
    assert_eq!(runner.refused_at(LOGIN, None, held), None);
}

#[test]
fn a_turn_that_ended_well_lifts_its_model_s_limit_and_a_lapsed_one_that_named_none() {
    let dir = super::super::tests::scratch("seats-lifted");
    let host = book(&dir, "host");
    let now = crate::usage_splice::unix_now();
    assert!(host.note_limit(LOGIN, None, Some(now - 1)));
    assert!(host.note_limit(LOGIN, Some("one"), Some(now + 3600)));
    assert!(host.note_limit(LOGIN, Some("two"), Some(now + 3600)));
    host.lift_limit(LOGIN, Some("one"));
    assert_eq!(host.refused_at(LOGIN, Some("one"), now), None);
    assert_eq!(
        host.limited_until(LOGIN, Some("two"), now),
        Some(now + 3600)
    );

    // One that holds still may be any model's.
    assert!(host.note_limit(LOGIN, None, Some(now + 3600)));
    host.lift_limit(LOGIN, Some("one"));
    assert_eq!(
        host.limited_until(LOGIN, Some("one"), now),
        Some(now + 3600)
    );
}

#[test]
fn a_credit_refusal_holds_every_model_of_the_login_and_any_good_turn_lifts_it() {
    let dir = super::super::tests::scratch("seats-credit");
    let host = book(&dir, "host");
    let runner = book(&dir, "runner");
    let now = crate::usage_splice::unix_now();
    // An older lapsed refusal on the login is replaced by the newer credit refusal, even when the
    // new refusal came from a turn that named one specific model.
    assert!(host.note_limit(LOGIN, None, Some(now - 60)));
    let mut hit = coqui_acp_api::LimitHit::new(now).kind(coqui_acp_api::LimitKind::Credit);
    hit.text = Some(
        "Credit balance is too low · Add funds: https://console.example.com/settings/billing?org=7"
            .to_owned(),
    );
    assert!(runner.note_limit_hit(LOGIN, Some("haiku"), &hit));

    // Held for the login with no model named, and for any other model.
    assert!(host.limited_until(LOGIN, None, now).is_some());
    assert!(host.limited_until(LOGIN, Some("sonnet"), now).is_some());
    let refusal = host
        .last_refusal(LOGIN, Some("sonnet"), now)
        .expect("refusal recorded");
    assert!(refusal.is_credit(), "{refusal:?}");
    assert!(
        refusal
            .said
            .as_deref()
            .is_some_and(|s| s.contains("Credit balance is too low") && !s.contains("org=7")),
        "{refusal:?}"
    );

    // A turn that ends well on any model lifts the credit refusal immediately, even while it holds.
    host.lift_limit(LOGIN, Some("sonnet"));
    assert_eq!(host.limited_until(LOGIN, None, now), None);
    assert_eq!(host.last_refusal(LOGIN, None, now), None);
}

#[test]
fn roles_text_says_no_credit_left_and_keeps_service_words_short_when_lapsed() {
    use super::super::standing::{MemberRow, Reading, RoleRow, roles_text};
    let member = MemberRow {
        id: "key////".to_owned(),
        agent: "key".to_owned(),
        account: None,
        model: None,
        priority: 0,
        max_concurrent: None,
        login: "key".to_owned(),
        runs: Some(0),
        serving: false,
        why_not: None,
        refused_at: Some(1_798_866_000),
        refused_kind: Some("credit".to_owned()),
        refused_said: Some(
            "Credit balance is too low · Add funds: https://console.example.com/settings/billing"
                .to_owned(),
        ),
        usage: Reading::default(),
        models: None,
    };
    let lines = roles_text(&[RoleRow {
        name: "executor".to_owned(),
        strategy: "priority".to_owned(),
        serving: None,
        soonest: None,
        members: vec![member],
    }]);
    let text = lines.join("\n");
    assert!(text.contains("no credit left"), "{text}");
    assert!(text.contains("Credit balance is too low"), "{text}");
    assert!(
        lines.iter().all(|line| line.chars().count() <= 100),
        "{text}"
    );
}
