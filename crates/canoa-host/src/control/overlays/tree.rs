//! A tree of files read through the content registry: the place a URI names, listed and read by whichever provider serves its
//! scheme (`git+https`, `file`, or one a library adds). Overlays, skills and the extension install take their files from it, so a
//! scheme an extension registers serves them as the built-in ones do. Nothing is kept.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use canoa::content::{Digest, EntryKind, ListEntry, Refusal};
use coqui_aos::{EXCLUDED_COMPONENTS, TreeEntry, digest_entries};
use sha2::{Digest as _, Sha256};

use super::reach::{LINK, SUBMODULE};
use super::{OverlayLimits, Overlays, Trust, refused};
use crate::content::Content;
use crate::content::tree::TreeSource;

/// The most entries a source's tree may list, excluded ones included.
const MAX_ENTRIES: usize = 16384;
/// How many entries one page of a listing asks for.
const PAGE: u32 = 4096;

/// What a source held at one place.
#[derive(Debug)]
pub(crate) struct Tree {
    /// The revision the place was read at (a commit), or the tree's digest for a scheme with no revisions.
    pub(crate) commit: String,
    /// Each file the tree installs, by its path below the place, with the id of its content.
    pub(crate) files: BTreeMap<String, String>,
    /// The paths left out as excluded names.
    pub(crate) skipped: Vec<String>,
    /// The tree digest as AOS defines it, `sha256:` and 64 hexadecimal digits.
    pub(crate) digest: String,
    /// What the files hold, in bytes.
    pub(crate) bytes: u64,
    /// The content of each file, by its id.
    pub(crate) contents: BTreeMap<String, Vec<u8>>,
}

impl Tree {
    /// The content of the file at `path`.
    pub(crate) fn file(&self, path: &str) -> Option<&Vec<u8>> {
        self.contents.get(self.files.get(path)?)
    }
}

/// How a refusal of the registry is told on the control wire.
pub(super) fn failure(refusal: &Refusal) -> (i32, String) {
    refused(refusal.why.clone())
}

/// `uri` with its moving reference fixed, and the revision, when its scheme resolves; else `uri` as it is.
pub(super) fn fixed(
    content: &Content,
    person: bool,
    uri: &str,
) -> Result<(String, Option<String>), (i32, String)> {
    if !content.resolves(uri) {
        return Ok((uri.to_owned(), None));
    }
    let resolved = content.resolve(uri, person).map_err(|why| failure(&why))?;
    Ok((resolved.uri, Some(resolved.revision)))
}

/// `rest` below the place `base` names.
pub(super) fn below(base: &str, rest: &str) -> Result<String, (i32, String)> {
    if let Ok(mut place) = TreeSource::parse(base) {
        if !place.path.is_empty() {
            place.path.push('/');
        }
        place.path.push_str(rest);
        return Ok(place.uri());
    }
    let uri = if guamo::scheme_of(base).is_some() {
        guamo::Uri::parse(base)
    } else {
        guamo::Uri::from_path(std::path::Path::new(base))
    }
    .map_err(|why| refused(why.to_string()))?;
    uri.join(rest)
        .map(|child| child.as_str().to_owned())
        .map_err(|why| refused(why.to_string()))
}

/// The id a file is known by: the digest its listing states, else the one computed over its bytes.
fn id_of(entry: &ListEntry) -> Option<String> {
    let digests = &entry.stat.as_ref()?.digests;
    digests
        .iter()
        .find(|each| each.algorithm == "git_blob")
        .map(|each| each.value.clone())
        .or_else(|| {
            digests
                .first()
                .map(|each: &Digest| format!("{}:{}", each.algorithm, each.value))
        })
}

/// One entry below the place, as it is read.
struct Listed {
    components: Vec<String>,
    kind: Kind,
    id: Option<String>,
    size: u64,
}

#[derive(PartialEq, Eq, Clone, Copy)]
enum Kind {
    File,
    Symlink,
    Special,
}

fn excluded(entry: &Listed) -> bool {
    entry
        .components
        .iter()
        .any(|part| EXCLUDED_COMPONENTS.contains(&part.as_str()))
        || (entry.kind == Kind::File
            && entry
                .components
                .last()
                .is_some_and(|last| last.ends_with(".pyc")))
}

impl Overlays {
    /// The content of every file of `entries`, by id, from one `cat-file` when the host's own git serves `place`: read
    /// one by one through the registry, each file costs three runs of git. Empty for any other provider, and on a
    /// failure, which the reading of each file then reports.
    fn git_blobs(
        content: &Content,
        trust: Trust,
        place: &str,
        entries: &[Listed],
        limits: &OverlayLimits,
    ) -> BTreeMap<String, Vec<u8>> {
        if TreeSource::parse(place).is_err() {
            return BTreeMap::new();
        }
        let ids: BTreeSet<&String> = entries
            .iter()
            .filter(|entry| entry.kind == Kind::File && !excluded(entry))
            .filter_map(|entry| entry.id.as_ref())
            .collect();
        let ids: Vec<String> = ids.into_iter().cloned().collect();
        content
            .listed_git_blobs(place, trust, &ids, limits.bytes)
            .unwrap_or_default()
    }

    /// Every file under `uri`, listed page by page and, for a provider that lists only a folder's own entries, folder by folder.
    pub(super) fn list_tree(
        content: &Content,
        person: bool,
        uri: &str,
        max_entries: usize,
    ) -> Result<Vec<ListEntry>, (i32, String)> {
        let mut found: Vec<ListEntry> = Vec::new();
        let mut folders: VecDeque<String> = VecDeque::from([String::new()]);
        while let Some(folder) = folders.pop_front() {
            let place = if folder.is_empty() {
                uri.to_owned()
            } else {
                below(uri, &folder)?
            };
            let mut cursor = None;
            let mut entries: Vec<ListEntry> = Vec::new();
            loop {
                let page = content
                    .list_pages(&place, person, PAGE, cursor, true)
                    .map_err(|why| failure(&why))?;
                entries.extend(page.entries);
                if entries.len() > max_entries {
                    return Err(refused(format!(
                        "The source holds more than {max_entries} entries"
                    )));
                }
                match page.next {
                    Some(next) => cursor = Some(next),
                    None => break,
                }
            }
            let named: Vec<String> = entries.iter().map(|entry| entry.path.clone()).collect();
            for entry in entries {
                let path = if folder.is_empty() {
                    entry.path.clone()
                } else {
                    format!("{folder}/{}", entry.path)
                };
                if entry.kind == EntryKind::Dir {
                    // A provider that lists everything below has the folder's files among these; one that does not is asked.
                    let inside = format!("{}/", entry.path);
                    if !named.iter().any(|each| each.starts_with(&inside)) {
                        folders.push_back(path);
                    }
                    continue;
                }
                let mut entry = entry;
                entry.path = path;
                found.push(entry);
            }
            if found.len() > max_entries {
                return Err(refused(format!(
                    "The source holds more than {max_entries} entries"
                )));
            }
        }
        Ok(found)
    }

    /// The tree at `uri`, read through `content` as `trust` says (the person's own settings for a source they named, none for
    /// one a catalog named), refused as soon as its files pass `limits`. A link, a submodule, a name that is not a relative path
    /// or two names equal without ASCII case refuse the whole tree; entries under an excluded name are left out and never read.
    pub(crate) fn read_tree(
        &self,
        content: &Content,
        trust: Trust,
        uri: &str,
        limits: &OverlayLimits,
    ) -> Result<Tree, (i32, String)> {
        let person = trust == Trust::Own;
        // A moving reference is fixed once, so every file is read at the revision the listing came from.
        let (place, revision) = fixed(content, person, uri)?;
        let mut entries: Vec<Listed> = Vec::new();
        let mut folded: BTreeMap<String, String> = BTreeMap::new();
        let (mut count, mut counted) = (0_usize, 0_u64);
        let mut ordered = Self::list_tree(content, person, &place, MAX_ENTRIES)?;
        ordered.sort_by(|a, b| a.path.cmp(&b.path));
        for entry in ordered {
            let media = entry
                .stat
                .as_ref()
                .and_then(|stat| stat.content_type.as_deref());
            let kind = match media {
                Some(LINK) => Kind::Symlink,
                Some(SUBMODULE) => Kind::Special,
                _ => Kind::File,
            };
            let listed = Listed {
                components: entry.path.split('/').map(str::to_owned).collect(),
                kind,
                id: id_of(&entry),
                size: entry.stat.as_ref().and_then(|stat| stat.size).unwrap_or(0),
            };
            let skip = excluded(&listed);
            if !skip && kind != Kind::File {
                return Err(refused(
                    "The source holds a link or a submodule, which no overlay has",
                ));
            }
            if !skip {
                // One directory on a file system that ignores case: two names it would merge refuse the overlay.
                for end in 1..=listed.components.len() {
                    let name = listed.components[..end].join("/");
                    let first = folded
                        .entry(name.to_lowercase())
                        .or_insert_with(|| name.clone());
                    if *first != name {
                        return Err(refused(
                            "The source holds two names that differ only in case",
                        ));
                    }
                }
                count += 1;
                counted += listed.size;
                if count > limits.files {
                    return Err(refused(format!(
                        "The overlay holds more than {} files",
                        limits.files
                    )));
                }
                if counted > limits.bytes {
                    return Err(refused(format!(
                        "The overlay holds more than {} bytes",
                        limits.bytes
                    )));
                }
            }
            entries.push(listed);
        }
        if !entries
            .iter()
            .any(|entry| entry.kind == Kind::File && !excluded(entry))
        {
            return Err(refused("The source has no files at that path and commit"));
        }
        // What is read counts again, for a scheme that does not state sizes in its listing.
        let mut contents = Self::git_blobs(content, trust, &place, &entries, limits);
        let mut files: BTreeMap<String, String> = BTreeMap::new();
        let mut skipped: Vec<String> = Vec::new();
        let mut tree: Vec<(Vec<String>, TreeEntry)> = Vec::new();
        let mut read = 0_u64;
        for entry in &entries {
            let path = entry.components.join("/");
            let item = match entry.kind {
                Kind::File if excluded(entry) => {
                    skipped.push(path);
                    TreeEntry::File(Vec::new())
                }
                Kind::File => {
                    let known = entry.id.clone().filter(|id| contents.contains_key(id));
                    let id = if let Some(id) = known {
                        id
                    } else {
                        let room = limits.bytes.saturating_sub(read);
                        let bytes = content
                            .open_bytes(&below(&place, &path)?, person, room)
                            .map_err(|why| failure(&why))?;
                        let id = entry.id.clone().unwrap_or_else(|| {
                            format!(
                                "sha256:{}",
                                data_encoding::HEXLOWER.encode(&Sha256::digest(&bytes))
                            )
                        });
                        contents.insert(id.clone(), bytes);
                        id
                    };
                    let bytes = contents.get(&id).cloned().unwrap_or_default();
                    read += bytes.len() as u64;
                    if read > limits.bytes {
                        return Err(refused(format!(
                            "The overlay holds more than {} bytes",
                            limits.bytes
                        )));
                    }
                    files.insert(path, id);
                    TreeEntry::File(bytes)
                }
                Kind::Symlink => {
                    skipped.push(path);
                    TreeEntry::Symlink
                }
                Kind::Special => {
                    skipped.push(path);
                    TreeEntry::Special
                }
            };
            tree.push((entry.components.clone(), item));
        }
        let bytes = files
            .values()
            .map(|id| contents.get(id).map_or(0, |bytes| bytes.len() as u64))
            .sum();
        let digest = digest_entries(tree.iter().map(|(components, entry)| {
            (
                components
                    .iter()
                    .map(|part| part.as_bytes())
                    .collect::<Vec<_>>(),
                entry,
            )
        }))
        .map_err(|error| refused(format!("The source cannot be an overlay ({})", error.class)))?
        .digest
        .to_string();
        Ok(Tree {
            commit: revision.unwrap_or_else(|| digest.clone()),
            files,
            skipped,
            digest,
            bytes,
            contents,
        })
    }
}

/// What a source held at one commit under one path.
#[derive(Debug)]
pub(crate) struct FetchedTree {
    /// The tree digest Canoa computes over the files, as an overlay's pin is, as `sha256:` and 64 hexadecimal digits.
    pub(crate) digest: String,
    /// Each file by its path under the source's own path, with its bytes.
    pub(crate) files: BTreeMap<String, Vec<u8>>,
}

/// The URI of the git source `repo` at `reference` (the repository's default branch when none or [`super::HEAD`]), below `path`.
pub(super) fn git_uri(repo: &str, reference: Option<&str>, path: &str) -> String {
    crate::content::tree::TreeSource {
        repo: repo.to_owned(),
        reference: reference
            .filter(|each| *each != super::HEAD)
            .map(str::to_owned),
        path: path.to_owned(),
    }
    .uri()
}

impl Overlays {
    /// The tree `path` names in the git source `repo` at `reference` (the source's head when none), as the source holds it:
    /// nothing under an excluded name, no link, and no more than `limits` allows. `trust` is how the fetch is made: the person's
    /// own git settings for a source in the catalog they added, or none of them for a source a catalog names, as a skill an
    /// overlay lists is fetched. Nothing is kept.
    pub(crate) fn fetch_tree(
        &self,
        content: &Content,
        repo: &str,
        reference: Option<&str>,
        path: &str,
        trust: Trust,
        limits: &OverlayLimits,
    ) -> Result<FetchedTree, (i32, String)> {
        let tree = self.read_tree(content, trust, &git_uri(repo, reference, path), limits)?;
        let files = tree
            .files
            .keys()
            .filter_map(|name| Some((name.clone(), tree.file(name)?.clone())))
            .collect();
        Ok(FetchedTree {
            digest: tree.digest,
            files,
        })
    }
}
