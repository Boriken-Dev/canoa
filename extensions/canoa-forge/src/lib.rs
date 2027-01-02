//! GitHub, GitLab and Gitea repositories and GitHub releases as Canoa content sources.
#![forbid(unsafe_code)]

mod address;
mod releases;
mod repository;

use canoa::content::http::{Read, git_oid};
use canoa::content::{
    ContentInfo, ContentSourceProvider, Delivery, EntryKind, ListAnswer, ListRequest, OpenAnswer,
    OpenRequest, Opened, Refusal, RefusalKind, ResolveAnswer, Resolved, SchemeInfo, Stat,
    StatAnswer, Target,
};
use canoa::reach::HostReach;
use coqui_acp_api::guatiao::library::ProviderError;
use coqui_acp_api::guatiao::{Provider, Status};
use url::Url;

use address::Address;

/// The name Canoa registers the library under.
pub const LIBRARY: &str = "canoa-forge";

const ENDPOINTS: &[&str] = &[
    "https://raw.githubusercontent.com/",
    "https://github.com/",
    "https://release-assets.githubusercontent.com/",
    "https://objects.githubusercontent.com/",
    "https://gitlab.com/api/v4/projects/",
    "https://codeberg.org/api/v1/repos/",
];

/// The REST content provider for repository trees and release assets.
#[derive(Debug, Default, Clone, Copy, Provider)]
#[provider(ContentSourceProvider, id = "forge", crate = ::coqui_acp_api::guatiao)]
pub struct ForgeSource;

coqui_acp_api::guatiao::local_providers!(
    id = "canoa-forge",
    version = env!("CARGO_PKG_VERSION"),
    providers = [ForgeSource]
);

impl ContentSourceProvider for ForgeSource {
    fn describe(&self) -> Result<ContentInfo, ProviderError> {
        let mut info = ContentInfo::new("forge", "Git repositories and GitHub releases");
        info.endpoints = ENDPOINTS
            .iter()
            .map(|endpoint| (*endpoint).to_owned())
            .collect();
        for (scheme, title, grammar) in [
            (
                "github",
                "GitHub",
                "github://[host/]owner/repo[/path][?ref=REV]",
            ),
            (
                "gitlab",
                "GitLab",
                "gitlab://[host/]owner/repo[/path][?ref=REV]",
            ),
            (
                "gitea",
                "Gitea",
                "gitea://[host/]owner/repo[/path][?ref=REV]",
            ),
            (
                "repo",
                "Repository by host",
                "repo://host/owner/repo[/path][?ref=REV]",
            ),
            (
                "github-release",
                "GitHub release",
                "github-release://[host/]owner/repo[/TAG|/latest][/ASSET]",
            ),
        ] {
            info = info.serving(
                SchemeInfo::new(scheme, title, grammar)
                    .listing()
                    .resolving()
                    .ranging(),
            );
        }
        Ok(info)
    }

    fn stat(&self, target: Target, _reach: &dyn HostReach) -> Result<StatAnswer, ProviderError> {
        Ok(
            match with_address(&target, |read, address, releases| {
                if releases {
                    return releases::stat(read, address);
                }
                let revision = repository::revision(read, address)?;
                repository::file_stat(
                    read,
                    address,
                    &revision,
                    address.reference.as_deref().is_some_and(git_oid),
                )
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
        Ok(
            match with_address(&request.target, |read, address, releases| {
                if releases {
                    releases::list(read, address, &request)
                } else {
                    repository::list(read, address, &request)
                }
            }) {
                Ok(listing) => ListAnswer::found(listing),
                Err(why) => ListAnswer::refused(why),
            },
        )
    }

    fn open(
        &self,
        request: OpenRequest,
        _reach: &dyn HostReach,
    ) -> Result<OpenAnswer, ProviderError> {
        Ok(
            match with_address(&request.target, |read, address, releases| {
                if releases {
                    return releases::open(read, address, &request);
                }
                let revision = repository::revision(read, address)?;
                let stat = repository::file_stat(
                    read,
                    address,
                    &revision,
                    address.reference.as_deref().is_some_and(git_oid),
                )?;
                if stat.kind != EntryKind::File {
                    return Err(
                        read.refusal(RefusalKind::NotFound, "the repository path is a directory")
                    );
                }
                let url = repository::raw(read, address, &revision, &stat)?;
                let accept = if url.path().contains("/git/blobs/") {
                    "application/vnd.github.raw+json"
                } else {
                    "application/octet-stream"
                };
                deliver(read, &request, stat, &url, accept)
            }) {
                Ok(opened) => OpenAnswer::found(opened),
                Err(why) => OpenAnswer::refused(why),
            },
        )
    }

    fn resolve(
        &self,
        target: Target,
        _reach: &dyn HostReach,
    ) -> Result<ResolveAnswer, ProviderError> {
        if guamo::scheme_of(&target.uri)
            .is_some_and(|scheme| scheme.eq_ignore_ascii_case("github-release"))
            && Address::parse(&target).is_ok_and(|address| address.path.is_empty())
        {
            return Err(ProviderError::new(
                Status::GUATIAO_ERR_UNSUPPORTED,
                "a release listing has no single revision",
            ));
        }
        Ok(
            match with_address(&target, |read, address, releases| {
                if releases {
                    return releases::resolve(read, address, &target);
                }
                let revision = repository::revision(read, address)?;
                let bare = guamo::Uri::parse(&target.uri)
                    .map_err(|_| read.refusal(RefusalKind::RefusedPlace, "invalid forge URI"))?
                    .without_query();
                let uri = format!("{}?ref={revision}", bare.as_str());
                Ok(Resolved::new(uri, revision, true))
            }) {
                Ok(resolved) => ResolveAnswer::found(resolved),
                Err(why) => ResolveAnswer::refused(why),
            },
        )
    }
}

fn with_address<T>(
    target: &Target,
    run: impl FnOnce(&Read, &Address, bool) -> Result<T, Refusal>,
) -> Result<T, Refusal> {
    let address = Address::parse(target)?;
    let releases = guamo::scheme_of(&target.uri)
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("github-release"));
    if releases && address.path.len() > 2 {
        return Err(Refusal::new(
            RefusalKind::RefusedPlace,
            "a release URI names at most one tag and one asset",
        ));
    }
    let read = Read::new(&canoa::network::current(), target)?;
    run(&read, &address, releases)
}

fn deliver(
    read: &Read,
    request: &OpenRequest,
    mut stat: Stat,
    url: &Url,
    accept: &str,
) -> Result<Opened, Refusal> {
    if stat.size.is_some_and(|size| size > request.max_bytes) {
        return Err(read.refusal(RefusalKind::TooLarge, "the file exceeds the byte limit"));
    }
    if ENDPOINTS
        .iter()
        .any(|prefix| url.as_str().starts_with(prefix))
    {
        let mut delivery = Delivery::at(url.as_str());
        if let Some(locator) = &mut delivery.locator {
            locator.ranges = true;
        }
        return Ok(Opened::new(stat, delivery));
    }
    // A locator may only lead to an endpoint declared to the host.
    let limit = request.max_inline.min(request.max_bytes);
    let reply = read.get(url, accept, limit)?;
    stat.ranges = false;
    Ok(Opened::inline(stat, reply.body))
}

fn offset(read: &Read, cursor: Option<&str>) -> Result<usize, Refusal> {
    cursor.map_or(Ok(0), |cursor| cursor.parse().map_err(|_| bad_cursor(read)))
}

fn bad_cursor(read: &Read) -> Refusal {
    read.refusal(RefusalKind::RefusedPlace, "the listing cursor is invalid")
}

fn page_cursor<'a>(
    read: &Read,
    cursor: Option<&'a str>,
) -> Result<(Option<&'a str>, Option<&'a str>), Refusal> {
    cursor.map_or(Ok((None, None)), |cursor| {
        let (revision, cursor) = cursor.split_once(':').ok_or_else(|| bad_cursor(read))?;
        if !git_oid(revision) || cursor.is_empty() || cursor.len() > 2048 {
            return Err(bad_cursor(read));
        }
        Ok((Some(revision), Some(cursor)))
    })
}

fn page_revision(read: &Read, address: &Address, fixed: Option<&str>) -> Result<String, Refusal> {
    if let Some(fixed) = fixed {
        if address
            .reference
            .as_deref()
            .is_some_and(|revision| git_oid(revision) && !revision.eq_ignore_ascii_case(fixed))
        {
            return Err(bad_cursor(read));
        }
        return Ok(fixed.to_owned());
    }
    repository::revision(read, address)
}

mod texts;

pub use texts::SPANISH;

#[cfg(test)]
mod tests;
