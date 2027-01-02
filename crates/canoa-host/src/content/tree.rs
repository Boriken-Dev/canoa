//! Where a tree of files is read from: the place a `git+` URI names (`git+https://host/owner/repo.git!/folder?ref=REV`), and how an
//! AOS overlay source (`[git+]<repository>@<ref>[#<folder>]`, or a directory) is written as one.
//!
//! Overlays, skills, extension catalogs and registries are read from such a place. The URI follows its `ref` (a branch or a tag)
//! unless the person fixed a commit; no `ref` is the repository's default branch. The overlay specification is not changed: its
//! sources are mapped onto URIs here, by Canoa's own reader.

use std::path::PathBuf;

use percent_encoding::{AsciiSet, CONTROLS, percent_decode_str, utf8_percent_encode};

use crate::profile::OverlaySource;

/// What a path of a URI leaves unescaped: everything but the characters that end or split it.
const PATH: &AsciiSet = &CONTROLS
    .add(b' ')
    .add(b'"')
    .add(b'#')
    .add(b'%')
    .add(b'<')
    .add(b'>')
    .add(b'?')
    .add(b'`')
    .add(b'{')
    .add(b'}');

/// The git schemes a tree is read through.
pub(crate) const GIT_SCHEMES: [&str; 4] = ["git+https", "git+http", "git+ssh", "git+file"];

/// A folder or a file of a git repository at a branch, a tag or a commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TreeSource {
    /// The repository's address as git takes it (`https://host/owner/repo.git`).
    pub(crate) repo: String,
    /// The branch, tag or commit; none is the default branch.
    pub(crate) reference: Option<String>,
    /// The path inside the repository, without slashes at its ends; empty is the root.
    pub(crate) path: String,
}

impl TreeSource {
    /// Reads `uri`.
    ///
    /// # Errors
    ///
    /// What is wrong with it, never quoting a credential.
    pub(crate) fn parse(uri: &str) -> Result<Self, String> {
        let uri = uri.trim();
        let rest = uri
            .get(..4)
            .filter(|prefix| prefix.eq_ignore_ascii_case("git+"))
            .map(|_| &uri[4..])
            .ok_or_else(|| {
                format!(
                    "{} is not a git address: write git+https://host/owner/repo.git[!/folder][?ref=REV]",
                    super::shown(uri)
                )
            })?;
        if uri.chars().any(|c| c.is_control() || c.is_whitespace()) {
            return Err("a source is one line of text with no space in it".to_owned());
        }
        let parsed = match guamo::Uri::parse(rest) {
            Ok(parsed) => parsed,
            Err(guamo::Error::Password) => {
                return Err(
                    "a source with a password in it is not kept: use a credential helper"
                        .to_owned(),
                );
            }
            Err(_) => {
                return Err(
                    "the repository is an address starting https://, ssh:// or file:// after git+"
                        .to_owned(),
                );
            }
        };
        let reference = parsed
            .query_value("ref")
            .filter(|value| !value.is_empty())
            .map(|value| {
                percent_decode_str(value)
                    .decode_utf8()
                    .map(std::borrow::Cow::into_owned)
                    .map_err(|_| "the ref is not UTF-8".to_owned())
            })
            .transpose()?;
        if let Some(reference) = &reference
            && !crate::profile::git_ref(reference)
        {
            return Err("that ref is not a branch, a tag or a commit".to_owned());
        }
        let bare = parsed.without_query();
        let location = bare.as_str();
        let (repo, path) = location.split_once("!/").unwrap_or((location, ""));
        let scheme = repo.split_once("://").map(|(scheme, _)| scheme);
        if !scheme.is_some_and(|scheme| ["https", "http", "ssh", "git", "file"].contains(&scheme)) {
            return Err(
                "the repository is an address starting https://, ssh:// or file:// after git+"
                    .to_owned(),
            );
        }
        let path = path.trim_matches('/');
        let path = percent_decode_str(path)
            .decode_utf8()
            .map_err(|_| "the folder is not UTF-8".to_owned())?
            .into_owned();
        if !path.is_empty()
            && path.split('/').any(|part| {
                part.is_empty()
                    || part == "."
                    || part == ".."
                    || part.contains('\\')
                    || part.chars().any(char::is_control)
            })
        {
            return Err("a folder of a repository is a relative path with no .. in it".to_owned());
        }
        Ok(Self {
            repo: repo.to_owned(),
            reference,
            path,
        })
    }

    /// The URI of this place.
    pub(crate) fn uri(&self) -> String {
        let mut out = format!("git+{}", self.repo);
        if !self.path.is_empty() {
            out.push_str("!/");
            out.push_str(&utf8_percent_encode(&self.path, PATH).to_string());
        }
        if let Some(reference) = &self.reference {
            out.push_str("?ref=");
            out.push_str(&utf8_percent_encode(reference, PATH).to_string());
        }
        out
    }
}

/// An AOS overlay source as the URI the content kind reads it through: a git source `git+<repository>@<ref>#<folder>` is
/// `git+<repository>!/<folder>?ref=<ref>`, an scp-like repository (`user@host:path`) is its `ssh://` address and a repository on
/// this computer is a `file://` address; a directory is a `file:` URI.
///
/// # Errors
///
/// A repository or a directory named relative to a folder the specification does not say.
pub(crate) fn aos_to_uri(source: &OverlaySource) -> Result<String, String> {
    match source {
        OverlaySource::Dir(dir) => {
            let dir = dir.to_string_lossy();
            absolute(&dir)
                .then(|| file_uri(&dir))
                .ok_or_else(|| "a folder is written as an absolute path".to_owned())
        }
        OverlaySource::Git {
            repo,
            reference,
            path,
        } => Ok(TreeSource {
            repo: address_of(repo)?,
            reference: Some(reference.clone()),
            path: path.clone(),
        }
        .uri()),
    }
}

/// Whether `path` is absolute on this computer: rooted, with a drive, or a share.
fn absolute(path: &str) -> bool {
    let bytes = path.as_bytes();
    path.starts_with(['/', '\\'])
        || (bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && matches!(bytes[2], b'/' | b'\\'))
}

/// The address git takes for the repository an AOS source names.
fn address_of(repo: &str) -> Result<String, String> {
    if repo.contains("://") {
        return Ok(repo.to_owned());
    }
    if absolute(repo) {
        return Ok(file_uri(repo));
    }
    match repo.split_once(':') {
        // `user@host:path` is the address ssh takes.
        Some((host, path)) if !repo.starts_with('.') && !host.is_empty() => {
            Ok(format!("ssh://{host}/{}", path.trim_start_matches('/')))
        }
        _ => Err("a repository on this computer is written as an absolute path".to_owned()),
    }
}

/// `path` on this computer as a `file:` URI.
pub(crate) fn file_uri(path: &str) -> String {
    let slashed = path.replace('\\', "/");
    let encoded = utf8_percent_encode(&slashed, PATH).to_string();
    if encoded.starts_with("//") {
        format!("file:{encoded}")
    } else if encoded.starts_with('/') {
        format!("file://{encoded}")
    } else {
        format!("file:///{encoded}")
    }
}

/// The path a `file:` URI names, or none for anything else and for a URI that names no path on this computer.
pub(crate) fn file_path(uri: &str) -> Option<PathBuf> {
    guamo::scheme_of(uri)
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("file"))
        .then(|| super::file::path_of(uri).ok())
        .flatten()
}

/// The path on this computer that `source` names, as a `file:` URI or as a plain path; none for another scheme.
pub(crate) fn path_here(source: &str) -> Option<PathBuf> {
    if guamo::scheme_of(source).is_some() {
        file_path(source)
    } else {
        Some(PathBuf::from(source))
    }
}

#[cfg(test)]
#[path = "tree_tests.rs"]
mod tests;
