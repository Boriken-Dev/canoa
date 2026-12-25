//! What the host's home remembers of its last run (the `last_run` row of its state database: `version`, `started_at`, `ended`), so
//! the next start can say whether the host restarted or was updated. A home with no row is a first run and fires nothing, and so
//! is one whose database cannot be read: the start is then told as a first one, which is all a person can notice.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "the clock is std's"
)]

use alloc::sync::Arc;

use crate::host_db::{HostDb, LastRun, only};

/// How this start compares with the last run in the same home.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Start {
    /// No earlier run is recorded.
    First,
    /// The last run had the same version.
    Restarted,
    /// The last run had another version.
    Updated,
}

fn seconds() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| i64::try_from(since.as_secs()).unwrap_or(i64::MAX))
}

/// Writes the row that says a run of `version` began at `started` and `ended` or not, and answers the version the row held.
fn write(db: &HostDb, run: &LastRun) -> Result<Option<String>, coqui_db::Error> {
    db.store().write(|tx| {
        let last = tx
            .get(&db.tables().last_run, &only())?
            .map(|stored| stored.row.version);
        tx.put_at(&db.tables().last_run, &only(), run)?;
        Ok(last)
    })
}

/// The run this host is: recorded as ended in order when it is dropped.
#[derive(Debug)]
pub(crate) struct Record {
    db: Arc<HostDb>,
    version: String,
    started: i64,
}

impl Record {
    /// Records the start of a run in `db`, and says how it compares with the last one.
    pub(crate) fn begin(db: &Arc<HostDb>, version: &str) -> (Self, Start) {
        let started = seconds();
        let run = LastRun {
            version: version.to_owned(),
            started_at: started,
            ended: false,
        };
        let start = match write(db, &run) {
            Ok(None) => Start::First,
            Ok(Some(last)) if last == version => Start::Restarted,
            Ok(Some(_)) => Start::Updated,
            Err(error) => {
                tracing::warn!("the run record could not be written: {error}");
                Start::First
            }
        };
        (
            Self {
                db: Arc::clone(db),
                version: version.to_owned(),
                started,
            },
            start,
        )
    }
}

impl Drop for Record {
    fn drop(&mut self) {
        let run = LastRun {
            version: self.version.clone(),
            started_at: self.started,
            ended: true,
        };
        if let Err(error) = write(&self.db, &run) {
            tracing::warn!("the run record could not be written: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_first_start_a_restart_and_an_update_are_told_apart() {
        let db = HostDb::open(None).expect("a database");
        assert_eq!(Record::begin(&db, "1.0.0").1, Start::First);
        assert_eq!(Record::begin(&db, "1.0.0").1, Start::Restarted);
        let (record, _) = Record::begin(&db, "1.0.0");
        drop(record);
        assert_eq!(Record::begin(&db, "1.0.0").1, Start::Restarted);
        assert_eq!(Record::begin(&db, "1.1.0").1, Start::Updated);
    }

    #[test]
    fn the_last_run_is_marked_ended_when_the_record_is_dropped() {
        let db = HostDb::open(None).expect("a database");
        let (record, _) = Record::begin(&db, "1.0.0");
        let read = || {
            db.store()
                .read(|tx| Ok::<_, coqui_db::Error>(tx.get(&db.tables().last_run, &only())?))
                .expect("read")
                .expect("a row")
                .row
        };
        assert!(!read().ended);
        drop(record);
        let after = read();
        assert!(after.ended);
        assert_eq!(after.version, "1.0.0");
    }
}
