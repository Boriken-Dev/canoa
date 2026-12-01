//! Where PowerShell's releases are listed: Microsoft's repository on GitHub, whose release listing gives a SHA-256 for every file.
//! A tag `v7.7.0` is the release `7.7.0`; a draft, a prerelease (`v7.7.0-rc.1`) and any other tag are left out.

use canoa::content::{ContentHost, GenerateRequest};
use canoa::store::feed::{GithubFeed, MEASURED, published_by_tag};
use canoa::store::recipe::{Published, dotted_numbers};
use coqui_acp_api::guatiao::library::{Object, ProviderError};
use serde_json::Value;

/// The catalog generator id.
pub const SOURCE: &str = "powershell_releases";

/// The repository whose releases the default catalog lists.
pub const REPO: &str = "PowerShell/PowerShell";

/// The releases of PowerShell in a listing.
fn releases(listing: &Value) -> Vec<Published<3>> {
    published_by_tag(
        listing,
        |tag| tag.strip_prefix('v').map(str::to_owned),
        dotted_numbers::<3>,
    )
}

/// The file of a release for `os` and `arch`: the Windows zip is spelled `PowerShell-`, the Linux archive `powershell-`.
fn file(release: &Published<3>, os: &str, arch: &str) -> Option<String> {
    let arch = match arch {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        _ => return None,
    };
    match os {
        "windows" => Some(format!("PowerShell-{}-win-{arch}.zip", release.version)),
        "linux" => Some(format!(
            "powershell-{}-linux-{arch}.tar.gz",
            release.version
        )),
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
    /// PowerShell releases on GitHub, as a Canoa release catalog.
    PowerShellReleases,
    "powershell_releases",
    "PowerShell releases on GitHub",
    "powershell",
    "github-release://[host/]owner/repo",
    settings = [],
    endpoints = [],
    keys = [],
    generate
);

#[cfg(test)]
#[path = "source_tests.rs"]
mod tests;
