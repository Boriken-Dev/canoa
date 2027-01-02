//! Hugging Face Hub models, datasets and Spaces as a Canoa content source.
#![forbid(unsafe_code)]

use canoa::content::http::{DOCUMENT_BYTES, Read, at, component, git_oid, hex_digest, next_query};
use canoa::content::{
    ContentInfo, ContentSourceProvider, Delivery, Digest, EntryKind, ListAnswer, ListEntry,
    ListRequest, Listing, OpenAnswer, OpenRequest, Opened, Refusal, RefusalKind, ResolveAnswer,
    Resolved, SchemeInfo, Stat, StatAnswer, Target, is_component,
};
use canoa::reach::HostReach;
use coqui_acp_api::guatiao::Provider;
use coqui_acp_api::guatiao::library::ProviderError;
use serde::Deserialize;
use url::Url;

/// The name Canoa registers this library under.
pub const LIBRARY: &str = "canoa-huggingface";

const ORIGIN: &str = "https://huggingface.co/";
const ENDPOINTS: &[&str] = &[
    ORIGIN,
    "https://cdn-lfs.hf.co/",
    "https://cdn-lfs-us-1.hf.co/",
    "https://cdn-lfs-eu-1.hf.co/",
    "https://cas-bridge.xethub.hf.co/",
    "https://us.aws.cdn.hf.co/",
];

/// The Hugging Face Hub REST content source.
#[derive(Debug, Default, Clone, Copy, Provider)]
#[provider(ContentSourceProvider, id = "huggingface", crate = ::coqui_acp_api::guatiao)]
pub struct HuggingFace;

coqui_acp_api::guatiao::local_providers!(
    id = "canoa-huggingface",
    version = env!("CARGO_PKG_VERSION"),
    providers = [HuggingFace]
);

#[derive(Debug)]
struct Repo {
    group: &'static str,
    owner: String,
    name: String,
    path: Vec<String>,
    reference: Option<String>,
}

impl Repo {
    fn parse(uri: &str) -> Result<Self, Refusal> {
        let bad = || {
            Refusal::new(
                RefusalKind::RefusedPlace,
                "write hf://[datasets/|spaces/]owner/name[/path][?ref=REV]",
            )
        };
        let parsed = guamo::Uri::parse(uri).map_err(|_| bad())?;
        if !parsed.scheme().eq_ignore_ascii_case("hf") {
            return Err(bad());
        }
        let first = parsed.authority().ok_or_else(bad)?;
        let mut parts = parsed.components().map(|part| part.as_str());
        let (group, owner) = match first {
            "datasets" => ("datasets", parts.next().ok_or_else(bad)?),
            "spaces" => ("spaces", parts.next().ok_or_else(bad)?),
            _ => ("models", first),
        };
        let owner = repo_component(owner).ok_or_else(bad)?;
        let name = repo_component(parts.next().ok_or_else(bad)?).ok_or_else(bad)?;
        let path = parts
            .map(component)
            .collect::<Option<Vec<_>>>()
            .ok_or_else(bad)?;
        let reference = if let Some(query) = parsed.query() {
            let mut pairs = url::form_urlencoded::parse(query.as_bytes());
            match pairs.next() {
                Some((key, value))
                    if key == "ref"
                        && !value.is_empty()
                        && !value.chars().any(char::is_control)
                        && pairs.next().is_none() =>
                {
                    Some(value.into_owned())
                }
                _ => return Err(bad()),
            }
        } else {
            None
        };
        Ok(Self {
            group,
            owner,
            name,
            path,
            reference,
        })
    }

    fn api(&self, base: &Url) -> Url {
        at(base, &["api", self.group, &self.owner, &self.name])
    }

    fn immutable(&self) -> bool {
        self.reference.as_deref().is_some_and(git_oid)
    }

    fn revision(&self, read: &Read, base: &Url) -> Result<String, Refusal> {
        if let Some(sha) = self.reference.as_deref().filter(|sha| git_oid(sha)) {
            return Ok(sha.to_ascii_lowercase());
        }
        let mut url = self.api(base);
        if let Some(reference) = &self.reference {
            url = at(&url, &["revision", reference]);
        }
        let (info, _) = read.json::<RepoInfo>(&url)?;
        if !git_oid(&info.sha) {
            return Err(read.refusal(
                RefusalKind::BadReply,
                "the repository response has no valid commit SHA",
            ));
        }
        Ok(info.sha.to_ascii_lowercase())
    }

    fn locator(&self, base: &Url, revision: &str) -> Url {
        let repo = if self.group == "models" {
            base.clone()
        } else {
            at(base, &[self.group])
        };
        let url = at(&repo, &[&self.owner, &self.name, "resolve", revision]);
        at(
            &url,
            &self.path.iter().map(String::as_str).collect::<Vec<_>>(),
        )
    }
}

fn repo_component(value: &str) -> Option<String> {
    component(value).filter(|value| {
        value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
    })
}

/// Published model repositories under an owner, optionally narrowed by a search term.
fn model_index(base: &Url, uri: &str) -> Option<Url> {
    let parsed = guamo::Uri::parse(uri).ok()?;
    if !parsed.scheme().eq_ignore_ascii_case("hf") || parsed.components().next().is_some() {
        return None;
    }
    let owner = repo_component(parsed.authority()?)?;
    let mut url = at(base, &["api", "models"]);
    url.query_pairs_mut().append_pair("author", &owner);
    if let Some(query) = parsed.query() {
        let mut pairs = url::form_urlencoded::parse(query.as_bytes());
        let (key, value) = pairs.next()?;
        if key != "search" || value.is_empty() || pairs.next().is_some() {
            return None;
        }
        url.query_pairs_mut().append_pair("search", &value);
    }
    Some(url)
}

fn open_json(read: &Read, url: &Url, request: &OpenRequest) -> Result<Opened, Refusal> {
    let max = request
        .max_inline
        .min(request.max_bytes)
        .min(DOCUMENT_BYTES);
    let reply = read.get(url, "application/json", max)?;
    let mut stat = Stat::file().sized(reply.body.len() as u64);
    stat.content_type = Some("application/json".to_owned());
    Ok(Opened::new(stat, Delivery::inline(reply.body)))
}

#[derive(Deserialize)]
struct RepoInfo {
    sha: String,
}

#[derive(Deserialize)]
struct Row {
    path: String,
    #[serde(rename = "type")]
    kind: RowKind,
    oid: String,
    size: Option<u64>,
    lfs: Option<Lfs>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum RowKind {
    File,
    Directory,
}

#[derive(Deserialize)]
struct Lfs {
    oid: String,
    size: u64,
}

impl Row {
    fn stat(self, read: &Read, revision: &str, immutable: bool) -> Result<Stat, Refusal> {
        let mut stat = match self.kind {
            RowKind::Directory => Stat::dir(),
            RowKind::File => {
                let mut stat = Stat::file();
                stat.ranges = true;
                let (algorithm, value) = if let Some(lfs) = self.lfs {
                    stat.size = Some(lfs.size);
                    ("sha256", lfs.oid)
                } else {
                    stat.size = self.size;
                    ("git_blob", self.oid)
                };
                let digits = if algorithm == "sha256" { 64 } else { 40 };
                if !hex_digest(&value, digits) {
                    return Err(read.refusal(RefusalKind::BadReply, "a file has an invalid digest"));
                }
                stat.digests
                    .push(Digest::published(algorithm, value.to_ascii_lowercase()));
                stat
            }
        };
        stat.revision = Some(revision.to_owned());
        stat.immutable = immutable;
        Ok(stat)
    }
}

struct Hub<'a> {
    repo: Repo,
    read: &'a Read,
    base: &'a Url,
}

impl Hub<'_> {
    fn page(
        &self,
        revision: &str,
        path: &[String],
        recursive: bool,
        cursor: Option<&str>,
    ) -> Result<(Vec<Row>, Option<String>), Refusal> {
        let root = at(&self.repo.api(self.base), &["tree", revision]);
        let mut url = at(&root, &path.iter().map(String::as_str).collect::<Vec<_>>());
        url.query_pairs_mut()
            .append_pair("recursive", if recursive { "true" } else { "false" })
            .append_pair("expand", "false");
        if let Some(cursor) = cursor {
            url.query_pairs_mut().append_pair("cursor", cursor);
        }
        let (rows, headers) = self.read.json(&url)?;
        let next =
            next_query(&headers, &url, "cursor").filter(|next| Some(next.as_str()) != cursor);
        Ok((rows, next))
    }

    fn stat(&self, revision: &str) -> Result<Stat, Refusal> {
        let Some((_, parent)) = self.repo.path.split_last() else {
            let mut stat = Stat::dir();
            stat.revision = Some(revision.to_owned());
            stat.immutable = self.repo.immutable();
            return Ok(stat);
        };
        let path = self.repo.path.join("/");
        let mut cursor = None;
        for _ in 0..100 {
            let (rows, next) = self.page(revision, parent, false, cursor.as_deref())?;
            if let Some(row) = rows.into_iter().find(|row| row.path == path) {
                return row.stat(self.read, revision, self.repo.immutable());
            }
            if next.is_none() {
                return Err(self
                    .read
                    .refusal(RefusalKind::NotFound, "the repository path was not found"));
            }
            cursor = next;
        }
        Err(self.read.refusal(
            RefusalKind::TooLarge,
            "the repository exceeded the page limit",
        ))
    }

    fn list(&self, request: &ListRequest) -> Result<Listing, Refusal> {
        if request.max_entries == 0 {
            return Ok(Listing::default());
        }
        let bad_cursor = || {
            self.read
                .refusal(RefusalKind::RefusedPlace, "the tree cursor is invalid")
        };
        let (revision, offset, cursor) = if let Some(cursor) = request.cursor.as_deref() {
            let mut parts = cursor.splitn(3, ':');
            let revision = parts
                .next()
                .filter(|sha| git_oid(sha))
                .ok_or_else(bad_cursor)?;
            if self.repo.immutable()
                && !self
                    .repo
                    .reference
                    .as_deref()
                    .is_some_and(|sha| sha.eq_ignore_ascii_case(revision))
            {
                return Err(bad_cursor());
            }
            let offset = parts
                .next()
                .and_then(|offset| offset.parse::<usize>().ok())
                .ok_or_else(bad_cursor)?;
            let cursor = parts
                .next()
                .filter(|cursor| cursor.len() <= 4096)
                .ok_or_else(bad_cursor)?;
            (
                revision.to_owned(),
                offset,
                (!cursor.is_empty()).then_some(cursor),
            )
        } else {
            (self.repo.revision(self.read, self.base)?, 0, None)
        };
        let (rows, next) = self.page(&revision, &self.repo.path, request.recursive, cursor)?;
        let max = request.max_entries as usize;
        let continuation = if rows.len().saturating_sub(offset) > max {
            Some(format!(
                "{revision}:{}:{}",
                offset + max,
                cursor.unwrap_or_default()
            ))
        } else {
            next.map(|next| format!("{revision}:0:{next}"))
        };
        let prefix = self.repo.path.join("/");
        let mut entries = Vec::new();
        for row in rows.into_iter().skip(offset).take(max) {
            let relative = if prefix.is_empty() {
                Some(row.path.as_str())
            } else {
                row.path
                    .strip_prefix(&prefix)
                    .and_then(|tail| tail.strip_prefix('/'))
            };
            let Some(relative) = relative else { continue };
            if (!request.recursive && relative.contains('/'))
                || !relative.split('/').all(is_component)
            {
                continue;
            }
            let relative = relative.to_owned();
            let stat = row.stat(self.read, &revision, self.repo.immutable())?;
            let mut entry = ListEntry::new(relative, stat.kind);
            entry.stat = Some(stat);
            entries.push(entry);
        }
        let mut listing = Listing::of(entries);
        listing.next = continuation;
        Ok(listing)
    }

    fn open(&self, request: &OpenRequest) -> Result<Opened, Refusal> {
        if self.repo.path.is_empty() {
            let mut url = self.repo.api(self.base);
            if let Some(reference) = &self.repo.reference {
                url = at(&url, &["revision", reference]);
            }
            url.query_pairs_mut().append_pair("blobs", "true");
            return open_json(self.read, &url, request);
        }
        let revision = self.repo.revision(self.read, self.base)?;
        let stat = self.stat(&revision)?;
        if stat.kind != EntryKind::File {
            return Err(self
                .read
                .refusal(RefusalKind::NotFound, "the repository path is a directory"));
        }
        if stat.size.is_some_and(|bytes| bytes > request.max_bytes) {
            return Err(self
                .read
                .refusal(RefusalKind::TooLarge, "the file exceeds the byte limit"));
        }
        let mut delivery = Delivery::at(self.repo.locator(self.base, &revision).as_str());
        if let Some(locator) = &mut delivery.locator {
            locator.ranges = true;
        }
        Ok(Opened::new(stat, delivery))
    }
}

fn with_hub<T>(
    target: &Target,
    run: impl FnOnce(Hub<'_>) -> Result<T, Refusal>,
) -> Result<T, Refusal> {
    let repo = Repo::parse(&target.uri)?;
    let base = Url::parse(ORIGIN)
        .map_err(|_| Refusal::new(RefusalKind::BadReply, "invalid Hugging Face endpoint"))?;
    let read = Read::new(&canoa::network::current(), target)?;
    run(Hub {
        repo,
        read: &read,
        base: &base,
    })
}

impl ContentSourceProvider for HuggingFace {
    fn describe(&self) -> Result<ContentInfo, ProviderError> {
        let mut info = ContentInfo::new("huggingface", "Hugging Face Hub").serving(
            SchemeInfo::new(
                "hf",
                "Hugging Face",
                "hf://[datasets/|spaces/]owner/name[/path][?ref=REV] or hf://owner[?search=TEXT]",
            )
            .listing()
            .resolving()
            .ranging(),
        );
        info.endpoints = ENDPOINTS
            .iter()
            .map(|endpoint| (*endpoint).to_owned())
            .collect();
        Ok(info)
    }

    fn stat(&self, target: Target, _reach: &dyn HostReach) -> Result<StatAnswer, ProviderError> {
        Ok(
            match with_hub(&target, |hub| {
                hub.stat(&hub.repo.revision(hub.read, hub.base)?)
            }) {
                Ok(stat) => StatAnswer::found(stat),
                Err(why) => StatAnswer::refused(why),
            },
        )
    }

    fn list(
        &self,
        request: ListRequest,
        _reach: &dyn HostReach,
    ) -> Result<ListAnswer, ProviderError> {
        Ok(match with_hub(&request.target, |hub| hub.list(&request)) {
            Ok(listing) => ListAnswer::found(listing),
            Err(why) => ListAnswer::refused(why),
        })
    }

    fn open(
        &self,
        request: OpenRequest,
        _reach: &dyn HostReach,
    ) -> Result<OpenAnswer, ProviderError> {
        let base = Url::parse(ORIGIN).expect("Hugging Face endpoint");
        if let Some(index) = model_index(&base, &request.target.uri) {
            return Ok(
                match Read::new(&canoa::network::current(), &request.target)
                    .and_then(|read| open_json(&read, &index, &request))
                {
                    Ok(opened) => OpenAnswer::found(opened),
                    Err(why) => OpenAnswer::refused(why),
                },
            );
        }
        Ok(match with_hub(&request.target, |hub| hub.open(&request)) {
            Ok(opened) => OpenAnswer::found(opened),
            Err(why) => OpenAnswer::refused(why),
        })
    }

    fn resolve(
        &self,
        target: Target,
        _reach: &dyn HostReach,
    ) -> Result<ResolveAnswer, ProviderError> {
        Ok(
            match with_hub(&target, |hub| {
                let revision = hub.repo.revision(hub.read, hub.base)?;
                let bare = guamo::Uri::parse(&target.uri)
                    .map_err(|_| {
                        hub.read
                            .refusal(RefusalKind::RefusedPlace, "invalid hf URI")
                    })?
                    .without_query();
                Ok(Resolved::new(
                    format!("{}?ref={revision}", bare.as_str()),
                    revision,
                    true,
                ))
            }) {
                Ok(resolved) => ResolveAnswer::found(resolved),
                Err(why) => ResolveAnswer::refused(why),
            },
        )
    }
}

mod texts;

pub use texts::SPANISH;

#[cfg(test)]
mod tests;
