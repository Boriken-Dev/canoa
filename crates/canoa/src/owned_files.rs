//! Folders and files that only their owner reads and writes, for what the host and its extensions keep under a person's home.
//! The modes are Unix's; elsewhere the home folder's own permissions protect what is in it, and these only make what is missing.

use std::fs;
use std::io;
use std::path::Path;

/// The files SQLite keeps beside a database, by what it adds to its name.
const BESIDE: [&str; 3] = ["-wal", "-shm", "-journal"];

/// Gives `path` the permissions `mode` on Unix when something is there, whoever made it. Elsewhere it does nothing.
///
/// # Errors
///
/// The system's refusal to change the permissions.
pub fn restrict(path: &Path, mode: u32) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        if path.exists() {
            fs::set_permissions(path, fs::Permissions::from_mode(mode))?;
        }
    }
    let _ = (path, mode);
    Ok(())
}

/// Creates `dir`, with its parents, readable by this user alone where the system has such a thing; a folder that is there is left
/// as it is.
///
/// # Errors
///
/// The folder cannot be made.
pub fn private_dir(dir: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)
    }
    #[cfg(not(unix))]
    {
        fs::create_dir_all(dir)
    }
}

/// Like [`private_dir`], and takes every right but this user's from a folder that is there already.
///
/// # Errors
///
/// The folder cannot be made, or its permissions cannot be changed.
pub fn owned_dir(dir: &Path) -> io::Result<()> {
    private_dir(dir)?;
    restrict(dir, 0o700)
}

/// Creates `path` as an empty file only this user can read and write when nothing is there, and takes every right but this
/// user's from the file that is.
///
/// # Errors
///
/// The file cannot be opened for writing or made, or its permissions cannot be changed.
pub fn owned_file(path: &Path) -> io::Result<()> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    drop(options.open(path)?);
    restrict(path, 0o600)
}

/// Takes every right but this user's from a SQLite database that is there and from the files SQLite keeps beside it. coqui-db
/// makes a missing database this user's alone, and SQLite gives the files it makes later the database's own permissions, so
/// this is called before the database is opened.
///
/// # Errors
///
/// The system's refusal to change the permissions.
pub fn owned_database(path: &Path) -> io::Result<()> {
    restrict(path, 0o600)?;
    for suffix in BESIDE {
        let mut name = path.as_os_str().to_owned();
        name.push(suffix);
        match restrict(Path::new(&name), 0o600) {
            // Another connection that closes takes its side files away between the look and the change.
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            done => done?,
        }
    }
    Ok(())
}
