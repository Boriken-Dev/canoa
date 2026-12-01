//! Where OpenCode's releases are listed: its repository on GitHub, whose release listing gives a SHA-256 for every file. A tag
//! `v1.19.6` is the release `1.19.6`; a draft, a prerelease and any other tag are left out.

use canoa::content::{ContentHost, GenerateRequest};
use canoa::store::feed::{GithubFeed, MEASURED, published_by_tag};
use canoa::store::recipe::{Published, dotted_numbers};
use coqui_acp_api::guatiao::library::{Object, ProviderError};
use serde_json::Value;

/// The catalog generator id.
pub const SOURCE: &str = "opencode_releases";

/// The repository whose releases the default catalog lists.
pub const REPO: &str = "anomalyco/opencode";

/// The releases of OpenCode in a listing.
fn releases(listing: &Value) -> Vec<Published<3>> {
    published_by_tag(
        listing,
        |tag| tag.strip_prefix('v').map(str::to_owned),
        dotted_numbers::<3>,
    )
}

/// The archive of a release: a zip for Windows, a tarball for Linux.
fn file(_release: &Published<3>, os: &str, arch: &str) -> Option<String> {
    let arch = match arch {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        _ => return None,
    };
    match os {
        "windows" => Some(format!("opencode-windows-{arch}.zip")),
        "linux" => Some(format!("opencode-linux-{arch}.tar.gz")),
        _ => None,
    }
}

fn feed(repo: &str) -> GithubFeed<'_, 3> {
    GithubFeed {
        repo,
        listed: 30,
        releases,
        platforms: &MEASURED,
        file,
    }
}

/// The catalog of the releases in `listing`, which GitHub's releases API answered for the default repository.
///
/// # Errors
///
/// Why the listing offers no release.
pub fn catalog_of(
    listing: &Value,
) -> Result<canoa::store::catalog::ReleasesCatalog, ProviderError> {
    feed(REPO).catalog_of(listing)
}

fn generate(
    source: &str,
    request: &GenerateRequest,
    host: &Object<dyn ContentHost>,
) -> Result<String, ProviderError> {
    feed(REPO).generate(source, request, host)
}

canoa::catalog_generator!(
    /// OpenCode releases on GitHub, as a Canoa release catalog.
    OpenCodeReleases,
    "opencode_releases",
    "OpenCode releases on GitHub",
    "opencode",
    "github-release://[host/]owner/repo",
    settings = [],
    endpoints = [],
    keys = [],
    generate
);

#[cfg(test)]
#[path = "source_tests.rs"]
mod tests;
