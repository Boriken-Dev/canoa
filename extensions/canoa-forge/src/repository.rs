use canoa::content::http::{Read, at, git_oid, next_query};
use canoa::content::{
    Digest, ListEntry, ListRequest, Listing, Refusal, RefusalKind, Stat, is_component,
};
use serde::Deserialize;
use url::Url;

use crate::address::{Address, Forge};

#[derive(Deserialize)]
struct DefaultBranch {
    default_branch: String,
}

#[derive(Deserialize)]
struct Commit {
    #[serde(alias = "id")]
    sha: String,
    commit: Option<CommitBody>,
}

#[derive(Deserialize)]
struct CommitBody {
    tree: ObjectId,
}

#[derive(Deserialize)]
struct ObjectId {
    sha: String,
}

#[derive(Debug, Deserialize)]
struct Row {
    path: String,
    #[serde(rename = "type")]
    kind: String,
    #[serde(alias = "id")]
    sha: String,
    mode: String,
    size: Option<u64>,
}

#[derive(Deserialize)]
struct Tree {
    tree: Vec<Row>,
    #[serde(default)]
    truncated: bool,
}

fn bad(read: &Read, why: &str) -> Refusal {
    read.refusal(RefusalKind::BadReply, why)
}

pub(crate) fn revision(read: &Read, address: &Address) -> Result<String, Refusal> {
    if let Some(sha) = address.reference.as_deref().filter(|rev| git_oid(rev)) {
        return Ok(sha.to_ascii_lowercase());
    }
    let reference = match &address.reference {
        Some(reference) => reference.clone(),
        None => {
            read.json::<DefaultBranch>(&address.api(&[]))?
                .0
                .default_branch
        }
    };
    let commit = commit(read, address, &reference)?;
    if !git_oid(&commit.sha) {
        return Err(bad(read, "the commit is missing its Git object id"));
    }
    Ok(commit.sha.to_ascii_lowercase())
}

fn commit(read: &Read, address: &Address, reference: &str) -> Result<Commit, Refusal> {
    let path: &[&str] = match address.forge {
        Forge::Github => &["commits", reference],
        Forge::Gitea => &["git", "commits", reference],
        Forge::Gitlab => &["repository", "commits", reference],
    };
    Ok(read.json::<Commit>(&address.api(path))?.0)
}

fn tree_id(read: &Read, address: &Address, revision: &str) -> Result<String, Refusal> {
    let id = commit(read, address, revision)?
        .commit
        .map(|commit| commit.tree.sha)
        .filter(|sha| git_oid(sha))
        .ok_or_else(|| bad(read, "the commit is missing its tree object id"))?;
    Ok(id)
}

fn tree(
    read: &Read,
    address: &Address,
    sha: &str,
    recursive: bool,
    page: usize,
) -> Result<Tree, Refusal> {
    let mut url = address.api(&["git", "trees", sha]);
    if recursive {
        url.query_pairs_mut().append_pair("recursive", "true");
    }
    if address.forge == Forge::Gitea {
        url.query_pairs_mut()
            .append_pair("page", &page.to_string())
            .append_pair("per_page", "100");
    }
    Ok(read.json::<Tree>(&url)?.0)
}

fn folder_rows(
    read: &Read,
    address: &Address,
    sha: &str,
    recursive: bool,
) -> Result<Vec<Row>, Refusal> {
    let mut rows = Vec::new();
    for page in 1..=100 {
        let result = tree(read, address, sha, recursive, page)?;
        let more = result.truncated && !result.tree.is_empty();
        rows.extend(result.tree);
        if !more {
            return Ok(rows);
        }
        if address.forge == Forge::Github {
            if !recursive {
                return Err(read.refusal(RefusalKind::TooLarge, "the forge truncated the folder"));
            }
            return walk_folders(read, address, sha);
        }
    }
    Err(read.refusal(
        RefusalKind::TooLarge,
        "the forge tree exceeded the page limit",
    ))
}

fn walk_folders(read: &Read, address: &Address, sha: &str) -> Result<Vec<Row>, Refusal> {
    let mut pending = vec![(String::new(), sha.to_owned())];
    let mut output = Vec::new();
    while let Some((prefix, sha)) = pending.pop() {
        for mut row in folder_rows(read, address, &sha, false)? {
            if !is_component(&row.path) || !git_oid(&row.sha) {
                continue;
            }
            row.path = format!("{prefix}{}", row.path);
            if row.kind == "tree" {
                pending.push((format!("{}/", row.path), row.sha.clone()));
            }
            output.push(row);
            if output.len() > 10_000 {
                return Err(read.refusal(
                    RefusalKind::TooLarge,
                    "the forge tree exceeded the traversal limit",
                ));
            }
        }
    }
    Ok(output)
}

fn gitlab_rows(
    read: &Read,
    address: &Address,
    revision: &str,
    path: &str,
    recursive: bool,
    max_entries: u32,
    cursor: Option<&str>,
) -> Result<(Vec<Row>, Option<String>), Refusal> {
    let mut url = address.api(&["repository", "tree"]);
    url.query_pairs_mut()
        .append_pair("ref", revision)
        .append_pair("path", path)
        .append_pair("recursive", if recursive { "true" } else { "false" })
        .append_pair("per_page", &max_entries.min(100).to_string())
        .append_pair("pagination", "keyset");
    if let Some(cursor) = cursor {
        url.query_pairs_mut().append_pair("page_token", cursor);
    }
    let (rows, headers) = read.json(&url)?;
    Ok((rows, next_query(&headers, &url, "page_token")))
}

fn row_stat(row: &Row, revision: &str, immutable: bool) -> Option<Stat> {
    let mut stat = match (row.kind.as_str(), row.mode.as_str()) {
        ("blob", "100644" | "100755") if git_oid(&row.sha) => {
            let mut stat = Stat::file();
            stat.size = row.size;
            stat.ranges = true;
            stat.digests
                .push(Digest::published("git_blob", row.sha.to_ascii_lowercase()));
            stat
        }
        ("tree", _) => Stat::dir(),
        _ => return None,
    };
    stat.revision = Some(revision.to_owned());
    stat.immutable = immutable;
    Some(stat)
}

fn pick<'a>(read: &Read, rows: &'a [Row], name: &str) -> Result<&'a Row, Refusal> {
    rows.iter()
        .find(|row| row.path == name)
        .ok_or_else(|| read.refusal(RefusalKind::NotFound, "the repository path was not found"))
}

pub(crate) fn file_stat(
    read: &Read,
    address: &Address,
    revision: &str,
    immutable: bool,
) -> Result<Stat, Refusal> {
    let mut root = Stat::dir();
    root.immutable = immutable;
    root.revision = Some(revision.to_owned());
    let Some((name, parents)) = address.path.split_last() else {
        return Ok(root);
    };
    if address.forge == Forge::Gitlab {
        let parent = parents.join("/");
        let path = address.path.join("/");
        let mut next = None;
        for _ in 0..100 {
            let (rows, following) = gitlab_rows(
                read,
                address,
                revision,
                &parent,
                false,
                100,
                next.as_deref(),
            )?;
            if let Ok(row) = pick(read, &rows, &path) {
                return row_stat(row, revision, immutable)
                    .ok_or_else(|| bad(read, "the path is not a regular file or directory"));
            }
            if following.is_none() || following == next {
                return Err(
                    read.refusal(RefusalKind::NotFound, "the repository path was not found")
                );
            }
            next = following;
        }
        return Err(read.refusal(
            RefusalKind::TooLarge,
            "the forge tree exceeded the page limit",
        ));
    }
    let sha = find_tree(read, address, revision, parents)?;
    let rows = folder_rows(read, address, &sha, false)?;
    let row = pick(read, &rows, name)?;
    row_stat(row, revision, immutable)
        .ok_or_else(|| bad(read, "the path is not a regular file or directory"))
}

fn find_tree(
    read: &Read,
    address: &Address,
    revision: &str,
    path: &[String],
) -> Result<String, Refusal> {
    let mut sha = tree_id(read, address, revision)?;
    for name in path {
        let rows = folder_rows(read, address, &sha, false)?;
        let row = pick(read, &rows, name)?;
        if row.kind != "tree" || !git_oid(&row.sha) {
            return Err(read.refusal(RefusalKind::NotFound, "the repository path is not a folder"));
        }
        sha = row.sha.clone();
    }
    Ok(sha)
}

pub(crate) fn list(
    read: &Read,
    address: &Address,
    request: &ListRequest,
) -> Result<Listing, Refusal> {
    if request.max_entries == 0 {
        return Ok(Listing::default());
    }
    let (fixed, previous) = crate::page_cursor(read, request.cursor.as_deref())?;
    let revision = crate::page_revision(read, address, fixed)?;
    let path = address.path.join("/");
    let (rows, next) = match address.forge {
        Forge::Gitlab => gitlab_rows(
            read,
            address,
            &revision,
            &path,
            request.recursive,
            request.max_entries,
            previous,
        )?,
        _ => {
            let sha = find_tree(read, address, &revision, &address.path)?;
            let mut rows = folder_rows(read, address, &sha, request.recursive)?;
            rows.sort_by(|left, right| left.path.cmp(&right.path));
            let offset = crate::offset(read, previous)?;
            let max = request.max_entries as usize;
            let next =
                (rows.len().saturating_sub(offset) > max).then(|| (offset + max).to_string());
            (rows.into_iter().skip(offset).take(max).collect(), next)
        }
    };
    let immutable = address.reference.as_deref().is_some_and(git_oid);
    let mut entries = Vec::new();
    for row in rows.into_iter().take(request.max_entries as usize) {
        let relative = if address.forge == Forge::Gitlab && !path.is_empty() {
            let Some(relative) = row
                .path
                .strip_prefix(&path)
                .and_then(|tail| tail.strip_prefix('/'))
            else {
                continue;
            };
            relative
        } else {
            &row.path
        };
        if (!request.recursive && relative.contains('/')) || !relative.split('/').all(is_component)
        {
            continue;
        }
        if let Some(stat) = row_stat(&row, &revision, immutable) {
            let mut entry = ListEntry::new(relative, stat.kind);
            entry.stat = Some(stat);
            entries.push(entry);
        }
    }
    let mut listing = Listing::of(entries);
    listing.next = next
        .filter(|next| Some(next.as_str()) != previous)
        .map(|next| format!("{revision}:{next}"));
    Ok(listing)
}

pub(crate) fn raw(
    read: &Read,
    address: &Address,
    revision: &str,
    stat: &Stat,
) -> Result<Url, Refusal> {
    let path = address.path.iter().map(String::as_str).collect::<Vec<_>>();
    Ok(match address.forge {
        Forge::Github
            if address.site.host_str() == Some("github.com") && address.site.port().is_none() =>
        {
            let base = Url::parse("https://raw.githubusercontent.com/")
                .map_err(|_| bad(read, "the raw endpoint is invalid"))?;
            at(
                &at(&base, &[&address.owner, &address.repo, revision]),
                &path,
            )
        }
        Forge::Github => {
            let sha = &stat.digests[0].value;
            address.api(&["git", "blobs", sha])
        }
        Forge::Gitlab => {
            // The raw blob API preserves LFS pointers and non-UTF-8 files.
            let (project, _) = read.json::<Project>(&address.api(&[]))?;
            let base = at(&address.api, &["projects"]);
            at(
                &base,
                &[
                    &project.id.to_string(),
                    "repository",
                    "blobs",
                    &stat.digests[0].value,
                    "raw",
                ],
            )
        }
        Forge::Gitea => {
            let mut url = at(&address.api(&["raw"]), &path);
            url.query_pairs_mut().append_pair("ref", revision);
            url
        }
    })
}

#[derive(Deserialize)]
struct Project {
    id: u64,
}
