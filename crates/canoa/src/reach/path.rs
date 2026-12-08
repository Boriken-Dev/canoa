//! [`ReachPath`]: a path in one of the host's places, with the calls a path has, so a Rust provider reads and writes files through
//! its lent [`HostReach`] as it would through `std::path::Path`, in a place that may be another computer.

use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

use coqui_acp_api::guatiao::library::{Object, ProviderError};

use super::{HERE, HostReach, Listing, WriteModel};
use crate::environment::File;
use crate::environment::model::{DirEntryModel, FileStat, OpenModel};

/// How many entries one page of a listing asks for.
const PAGE: u32 = 256;

/// A path in a place, bound to the reach a call was lent. Nothing is read until a method asks, so a value is cheap to make and to
/// pass on; it lives no longer than the call's reach. The place is `""` (the scope's default), [`HERE`], or an environment's name.
///
/// The path is written in the syntax of its place: a name with a `\` or a drive letter is joined with `\`, any other with `/`.
///
/// ```
/// use canoa::reach::{NoReach, ReachPath};
///
/// let reach = NoReach;
/// let notes = ReachPath::here(&reach, "/home/me").join("notes").join("today.txt");
/// assert_eq!(notes.as_str(), "/home/me/notes/today.txt");
/// assert_eq!(notes.file_name(), Some("today.txt"));
/// ```
#[derive(Clone)]
pub struct ReachPath<'a> {
    reach: &'a dyn HostReach,
    place: String,
    path: String,
}

impl fmt::Debug for ReachPath<'_> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.debug_struct("ReachPath")
            .field("place", &self.place)
            .field("path", &self.path)
            .finish()
    }
}

impl fmt::Display for ReachPath<'_> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.place.is_empty() {
            out.write_str(&self.path)
        } else {
            write!(out, "{}:{}", self.place, self.path)
        }
    }
}

impl PartialEq for ReachPath<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.place == other.place && self.path == other.path
    }
}

fn windows_like(path: &str) -> bool {
    path.contains('\\')
        || (path.len() >= 2
            && path.as_bytes()[1] == b':'
            && path.as_bytes()[0].is_ascii_alphabetic())
}

fn is_separator(c: char) -> bool {
    c == '/' || c == '\\'
}

/// Whether `part` names a place of its own, so joining it to a base replaces the base.
fn absolute(part: &str) -> bool {
    part.starts_with(is_separator) || (windows_like(part) && part.as_bytes().get(1) == Some(&b':'))
}

/// The length of the root of `path` (`/`, `\`, `C:\`, `C:`), 0 for a relative one.
fn root_len(path: &str) -> usize {
    let bytes = path.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic() {
        return if bytes.get(2).is_some_and(|b| *b == b'/' || *b == b'\\') {
            3
        } else {
            2
        };
    }
    usize::from(path.starts_with(is_separator))
}

impl<'a> ReachPath<'a> {
    /// `path` in `place` of `reach`.
    #[must_use]
    pub fn new(
        reach: &'a dyn HostReach,
        place: impl Into<String>,
        path: impl Into<String>,
    ) -> Self {
        Self {
            reach,
            place: place.into(),
            path: path.into(),
        }
    }

    /// `path` on the computer the host runs on.
    #[must_use]
    pub fn here(reach: &'a dyn HostReach, path: impl Into<String>) -> Self {
        Self::new(reach, HERE, path)
    }

    /// `path` in the place the call's scope names (the environment a session runs in, or this computer).
    #[must_use]
    pub fn in_scope(reach: &'a dyn HostReach, path: impl Into<String>) -> Self {
        Self::new(reach, "", path)
    }

    /// The place: `""`, `here`, or an environment's name.
    #[must_use]
    pub fn place(&self) -> &str {
        &self.place
    }

    /// The path, as the place writes it.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.path
    }

    /// This path with `part` after it; an absolute `part` replaces it.
    #[must_use]
    pub fn join(&self, part: &str) -> Self {
        let path = if absolute(part) || self.path.is_empty() {
            part.to_string()
        } else {
            let separator = if windows_like(&self.path) || windows_like(part) {
                '\\'
            } else {
                '/'
            };
            let base = self.path.trim_end_matches(is_separator);
            let root = root_len(&self.path);
            if base.len() <= root {
                // The base is a root alone (`/`, `C:\`, `C:`): it keeps its own separator.
                alloc::format!("{}{part}", &self.path[..root.max(1)])
            } else {
                alloc::format!("{base}{separator}{part}")
            }
        };
        Self::new(self.reach, self.place.clone(), path)
    }

    /// The folder this path is in; none for a root or a name with no folder.
    #[must_use]
    pub fn parent(&self) -> Option<Self> {
        let root = root_len(&self.path);
        let trimmed = self.path.trim_end_matches(is_separator);
        if trimmed.len() <= root {
            return None;
        }
        let cut = trimmed.rfind(is_separator)?;
        let parent = if cut < root {
            &self.path[..root]
        } else {
            &self.path[..cut]
        };
        if parent.is_empty() {
            return None;
        }
        Some(Self::new(self.reach, self.place.clone(), parent))
    }

    /// The last name of the path.
    #[must_use]
    pub fn file_name(&self) -> Option<&str> {
        let trimmed = self.path.trim_end_matches(is_separator);
        if trimmed.len() <= root_len(&self.path) {
            return None;
        }
        Some(trimmed.rsplit(is_separator).next().unwrap_or(trimmed))
    }

    /// What the path is, following a link.
    ///
    /// # Errors
    ///
    /// The environment's word (`not_found`, `denied`, ...), or `unsupported` for a place with no files.
    pub fn stat(&self) -> Result<FileStat, ProviderError> {
        self.reach.stat(&self.place, &self.path, true)
    }

    /// What the path is, a link itself and not what it names.
    ///
    /// # Errors
    ///
    /// As [`stat`](Self::stat).
    pub fn lstat(&self) -> Result<FileStat, ProviderError> {
        self.reach.stat(&self.place, &self.path, false)
    }

    /// Whether something is there. Any failure of the call but `not_found` is the failure, not `false`.
    ///
    /// # Errors
    ///
    /// A failure other than `not_found`.
    pub fn exists(&self) -> Result<bool, ProviderError> {
        match self.stat() {
            Ok(_) => Ok(true),
            Err(why)
                if why
                    .message()
                    .starts_with(crate::environment::files::word::NOT_FOUND) =>
            {
                Ok(false)
            }
            Err(why) => Err(why),
        }
    }

    /// Whether a regular file is there.
    ///
    /// # Errors
    ///
    /// As [`exists`](Self::exists).
    pub fn is_file(&self) -> Result<bool, ProviderError> {
        self.kind_is("file")
    }

    /// Whether a folder is there.
    ///
    /// # Errors
    ///
    /// As [`exists`](Self::exists).
    pub fn is_dir(&self) -> Result<bool, ProviderError> {
        self.kind_is("dir")
    }

    fn kind_is(&self, kind: &str) -> Result<bool, ProviderError> {
        match self.stat() {
            Ok(stat) => Ok(stat.kind == kind),
            Err(why)
                if why
                    .message()
                    .starts_with(crate::environment::files::word::NOT_FOUND) =>
            {
                Ok(false)
            }
            Err(why) => Err(why),
        }
    }

    /// The whole file, as far as the host buffers one.
    ///
    /// # Errors
    ///
    /// The environment's word, or `invalid` for a file longer than the host holds in memory (open it with [`open`](Self::open)).
    pub fn read(&self) -> Result<Vec<u8>, ProviderError> {
        self.read_up_to(u64::MAX)
    }

    /// The file, `invalid` when it is longer than `max_bytes`.
    ///
    /// # Errors
    ///
    /// As [`read`](Self::read).
    pub fn read_up_to(&self, max_bytes: u64) -> Result<Vec<u8>, ProviderError> {
        self.reach
            .read_file(&self.place, &self.path, max_bytes)
            .map(|bytes| bytes.0)
    }

    /// The file as UTF-8 text.
    ///
    /// # Errors
    ///
    /// As [`read`](Self::read), and `invalid` for bytes that are not UTF-8.
    pub fn read_string(&self) -> Result<String, ProviderError> {
        String::from_utf8(self.read()?).map_err(|_| {
            crate::environment::files::failure(
                crate::environment::files::word::INVALID,
                "the file is not UTF-8 text",
            )
        })
    }

    /// Writes `data` as the file's whole content: atomically, making the folders above it ([`WriteModel`]'s defaults).
    ///
    /// # Errors
    ///
    /// The environment's word.
    pub fn write(&self, data: &[u8]) -> Result<(), ProviderError> {
        self.write_with(data, WriteModel::default())
    }

    /// Writes text as the file's whole content.
    ///
    /// # Errors
    ///
    /// As [`write`](Self::write).
    pub fn write_string(&self, text: &str) -> Result<(), ProviderError> {
        self.write(text.as_bytes())
    }

    /// Writes `data` as [`WriteModel`] says.
    ///
    /// # Errors
    ///
    /// As [`write`](Self::write).
    pub fn write_with(&self, data: &[u8], options: WriteModel) -> Result<(), ProviderError> {
        self.reach
            .write_file(&self.place, &self.path, data, options)
    }

    /// Opens the file for positioned reads and writes; the object ends with the call.
    ///
    /// # Errors
    ///
    /// The environment's word.
    pub fn open(&self, options: OpenModel) -> Result<Object<dyn File>, ProviderError> {
        self.reach.open_file(&self.place, &self.path, options)
    }

    /// The entries of the folder, every page of the listing (in the order the host lists them, not sorted).
    ///
    /// # Errors
    ///
    /// The environment's word (`not_a_directory`, ...).
    pub fn read_dir(&self) -> Result<Vec<DirEntryModel>, ProviderError> {
        let mut entries = Vec::new();
        let mut after = String::new();
        loop {
            let Listing {
                entries: page,
                next,
            } = self.reach.list(&self.place, &self.path, &after, PAGE)?;
            entries.extend(page);
            match next {
                Some(next) if !next.is_empty() => after = next,
                _ => return Ok(entries),
            }
        }
    }

    /// The entries of the folder as paths, the ones whose names are not text left out (the host cannot reach them).
    ///
    /// # Errors
    ///
    /// As [`read_dir`](Self::read_dir).
    pub fn children(&self) -> Result<Vec<Self>, ProviderError> {
        Ok(self
            .read_dir()?
            .into_iter()
            .filter(|entry| !entry.unnamed)
            .map(|entry| self.join(&entry.name))
            .collect())
    }

    /// Makes the folder and the ones above it that are missing.
    ///
    /// # Errors
    ///
    /// The environment's word.
    pub fn create_dir_all(&self) -> Result<(), ProviderError> {
        self.reach.create_dir(&self.place, &self.path, true, None)
    }

    /// Makes the folder; its parent must be there.
    ///
    /// # Errors
    ///
    /// The environment's word.
    pub fn create_dir(&self) -> Result<(), ProviderError> {
        self.reach.create_dir(&self.place, &self.path, false, None)
    }

    /// Removes a file, a link or an empty folder.
    ///
    /// # Errors
    ///
    /// The environment's word (`not_empty` for a folder with something in it).
    pub fn remove(&self) -> Result<(), ProviderError> {
        self.reach.remove(&self.place, &self.path, false)
    }

    /// Removes a file, a link, or a folder with all it holds.
    ///
    /// # Errors
    ///
    /// The environment's word.
    pub fn remove_all(&self) -> Result<(), ProviderError> {
        self.reach.remove(&self.place, &self.path, true)
    }

    /// Moves this path to `to`, which must be in the same place; an existing `to` is replaced only with `overwrite`.
    ///
    /// # Errors
    ///
    /// `crosses_devices` or `invalid` for another place, otherwise the environment's word.
    pub fn rename(&self, to: &ReachPath<'_>, overwrite: bool) -> Result<(), ProviderError> {
        if to.place != self.place {
            return Err(crate::environment::files::failure(
                crate::environment::files::word::INVALID,
                "a path moves within one place",
            ));
        }
        self.reach
            .rename(&self.place, &self.path, &to.path, overwrite)
    }

    /// What the link names.
    ///
    /// # Errors
    ///
    /// The environment's word.
    pub fn read_link(&self) -> Result<String, ProviderError> {
        self.reach.read_link(&self.place, &self.path)
    }
}
