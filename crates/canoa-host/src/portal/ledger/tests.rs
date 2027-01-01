//! The people of the portal: slots given once whoever asks and however many ask at once, and the import of the old file.

use super::{Ledger, LedgerError, Range};
use crate::portal::database;

fn folder(tag: &str) -> std::path::PathBuf {
    let dir = crate::test_isolation::temp_dir()
        .join(format!("canoa-ledger-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("made");
    dir
}

/// A ledger of its own connection to the database at `path`.
fn ledger(path: &std::path::Path, people: u32) -> Ledger {
    let (_, store) = database::open(path).expect("opened");
    Ledger::new(store, people)
}

#[test]
fn a_person_is_given_the_next_slot_once_and_keeps_it_across_a_restart() {
    let dir = folder("slots");
    let path = dir.join("portal.sqlite3");
    let ledger = ledger(&path, 10);
    let ana = ledger.person("uid:1001", "ana").expect("a slot");
    let person = ledger.person("uid:1002", "person").expect("a slot");
    assert_eq!((ana.slot, person.slot), (0, 1));
    assert_eq!(ledger.person("uid:1001", "ana").expect("same").slot, 0);
    drop(ledger);
    let again = self::ledger(&path, 10);
    assert_eq!(again.person("uid:1002", "person").expect("same").slot, 1);
    assert_eq!(again.person("uid:1003", "carol").expect("next").slot, 2);
    assert_eq!(again.named("person").expect("known").key, "uid:1002");
    assert!(again.named("nobody").is_none());
    assert!(again.holds("uid:1002", 1) && !again.holds("uid:1002", 2));
    std::fs::remove_dir_all(&dir).expect("cleaned");
}

#[test]
fn two_names_for_one_key_are_refused_and_one_name_for_two_keys_gets_a_new_slot() {
    let dir = folder("collide");
    let ledger = ledger(&dir.join("portal.sqlite3"), 10);
    ledger.person("uid:7", "ana").expect("a slot");
    let refused = ledger.person("uid:7", "anita").expect_err("a second name");
    assert!(
        matches!(&refused, LedgerError::Renamed { held, asked, .. } if held == "ana" && asked == "anita"),
        "{refused}"
    );
    assert!(refused.to_string().contains("ana") && refused.to_string().contains("anita"));
    // A refusal gives no slot.
    assert_eq!(ledger.person("uid:9", "other").expect("next").slot, 1);
    // The name recreated under another id is another person: a slot of their own, the old one untouched.
    let again = ledger.person("uid:8", "ana").expect("a new slot");
    assert_eq!(again.slot, 2);
    assert_eq!(ledger.person("uid:7", "ana").expect("kept").slot, 0);
    assert_eq!(ledger.named("ana").expect("the latest").slot, 2);
    std::fs::remove_dir_all(&dir).expect("cleaned");
}

#[test]
fn a_released_slot_is_never_given_again() {
    let dir = folder("released");
    let path = dir.join("portal.sqlite3");
    let ledger = ledger(&path, 5);
    ledger.person("name:a", "a").expect("0");
    ledger.person("name:b", "b").expect("1");
    assert!(ledger.release("name:b").expect("released"));
    assert!(!ledger.release("name:b").expect("already gone"));
    assert_eq!(ledger.person("name:c", "c").expect("next").slot, 2);
    // The released person asks again and is a new person.
    assert_eq!(ledger.person("name:b", "b").expect("new").slot, 3);
    // Nor does a restart hand the number out.
    drop(ledger);
    let again = self::ledger(&path, 5);
    assert!(again.release("name:c").expect("released"));
    assert_eq!(again.person("name:d", "d").expect("next").slot, 4);
    let held: Vec<_> = again
        .list()
        .expect("read")
        .into_iter()
        .map(|entry| (entry.key, entry.slot))
        .collect();
    assert_eq!(
        held,
        [
            ("name:a".to_owned(), 0),
            ("name:b".to_owned(), 3),
            ("name:d".to_owned(), 4)
        ]
    );
    std::fs::remove_dir_all(&dir).expect("cleaned");
}

#[test]
fn a_full_range_refuses_and_gives_nothing() {
    let dir = folder("full");
    let path = dir.join("portal.sqlite3");
    let ledger = ledger(&path, 2);
    ledger.person("name:a", "a").expect("0");
    ledger.person("name:b", "b").expect("1");
    for _ in 0..3 {
        let full = ledger.person("name:c", "c").expect_err("no room");
        assert!(matches!(full, LedgerError::Full { people: 2 }), "{full}");
    }
    // The refusals did not move the counter: a roomier range gives the next slot, not one past the refusals.
    drop(ledger);
    let roomy = self::ledger(&path, 5);
    assert_eq!(roomy.list().expect("read").len(), 2);
    assert_eq!(roomy.person("name:c", "c").expect("next").slot, 2);
    std::fs::remove_dir_all(&dir).expect("cleaned");
}

#[test]
fn two_portals_give_two_people_two_slots() {
    let dir = folder("two");
    let path = dir.join("portal.sqlite3");
    // Two stores on one file: two connections, as two portal processes have.
    let (first, second) = (ledger(&path, 100), ledger(&path, 100));
    let (a, b) = std::thread::scope(|scope| {
        let give = |ledger: &Ledger, tag: &'static str| {
            (0..20)
                .map(|n| {
                    ledger
                        .person(&format!("name:{tag}{n}"), &format!("{tag}{n}"))
                        .expect("a slot")
                        .slot
                })
                .collect::<Vec<_>>()
        };
        let (first, second) = (&first, &second);
        let a = scope.spawn(move || give(first, "a"));
        let b = scope.spawn(move || give(second, "b"));
        (a.join().expect("joined"), b.join().expect("joined"))
    });
    let mut all: Vec<u32> = a.into_iter().chain(b).collect();
    all.sort_unstable();
    assert_eq!(all, (0..40).collect::<Vec<u32>>());
    // The same person asking from both gets one slot.
    let (x, y) = (
        first.person("uid:5", "ana").expect("a slot"),
        second.person("uid:5", "ana").expect("a slot"),
    );
    assert_eq!(x.slot, y.slot);
    std::fs::remove_dir_all(&dir).expect("cleaned");
}

/// The child of the test below: a process of its own that gives slots to the people its environment names, and says them.
#[test]
fn a_process_that_gives_slots() {
    let Ok(path) = std::env::var("CANOA_LEDGER_CHILD") else {
        return;
    };
    let tag = std::env::var("CANOA_LEDGER_TAG").expect("a tag");
    let ledger = ledger(std::path::Path::new(&path), 100);
    let slots: Vec<String> = (0..15)
        .map(|n| {
            ledger
                .person(&format!("name:{tag}{n}"), &format!("{tag}{n}"))
                .expect("a slot")
                .slot
                .to_string()
        })
        .collect();
    println!("SLOTS {}", slots.join(" "));
}

#[test]
fn processes_at_once_never_give_one_slot_to_two_people() {
    let dir = folder("processes");
    let path = dir.join("portal.sqlite3");
    // The database exists, with its tables, before the children race to use it.
    drop(ledger(&path, 100));
    let exe = std::env::current_exe().expect("this test's program");
    let children: Vec<_> = ["a", "b", "c"]
        .into_iter()
        .map(|tag| {
            std::process::Command::new(&exe)
                .args([
                    "--exact",
                    "portal::ledger::tests::a_process_that_gives_slots",
                    "--nocapture",
                ])
                .env("CANOA_LEDGER_CHILD", &path)
                .env("CANOA_LEDGER_TAG", tag)
                .stdout(std::process::Stdio::piped())
                .spawn()
                .expect("started")
        })
        .collect();
    let mut all: Vec<u32> = Vec::new();
    for child in children {
        let output = child.wait_with_output().expect("finished");
        assert!(output.status.success(), "{output:?}");
        let text = String::from_utf8_lossy(&output.stdout);
        let line = text
            .lines()
            .find_map(|line| line.strip_prefix("SLOTS "))
            .unwrap_or_else(|| panic!("no slots said: {text}"));
        all.extend(
            line.split(' ')
                .map(|slot| slot.parse::<u32>().expect("a slot")),
        );
    }
    all.sort_unstable();
    assert_eq!(all, (0..45).collect::<Vec<u32>>());
    std::fs::remove_dir_all(&dir).expect("cleaned");
}

#[test]
fn the_old_file_comes_in_whole_with_a_counter_past_every_slot() {
    let dir = folder("import");
    let path = dir.join("portal.sqlite3");
    let ledger = ledger(&path, 100);
    assert!(ledger.is_empty().expect("read"));
    let text = "{\"key\":\"uid:1001\",\"name\":\"ana\",\"slot\":0}\n\n{\"key\":\"uid:1002\",\"name\":\"person\",\"slot\":4}\n{\"next\":9}\n";
    assert_eq!(ledger.import(text).expect("imported"), 2);
    let held: Vec<_> = ledger
        .list()
        .expect("read")
        .into_iter()
        .map(|entry| (entry.key, entry.name, entry.slot))
        .collect();
    assert_eq!(
        held,
        [
            ("uid:1001".to_owned(), "ana".to_owned(), 0),
            ("uid:1002".to_owned(), "person".to_owned(), 4)
        ]
    );
    // The file's own counter wins over the highest slot, and the highest over a counter that is lower.
    assert_eq!(ledger.person("uid:1003", "carol").expect("next").slot, 9);
    std::fs::remove_dir_all(&dir).expect("cleaned");
    let other = folder("import-highest");
    let ledger = self::ledger(&other.join("portal.sqlite3"), 100);
    ledger
        .import("{\"key\":\"uid:1\",\"name\":\"ana\",\"slot\":6}\n{\"next\":2}\n")
        .expect("imported");
    assert_eq!(ledger.person("uid:2", "person").expect("next").slot, 7);
    std::fs::remove_dir_all(&other).expect("cleaned");
}

#[test]
fn an_import_that_is_refused_changes_nothing() {
    let dir = folder("refused");
    let path = dir.join("portal.sqlite3");
    let ledger = ledger(&path, 100);
    for (text, expect) in [
        (
            "{\"key\":\"uid:1\",\"name\":\"ana\",\"slot\":0}\nnot json\n",
            "line 2",
        ),
        ("{\"key\":\"uid:1\",\"name\":\"ana\"}\n", "line 1"),
        ("{\"next\":\"many\"}\n", "line 1"),
        (
            "{\"key\":\"uid:1\",\"name\":\"ana\",\"slot\":-1}\n",
            "line 1",
        ),
        (
            "{\"key\":\"uid:1\",\"name\":\"ana\",\"slot\":0}\n{\"key\":\"uid:1\",\"name\":\"ana\",\"slot\":1}\n",
            "uid:1",
        ),
        (
            "{\"key\":\"uid:1\",\"name\":\"ana\",\"slot\":3}\n{\"key\":\"uid:2\",\"name\":\"person\",\"slot\":3}\n",
            "slot 3",
        ),
    ] {
        let error = ledger.import(text).expect_err(text);
        assert!(error.to_string().contains(expect), "{text}: {error}");
        assert!(ledger.is_empty().expect("read"), "{text}");
    }
    // A table that holds people is not imported into, and stays as it was.
    ledger.person("uid:9", "ana").expect("a slot");
    let error = ledger
        .import("{\"key\":\"uid:1\",\"name\":\"person\",\"slot\":0}\n")
        .expect_err("not empty");
    assert!(
        matches!(error, LedgerError::NotEmpty { people: 1 }),
        "{error}"
    );
    assert_eq!(ledger.list().expect("read").len(), 1);
    std::fs::remove_dir_all(&dir).expect("cleaned");
}

#[test]
fn a_range_says_where_each_slice_is_and_what_of_the_machines_ids_it_overlaps() {
    let range = Range {
        base: 2_200_000_000,
        size: 65_536,
        people: 10_000,
    };
    assert_eq!(range.start(0), 2_200_000_000);
    assert_eq!(range.start(2), 2_200_131_072);
    assert_eq!(range.end(), 2_200_000_000 + 655_360_000);
    assert!(range.problem().is_none());
    for bad in [
        Range { size: 0, ..range },
        Range { people: 0, ..range },
        Range {
            base: 4_294_000_000,
            ..range
        },
    ] {
        assert!(bad.problem().is_some(), "{bad:?}");
    }
    let passwd = "root:x:0:0::/root:/bin/sh\nsvc:x:2200000100:2200000100::/:/bin/false\nfar:x:2900000000:1::/:/bin/false\n";
    let subuid = "gtbuild:165536:65536\ncanoa:2199990000:100000\nlow:100000:65536\n";
    let subgid = "other:2900000000:65536\n";
    let found = range.overlaps(passwd, subuid, subgid);
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found[0].contains("svc") && found[0].contains("2200000100"));
    assert!(found[1].contains("/etc/subuid") && found[1].contains("canoa"));
    assert!(range.overlaps("", "", "").is_empty());
}
