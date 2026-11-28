//! Where a library looks up a program by name: the `search_path` setting the host fills in for a provider that declares one.
//!
//! The host's search path is the person's own `PATH` followed by the folders of the programs the Store installed, so a library
//! finds a program the Store holds without the host changing the environment of the process it runs in.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// The setting a provider declares (an optional string holding a `PATH`) to be given the host's search path.
pub const SETTING: &str = "search_path";

/// The folders a program's own installer leaves it in, for each platform it runs on. A folder is `~` (the home directory) or
/// `%NAME%` (an environment variable) followed by a relative path, written only in the list of the platform where it exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InstallDirs {
    /// Folders on Windows.
    pub windows: &'static [&'static str],
    /// Folders on Linux and the other Unix systems.
    pub linux: &'static [&'static str],
    /// Folders on macOS.
    pub macos: &'static [&'static str],
}

impl InstallDirs {
    /// No folder on any platform.
    pub const NONE: Self = Self::same(&[]);

    /// The same folders on every platform.
    #[must_use]
    pub const fn same(dirs: &'static [&'static str]) -> Self {
        Self {
            windows: dirs,
            linux: dirs,
            macos: dirs,
        }
    }

    /// The folders for the platform named `os` as [`std::env::consts::OS`] spells it; any name but `windows` and `macos` is Unix.
    #[must_use]
    pub const fn for_os(&self, os: &str) -> &'static [&'static str] {
        match os.as_bytes() {
            b"windows" => self.windows,
            b"macos" => self.macos,
            _ => self.linux,
        }
    }

    /// The folders for the platform this process runs on.
    #[must_use]
    pub const fn here(&self) -> &'static [&'static str] {
        self.for_os(std::env::consts::OS)
    }
}

/// The first runnable file called `name` in an absolute folder of `search_path`. On Windows a name with none of `pathext`'s
/// extensions takes each of them in turn (the usual four when `pathext` is empty).
#[must_use]
pub fn find_in(search_path: &OsStr, pathext: &str, name: &str) -> Option<PathBuf> {
    let suffixes: Vec<String> = if cfg!(windows) {
        let listed: Vec<String> = pathext
            .split(';')
            .filter(|ext| ext.starts_with('.') && ext.len() > 1)
            .map(str::to_ascii_lowercase)
            .collect();
        let listed = if listed.is_empty() {
            vec![".com".into(), ".exe".into(), ".bat".into(), ".cmd".into()]
        } else {
            listed
        };
        if listed
            .iter()
            .any(|ext| name.to_ascii_lowercase().ends_with(ext))
        {
            vec![String::new()]
        } else {
            listed
        }
    } else {
        vec![String::new()]
    };
    std::env::split_paths(search_path)
        .filter(|directory| directory.is_absolute())
        .flat_map(|directory| {
            suffixes
                .iter()
                .map(move |suffix| directory.join(format!("{name}{suffix}")))
        })
        .find(|candidate| runnable(candidate))
}

fn runnable(file: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(file) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

#[cfg(test)]
mod install_dirs_tests {
    use super::InstallDirs;

    const DIRS: InstallDirs = InstallDirs {
        windows: &["%LOCALAPPDATA%/x"],
        linux: &["~/.local/bin"],
        macos: &["~/Applications/x"],
    };

    #[test]
    fn each_platform_gets_its_own_list() {
        assert_eq!(DIRS.for_os("windows"), ["%LOCALAPPDATA%/x"]);
        assert_eq!(DIRS.for_os("linux"), ["~/.local/bin"]);
        assert_eq!(DIRS.for_os("macos"), ["~/Applications/x"]);
        assert_eq!(DIRS.for_os("freebsd"), DIRS.linux);
        assert_eq!(DIRS.here(), DIRS.for_os(std::env::consts::OS));
        assert!(InstallDirs::NONE.here().is_empty());
        assert_eq!(InstallDirs::same(&["a"]).for_os("macos"), ["a"]);
    }
}
