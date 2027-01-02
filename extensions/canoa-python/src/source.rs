//! The standalone CPython builds Astral publishes on GitHub. Each archive needs a published SHA-256, either in the release
//! listing or in a checksum asset. The newest final version of each minor series is that series' channel.

use alloc::collections::BTreeMap;

use canoa::content::{ContentHost, GenerateRequest, is_component};
use canoa::store::catalog::{
    CatalogFile, FileCheck, Release, ReleasePart, ReleasePlatform, ReleasesCatalog,
};
use canoa::store::feed::{compare_versions, platform_key};
use canoa::store::recipe::{github_assets, hex_digest, sha256_from_sums};
use coqui_acp_api::guatiao::library::{Object, ProviderError};
use coqui_acp_api::guatiao::{FromValue, Schema, ToValue};
use guatiao_intake::Form;
use serde_json::Value;

/// The catalog generator id.
pub const SOURCE: &str = "python_releases";

const REPO: &str = "github-release://astral-sh/python-build-standalone";
const SUMS: &str = "SHA256SUMS";

/// The minor releases offered as channels, the first being the default.
pub const CHANNELS: [&str; 4] = ["3.13", "3.14", "3.12", "3.11"];

/// The platforms the builds are published for, with the triple the publisher names each by.
const TRIPLES: [(&str, &str, &str); 6] = [
    ("windows", "x86_64", "x86_64-pc-windows-msvc"),
    ("windows", "aarch64", "aarch64-pc-windows-msvc"),
    ("linux", "x86_64", "x86_64-unknown-linux-gnu"),
    ("linux", "aarch64", "aarch64-unknown-linux-gnu"),
    ("macos", "x86_64", "x86_64-apple-darwin"),
    ("macos", "aarch64", "aarch64-apple-darwin"),
];

/// What the source asks for.
#[derive(ToValue, FromValue, Schema, Form, Debug, Clone, Default, PartialEq, Eq)]
#[form(section(id = "source", label = "Releases"))]
#[non_exhaustive]
pub struct PythonSettings {
    /// The releases page the builds are listed and served from: empty is the Astral project's.
    #[schema(section = "source", title = "Address")]
    #[form(placeholder = "https://github.com/astral-sh/python-build-standalone/releases")]
    pub origin: Option<String>,
}

fn final_version(version: &str) -> bool {
    let parts: Vec<&str> = version.split('.').collect();
    parts.len() == 3 && parts.iter().all(|part| part.parse::<u64>().is_ok())
}

/// The version and build date of a final install-only archive for this platform.
fn build<'a>(name: &'a str, suffix: &str) -> Option<(&'a str, &'a str)> {
    let (version, tag) = name
        .strip_prefix("cpython-")?
        .strip_suffix(suffix)?
        .split_once('+')?;
    (final_version(version) && !tag.is_empty() && tag.bytes().all(|byte| byte.is_ascii_digit()))
        .then_some((version, tag))
}

/// The catalog of the builds the digest list `sums` of the release folder `origin` names.
///
/// # Errors
///
/// `GUATIAO_ERR_UNSUPPORTED` when the list names no final build.
pub fn catalog_of(origin: &str, sums: &str) -> Result<ReleasesCatalog, ProviderError> {
    let names: Vec<_> = sums
        .lines()
        .filter_map(|line| line.split_whitespace().last())
        .map(|name| name.trim_start_matches('*'))
        .collect();
    catalog_with(
        &names,
        |tag, name| Ok(download(origin, tag, name)),
        |name| sha256_from_sums(sums, name),
    )
}

/// The catalog of the archives whose SHA-256 is in a GitHub release document.
///
/// # Errors
///
/// The document has no valid tag or names no final build with a SHA-256.
pub fn catalog_from_release(
    origin: &str,
    listing: &Value,
) -> Result<ReleasesCatalog, ProviderError> {
    let tag = release_tag(listing)?;
    catalog_release(
        listing,
        |_, name| Ok(download(origin, tag, name)),
        |_, _| None,
    )
}

fn download(origin: &str, tag: &str, name: &str) -> String {
    format!("{origin}/download/{tag}/{}", name.replace('+', "%2B"))
}

fn release_tag(listing: &Value) -> Result<&str, ProviderError> {
    listing["tag_name"]
        .as_str()
        .filter(|tag| is_component(tag))
        .ok_or_else(|| canoa::status::bad_value("the Python release has no valid tag"))
}

fn catalog_release(
    listing: &Value,
    uri: impl Fn(&str, &str) -> Result<String, ProviderError>,
    read_checksum: impl Fn(&str, u64) -> Option<String>,
) -> Result<ReleasesCatalog, ProviderError> {
    let names: Vec<_> = listing["assets"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|asset| asset["name"].as_str())
        .collect();
    let digests: BTreeMap<_, _> = github_assets(listing).into_iter().collect();
    let mut sums = None;
    let sums_file = names.contains(&SUMS).then_some(SUMS);
    catalog_with(&names, uri, |name| {
        if let Some(digest) = digests.get(name) {
            return Some(digest.clone());
        }
        let sidecar = format!("{name}.sha256");
        if names.contains(&sidecar.as_str())
            && let Some(text) = read_checksum(&sidecar, 4 << 10)
            && let Some(digest) =
                hex_digest(text.trim(), 64).or_else(|| sha256_from_sums(&text, name))
        {
            return Some(digest);
        }
        sums.get_or_insert_with(|| sums_file.and_then(|file| read_checksum(file, 4 << 20)))
            .as_deref()
            .and_then(|text| sha256_from_sums(text, name))
    })
}

fn catalog_with(
    names: &[&str],
    uri: impl Fn(&str, &str) -> Result<String, ProviderError>,
    mut digest_of: impl FnMut(&str) -> Option<String>,
) -> Result<ReleasesCatalog, ProviderError> {
    let mut releases: BTreeMap<String, Release> = BTreeMap::new();
    for (os, arch, triple) in TRIPLES {
        let suffix = format!("-{triple}-install_only.tar.gz");
        for name in names {
            let Some((version, tag)) = build(name, &suffix) else {
                continue;
            };
            let Some(digest) = digest_of(name) else {
                continue;
            };
            let file = CatalogFile::new(uri(tag, name)?, *name).checked(FileCheck::Sha256(digest));
            releases
                .entry(version.to_owned())
                .or_insert_with(|| Release::new(version))
                .platforms
                .insert(
                    platform_key(os, arch),
                    ReleasePlatform::new(None, vec![ReleasePart::new(file, *name)]),
                );
        }
    }
    let mut releases: Vec<Release> = releases.into_values().collect();
    releases.sort_by(|a, b| compare_versions(&b.version, &a.version));
    if releases.is_empty() {
        return Err(canoa::status::unsupported(
            "the Python release names no final build with a published SHA-256",
        ));
    }
    let mut channels = BTreeMap::new();
    for channel in CHANNELS {
        let newest = releases
            .iter_mut()
            .find(|release| release.version.starts_with(&format!("{channel}.")));
        if let Some(release) = newest {
            release.channels.push(channel.to_owned());
            channels.insert(channel.to_owned(), release.version.clone());
        }
    }
    Ok(ReleasesCatalog::new(channels, releases))
}

fn generate(
    source: &str,
    request: &GenerateRequest,
    host: &Object<dyn ContentHost>,
) -> Result<String, ProviderError> {
    let source = source.trim_end_matches('/');
    let parsed = guamo::Uri::parse(source).ok();
    let (repo_uri, requested_tag) = parsed
        .as_ref()
        .filter(|uri| {
            uri.scheme().eq_ignore_ascii_case("github-release")
                && uri.authority().is_some_and(|a| !a.is_empty())
                && uri.components().count() >= 2
        })
        .and_then(|uri| Some((uri.parent()?, uri.name()?.as_str())))
        .ok_or_else(|| {
            canoa::status::bad_value("name a GitHub repository's release or latest tag")
        })?;
    let repo = repo_uri.as_str();
    let pin = request
        .pin
        .as_deref()
        .filter(|pin| !pin.starts_with("sha256:"));
    let pinned = pin.map(|tag| host.child(repo, tag)).transpose()?;
    let uri = pinned.as_deref().unwrap_or(source);
    // The release document includes all assets, while a directory listing only returns the first page.
    let text = host.open_json(uri, 8 << 20)?;
    let listing: Value = serde_json::from_str(&text)
        .map_err(|_| canoa::status::bad_value("the Python release is not JSON"))?;
    let tag = release_tag(&listing)?;
    let requested_tag = pin.unwrap_or(requested_tag);
    if requested_tag != "latest" && tag != requested_tag {
        return Err(canoa::status::bad_value(
            "the Python release has a different tag",
        ));
    }
    let fixed = host.child(repo, tag)?;
    // The default repository is in the generator's endpoints. A custom source may only grant access to its own subtree.
    let checksum_base = if repo == REPO { &fixed } else { uri };
    catalog_release(
        &listing,
        |_, name| host.child(&fixed, name),
        |name, limit| {
            let uri = host.child(checksum_base, name).ok()?;
            host.open_text(&uri, limit).ok()
        },
    )
    .map(|catalog| catalog.to_json())
}

canoa::catalog_generator!(
    /// Python's standalone builds on GitHub, as a catalog of the Python program.
    PythonReleases,
    "python_releases",
    "Python builds from the Astral project",
    "python",
    "github-release://[host/]owner/repo/TAG",
    settings = [],
    endpoints = ["github-release://astral-sh/python-build-standalone/"],
    keys = [],
    generate
);

#[cfg(test)]
#[path = "source_tests.rs"]
mod tests;
