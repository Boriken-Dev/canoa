//! Words sent to a working run, one JSON string a line under the run's folder. The command that sends them writes the file and
//! returns; they stay there until the agent is given them. The pipe is still how a question is answered. The same words already
//! pending are not written again. A run whose work ends closes the file, so words that come later are never left in it unread.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;

/// The file under a run's folder.
const NAME: &str = "inbox";

/// The line that says the run takes no more words; no JSON string, so it is never one.
const CLOSED: &str = "closed";

/// What became of words written to the inbox.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Posted {
    Waits,
    /// The same words already waited: nothing was added.
    Already,
    /// The run's work has ended: nothing was added.
    Closed,
}

/// Appends `text` unless the same text is already pending or the run takes no more.
///
/// # Errors
///
/// The folder or the file could not be written.
pub(crate) fn post(dir: &Path, text: &str) -> io::Result<Posted> {
    let mut file = held(dir)?;
    let (pending, closed) = read(&mut file)?;
    if closed {
        return Ok(Posted::Closed);
    }
    if pending.iter().any(|line| line == text) {
        return Ok(Posted::Already);
    }
    file.seek(SeekFrom::End(0))?;
    writeln!(file, "{}", json_string(text)?)?;
    file.flush()?;
    Ok(Posted::Waits)
}

/// The pending lines, and the file emptied. A missing file is nothing pending.
///
/// # Errors
///
/// The file could not be read.
pub(crate) fn take(dir: &Path) -> io::Result<Vec<String>> {
    let mut file = match OpenOptions::new()
        .read(true)
        .write(true)
        .open(dir.join(NAME))
    {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    file.lock()?;
    let (pending, _) = read(&mut file)?;
    file.set_len(0)?;
    Ok(pending)
}

/// Gives each pending line to `give`, oldest first, and keeps the one it refuses and those after it. The file stays locked
/// meanwhile, so a line is always in it or with the one it was given to.
///
/// # Errors
///
/// The file could not be read or written, or `give` refused a line, in its words.
pub(crate) fn hand_over(
    dir: &Path,
    mut give: impl FnMut(&str) -> Result<(), String>,
) -> io::Result<()> {
    // Looked at every moment while a run works: nothing is made or locked when nothing was sent.
    if fs::metadata(dir.join(NAME)).map_or(0, |file| file.len()) == 0 {
        return Ok(());
    }
    give_each(&mut held(dir)?, &mut give)
}

/// As [`hand_over`], then `next` with the file still locked: when it has nothing, the run takes no more words.
///
/// # Errors
///
/// The file could not be read or written; `next` was not called.
pub(crate) fn hand_over_or_close<T>(
    dir: &Path,
    mut give: impl FnMut(&str) -> Result<(), String>,
    next: impl FnOnce() -> Option<T>,
) -> io::Result<Option<T>> {
    let mut file = held(dir)?;
    give_each(&mut file, &mut give)?;
    let next = next();
    if next.is_none() {
        write(&mut file, &[], true)?;
    }
    Ok(next)
}

/// Takes words again after [`hand_over_or_close`] closed the file.
///
/// # Errors
///
/// The file could not be read or written.
pub(crate) fn reopen(dir: &Path) -> io::Result<()> {
    let mut file = held(dir)?;
    let (pending, closed) = read(&mut file)?;
    if closed {
        write(&mut file, &pending, false)?;
    }
    Ok(())
}

/// The run's file, made when missing and locked until it is dropped: the sender and the runner take turns on a few lines, and
/// neither fails because the other holds it.
fn held(dir: &Path) -> io::Result<File> {
    fs::create_dir_all(dir)?;
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join(NAME))?;
    file.lock()?;
    Ok(file)
}

fn give_each(file: &mut File, give: &mut impl FnMut(&str) -> Result<(), String>) -> io::Result<()> {
    let (pending, closed) = read(file)?;
    for (index, line) in pending.iter().enumerate() {
        if let Err(why) = give(line) {
            write(file, &pending[index..], closed)?;
            return Err(io::Error::other(why));
        }
    }
    if pending.is_empty() {
        return Ok(());
    }
    write(file, &[], closed)
}

/// The pending lines, and whether the run takes no more.
fn read(file: &mut File) -> io::Result<(Vec<String>, bool)> {
    file.seek(SeekFrom::Start(0))?;
    let mut body = String::new();
    file.read_to_string(&mut body)?;
    let pending = body
        .lines()
        .filter_map(|line| serde_json::from_str::<String>(line.trim()).ok())
        .collect();
    Ok((pending, body.lines().any(|line| line.trim() == CLOSED)))
}

fn write(file: &mut File, pending: &[String], closed: bool) -> io::Result<()> {
    file.seek(SeekFrom::Start(0))?;
    file.set_len(0)?;
    for line in pending {
        writeln!(file, "{}", json_string(line)?)?;
    }
    if closed {
        writeln!(file, "{CLOSED}")?;
    }
    file.flush()
}

fn json_string(text: &str) -> io::Result<String> {
    serde_json::to_string(text).map_err(io::Error::other)
}

#[cfg(test)]
mod tests {
    use super::{Posted, hand_over, hand_over_or_close, post, reopen, take};
    use std::path::PathBuf;

    fn folder(name: &str) -> PathBuf {
        let dir = crate::test_isolation::temp_dir()
            .join(format!("canoa-inbox-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a folder");
        dir
    }

    #[test]
    fn the_same_words_stay_queued_once_and_a_second_take_is_empty() {
        let dir = folder("once");
        std::fs::write(dir.join("inbox"), "not json\n").expect("a stray line");
        assert_eq!(post(&dir, "hello").expect("posted"), Posted::Waits);
        assert_eq!(
            post(&dir, "hello").expect("the same words"),
            Posted::Already
        );
        assert_eq!(post(&dir, "again").expect("other words"), Posted::Waits);
        assert_eq!(take(&dir).expect("taken"), ["hello", "again"]);
        assert!(take(&dir).expect("empty").is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_line_that_is_refused_stays_with_those_after_it() {
        let dir = folder("refused");
        for words in ["one", "two", "three"] {
            post(&dir, words).expect("posted");
        }
        let refused = hand_over(&dir, |words| match words {
            "two" => Err("full".to_owned()),
            _ => Ok(()),
        });
        assert_eq!(refused.expect_err("refused").to_string(), "full");
        assert_eq!(take(&dir).expect("kept"), ["two", "three"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_closed_inbox_takes_no_words_until_it_is_opened_again() {
        let dir = folder("closed");
        post(&dir, "last").expect("posted");
        let given = core::cell::RefCell::new(Vec::new());
        let end = || {
            hand_over_or_close(
                &dir,
                |words| {
                    given.borrow_mut().push(words.to_owned());
                    Ok(())
                },
                || given.borrow_mut().pop(),
            )
            .expect("handed over")
        };
        // Words that came before the end are the next prompt, and the run goes on taking more.
        assert_eq!(end().as_deref(), Some("last"));
        assert_eq!(post(&dir, "more").expect("posted"), Posted::Waits);
        assert_eq!(end().as_deref(), Some("more"));
        assert_eq!(end(), None);
        assert_eq!(post(&dir, "late").expect("refused"), Posted::Closed);
        hand_over(&dir, |_| Ok(())).expect("nothing waits");
        assert_eq!(post(&dir, "late").expect("still refused"), Posted::Closed);
        reopen(&dir).expect("opened");
        assert_eq!(post(&dir, "late").expect("posted"), Posted::Waits);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
