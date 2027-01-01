//! Words sent to a working run, one JSON string a line under the run's folder. The command that sends them writes the file and
//! returns; the runner queues them. The pipe is still how a question is answered. The same words already pending are not written
//! again.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;

/// The file under a run's folder.
const NAME: &str = "inbox";

/// Appends `text` unless the same text is already pending.
///
/// True when it was already there and nothing was appended.
///
/// # Errors
///
/// The folder or the file could not be written.
pub(crate) fn post(dir: &Path, text: &str) -> io::Result<bool> {
    fs::create_dir_all(dir)?;
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join(NAME))?;
    hold(&file)?;
    let pending = read_pending(&mut file)?;
    if pending.iter().any(|line| line == text) {
        return Ok(true);
    }
    file.seek(SeekFrom::End(0))?;
    writeln!(file, "{}", json_string(text)?)?;
    file.flush()?;
    Ok(false)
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
    hold(&file)?;
    let pending = read_pending(&mut file)?;
    file.set_len(0)?;
    Ok(pending)
}

/// Puts `text` back at the front, unless the same text is already pending.
///
/// # Errors
///
/// The file could not be written.
pub(crate) fn restore(dir: &Path, text: &str) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join(NAME))?;
    hold(&file)?;
    let mut pending = read_pending(&mut file)?;
    if pending.iter().any(|line| line == text) {
        return Ok(());
    }
    pending.insert(0, text.to_owned());
    file.seek(SeekFrom::Start(0))?;
    file.set_len(0)?;
    for line in &pending {
        writeln!(file, "{}", json_string(line)?)?;
    }
    file.flush()?;
    Ok(())
}

fn hold(file: &File) -> io::Result<()> {
    // A blocking lock: the sender and the runner take turns on a few lines, and neither should fail because the other holds it.
    file.lock()
}

fn read_pending(file: &mut File) -> io::Result<Vec<String>> {
    file.seek(SeekFrom::Start(0))?;
    let mut body = String::new();
    file.read_to_string(&mut body)?;
    Ok(body
        .lines()
        .filter_map(|line| serde_json::from_str::<String>(line.trim()).ok())
        .collect())
}

fn json_string(text: &str) -> io::Result<String> {
    serde_json::to_string(text).map_err(io::Error::other)
}

#[cfg(test)]
mod tests {
    use super::{post, restore, take};

    #[test]
    fn the_same_words_stay_queued_once_and_a_second_take_is_empty() {
        let dir = std::env::temp_dir().join(format!("canoa-inbox-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a folder");
        std::fs::write(dir.join("inbox"), "not json\n").expect("a stray line");
        assert!(!post(&dir, "hello").expect("posted"));
        assert!(post(&dir, "hello").expect("the same words"));
        assert!(!post(&dir, "again").expect("other words"));
        assert_eq!(take(&dir).expect("taken"), ["hello", "again"]);
        assert!(take(&dir).expect("empty").is_empty());
        restore(&dir, "first").expect("put back");
        restore(&dir, "first").expect("already back");
        assert_eq!(take(&dir).expect("restored"), ["first"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
