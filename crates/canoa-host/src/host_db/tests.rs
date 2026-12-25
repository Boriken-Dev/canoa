use super::*;

/// A new empty folder of this test's own, removed when it is dropped.
struct Home(std::path::PathBuf);

impl Home {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("canoa-host-db-{tag}-{}", std::process::id()));
        drop(std::fs::remove_dir_all(&dir));
        std::fs::create_dir_all(&dir).expect("a folder");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        drop(std::fs::remove_dir_all(&self.0));
    }
}

fn run(version: &str) -> LastRun {
    LastRun {
        version: version.to_owned(),
        started_at: 7,
        ended: false,
    }
}

fn put(db: &HostDb, row: &LastRun) {
    db.store()
        .write(|tx| {
            tx.put_at(&db.tables().last_run, &only(), row)?;
            Ok::<_, coqui_db::Error>(())
        })
        .expect("written");
}

fn get(db: &HostDb) -> Option<LastRun> {
    db.store()
        .read(|tx| tx.get(&db.tables().last_run, &only()))
        .expect("read")
        .map(|stored| stored.row)
}

#[test]
fn a_database_in_memory_is_the_callers_alone() {
    let first = HostDb::open(None).expect("a database");
    let second = HostDb::open(None).expect("a database");
    put(&first, &run("1"));
    assert_eq!(get(&first), Some(run("1")));
    assert_eq!(get(&second), None);
}

#[test]
fn what_one_handle_wrote_another_on_the_same_file_reads() {
    let home = Home::new("two");
    let first = HostDb::open(Some(home.path())).expect("opened");
    let second = HostDb::open(Some(home.path())).expect("opened beside it");
    assert_eq!(get(&second), None);
    put(&first, &run("1"));
    assert_eq!(get(&second), Some(run("1")));
    put(&second, &run("2"));
    assert_eq!(get(&first), Some(run("2")));
}

#[test]
fn two_handles_that_change_one_row_at_once_lose_nothing() {
    let home = Home::new("race");
    let first = HostDb::open(Some(home.path())).expect("opened");
    let second = HostDb::open(Some(home.path())).expect("opened beside it");
    let counting = |db: Arc<HostDb>| {
        std::thread::spawn(move || {
            for _ in 0..40 {
                db.store()
                    .write(|tx| {
                        let at = tx
                            .get(&db.tables().last_run, &only())?
                            .map_or(0, |stored| stored.row.started_at);
                        let mut row = run("1");
                        row.started_at = at + 1;
                        tx.put_at(&db.tables().last_run, &only(), &row)?;
                        Ok::<_, coqui_db::Error>(())
                    })
                    .expect("written");
            }
        })
    };
    let (a, b) = (counting(Arc::clone(&first)), counting(Arc::clone(&second)));
    a.join().expect("first");
    b.join().expect("second");
    assert_eq!(get(&first).map(|row| row.started_at), Some(80));
}

#[test]
fn a_copy_of_the_files_made_while_the_database_is_held_opens() {
    let home = Home::new("copy");
    let held = HostDb::open(Some(home.path())).expect("opened");
    put(&held, &run("1"));
    let copy = Home::new("copy-of");
    for name in [FILE, "state.sqlite3-wal"] {
        let from = home.path().join(name);
        if from.exists() {
            std::fs::copy(&from, copy.path().join(name)).expect("copied while held");
        }
    }
    let opened = HostDb::open(Some(copy.path())).expect("the copy opens");
    assert_eq!(get(&opened), Some(run("1")));
    // The one still held goes on.
    put(&held, &run("2"));
    assert_eq!(get(&held), Some(run("2")));
}

#[test]
fn a_home_that_is_not_a_folder_is_a_sentence_and_the_host_goes_on_in_memory() {
    let home = Home::new("file");
    let not_a_folder = home.path().join("home");
    std::fs::write(&not_a_folder, b"a file").expect("a file");
    assert!(matches!(
        HostDb::open(Some(&not_a_folder)),
        Err(Error::File(_))
    ));
    let kept = HostDb::kept(Some(&not_a_folder));
    put(&kept, &run("1"));
    assert_eq!(get(&kept), Some(run("1")));
    assert_eq!(std::fs::read(&not_a_folder).expect("untouched"), b"a file");
}

#[test]
fn a_damaged_file_is_refused_left_as_it_was_and_the_host_goes_on_in_memory() {
    let home = Home::new("damaged");
    let file = home.path().join(FILE);
    let garbage =
        b"this is not a database, and it is long enough to have a header of its own: 0123456789";
    std::fs::write(&file, garbage).expect("garbage");
    let Err(error) = HostDb::open(Some(home.path())) else {
        panic!("a damaged file opened");
    };
    assert!(matches!(error, Error::Db(_)), "{error}");
    let kept = HostDb::kept(Some(home.path()));
    put(&kept, &run("1"));
    assert_eq!(get(&kept), Some(run("1")));
    assert_eq!(std::fs::read(&file).expect("untouched"), garbage);
}

#[test]
fn a_file_a_newer_build_made_is_refused_left_as_it_was_and_the_host_goes_on_in_memory() {
    let home = Home::new("newer");
    let file = home.path().join(FILE);
    let tables = Tables::new();
    let newer = RecordSchema::builder(SCHEMA, VERSION + 1)
        .table(&tables.last_run)
        .build()
        .expect("a schema");
    drop(
        Store::open(Location::file(&file), &newer, coqui_db::Settings::default())
            .expect("a newer file"),
    );
    let before = std::fs::read(&file).expect("read");
    let Err(Error::Db(error)) = HostDb::open(Some(home.path())) else {
        panic!("a newer file opened");
    };
    assert_eq!(error.kind(), coqui_db::ErrorKind::SchemaNewer, "{error}");
    let kept = HostDb::kept(Some(home.path()));
    put(&kept, &run("1"));
    assert_eq!(get(&kept), Some(run("1")));
    assert_eq!(std::fs::read(&file).expect("untouched"), before);
}

#[cfg(unix)]
#[test]
fn the_host_state_database_is_private() {
    use std::os::unix::fs::PermissionsExt as _;
    let home = Home::new("mode");
    // A file made earlier with wider rights is narrowed.
    std::fs::write(home.path().join(FILE), b"").expect("a file");
    std::fs::set_permissions(
        home.path().join(FILE),
        std::fs::Permissions::from_mode(0o644),
    )
    .expect("mode");
    let db = HostDb::open(Some(home.path())).expect("opened");
    put(&db, &run("1"));
    let mut seen = 0;
    for name in [FILE, "state.sqlite3-wal", "state.sqlite3-shm"] {
        let path = home.path().join(name);
        if path.exists() {
            seen += 1;
            let mode = std::fs::metadata(&path)
                .expect("metadata")
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600, "{name}");
        }
    }
    assert!(seen >= 1);
}
