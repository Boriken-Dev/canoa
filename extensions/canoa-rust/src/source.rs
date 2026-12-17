//! Where Rust's releases are listed: the Rust project's distribution folder, whose channel manifests (`channel-rust-stable.toml`,
//! `channel-rust-beta.toml` and `channel-rust-<version>.toml`) name, for each component and target, the archive and its SHA-256.
//! The catalog lists the release each channel is at, and each version the entry names, with the three components a working
//! compiler needs (`rustc`, `cargo` and the standard library of the target), each file checked against the manifest's digest.
//!
//! The manifest is read over TLS from the entry's source, and its digests are the ones the Rust project publishes for the files; the
//! manifest's own detached signature is not checked.

use alloc::collections::BTreeMap;

use canoa::content::{ContentHost, GenerateRequest};
use canoa::store::catalog::{
    CatalogFile, FileCheck, Release, ReleasePart, ReleasePlatform, ReleasesCatalog,
};
use canoa::store::feed::{MOST_DOCUMENT, platform_key};
use canoa::store::recipe::{hex_digest, pinned};
use coqui_acp_api::guatiao::library::{Object, ProviderError};
use coqui_acp_api::guatiao::{FromValue, Schema, ToValue};
use guatiao_intake::Form;
use serde::Deserialize;

/// The catalog generator id.
pub const SOURCE: &str = "rust_releases";

/// The channels, the default first.
pub const CHANNELS: [&str; 2] = ["stable", "beta"];

/// The distribution folder the Rust project serves its files from, which its manifests name their archives under.
pub const OFFICIAL: &str = "https://static.rust-lang.org/dist/";

/// The components a toolchain is made of, each unpacked on its own and merged into one folder at the end of the install.
pub const COMPONENTS: [&str; 3] = ["rustc", "cargo", "rust-std"];

/// The platforms Rust publishes builds for, with the target each is named by.
const TARGETS: [(&str, &str, &str); 6] = [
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
pub struct RustSettings {
    /// Versions to list besides the ones the channels are at, separated by spaces or commas: each is read from the manifest
    /// `channel-rust-<version>.toml` of the same folder.
    #[schema(section = "source", title = "More versions")]
    #[form(placeholder = "1.85.0")]
    pub versions: Option<String>,
}

impl RustSettings {
    /// The versions named, each a version a URL can carry.
    ///
    /// # Errors
    ///
    /// `GUATIAO_ERR_BAD_VALUE` for a word that is no version.
    pub fn named(&self) -> Result<Vec<String>, ProviderError> {
        let mut found: Vec<String> = Vec::new();
        for word in self
            .versions
            .as_deref()
            .unwrap_or_default()
            .split(|c: char| c.is_whitespace() || c == ',')
            .filter(|word| !word.is_empty())
        {
            let version = pinned(word)?;
            if !found.contains(&version) {
                found.push(version);
            }
        }
        Ok(found)
    }
}

/// A channel manifest, as far as the catalog reads it.
#[derive(Deserialize, Debug)]
pub struct Manifest {
    /// The packages, by component name.
    #[serde(default)]
    pkg: BTreeMap<String, Package>,
}

/// One component of a manifest.
#[derive(Deserialize, Debug)]
struct Package {
    /// The component's version, as `1.85.0 (4d91de4e4 2025-02-17)`.
    version: String,
    /// Its archives, by target.
    #[serde(default)]
    target: BTreeMap<String, Archive>,
}

/// The archive of one component for one target.
#[derive(Deserialize, Debug)]
struct Archive {
    #[serde(default)]
    available: bool,
    url: Option<String>,
    hash: Option<String>,
}

/// Reads a channel manifest.
///
/// # Errors
///
/// `GUATIAO_ERR_BAD_VALUE` when the text is no manifest.
pub fn parse_manifest(text: &str) -> Result<Manifest, ProviderError> {
    toml::from_str(text).map_err(|error| {
        canoa::status::bad_value(format!(
            "a channel manifest is not read: {}",
            error.message()
        ))
    })
}

impl Manifest {
    /// The version of the compiler this manifest holds, without the commit and date its `rustc --version` adds.
    ///
    /// # Errors
    ///
    /// `GUATIAO_ERR_UNSUPPORTED` when it holds no `rustc`, `GUATIAO_ERR_BAD_VALUE` for a version no URL can carry.
    pub fn version(&self) -> Result<String, ProviderError> {
        let package = self
            .pkg
            .get("rustc")
            .ok_or_else(|| canoa::status::unsupported("the manifest lists no rustc"))?;
        pinned(
            package
                .version
                .split_whitespace()
                .next()
                .unwrap_or_default(),
        )
    }

    /// The archive of `component` for `target`, when the manifest lists it as available with a SHA-256.
    fn archive(&self, component: &str, target: &str) -> Option<(&str, String)> {
        let archive = self.pkg.get(component)?.target.get(target)?;
        if !archive.available {
            return None;
        }
        let digest = hex_digest(archive.hash.as_deref()?.trim(), 64)?;
        Some((archive.url.as_deref()?, digest))
    }
}

/// The address `url` is at in the folder `origin` serves, when the manifest names it under the Rust project's own: a mirror's
/// manifest then lists the mirror's files. A url outside the project's folder is kept as it is.
fn rebased(origin: &str, url: &str) -> String {
    url.strip_prefix(OFFICIAL).map_or_else(
        || url.to_owned(),
        |rest| format!("{}/{rest}", origin.trim_end_matches('/')),
    )
}

/// The catalog of the releases `manifests` hold, each with the channel it is the head of, when it is. A version two manifests name is
/// listed once, with both channels.
///
/// # Errors
///
/// `GUATIAO_ERR_UNSUPPORTED` when a manifest lists the components for none of the platforms.
pub fn catalog_of(
    origin: &str,
    manifests: &[(Option<&str>, Manifest)],
) -> Result<ReleasesCatalog, ProviderError> {
    let mut channels = BTreeMap::new();
    let mut releases: Vec<Release> = Vec::new();
    for (channel, manifest) in manifests {
        let version = manifest.version()?;
        if let Some(channel) = channel {
            channels.insert((*channel).to_owned(), version.clone());
        }
        if let Some(have) = releases.iter_mut().find(|each| each.version == version) {
            if let Some(channel) = channel
                && !have.channels.iter().any(|each| each == channel)
            {
                have.channels.push((*channel).to_owned());
            }
            continue;
        }
        let mut release = Release::new(version.clone());
        release.channels = channel.iter().map(|each| (*each).to_owned()).collect();
        for (os, arch, target) in TARGETS {
            let parts: Option<Vec<ReleasePart>> = COMPONENTS
                .iter()
                .map(|component| {
                    let (url, digest) = manifest.archive(component, target)?;
                    let file_name = url.rsplit('/').next().filter(|name| !name.is_empty())?;
                    let file = CatalogFile::new(rebased(origin, url), file_name)
                        .checked(FileCheck::Sha256(digest));
                    Some(ReleasePart::new(file, file_name))
                })
                .collect();
            if let Some(parts) = parts {
                release
                    .platforms
                    .insert(platform_key(os, arch), ReleasePlatform::new(None, parts));
            }
        }
        if release.platforms.is_empty() {
            return Err(canoa::status::unsupported(format!(
                "the manifest of Rust {version} lists no platform with a compiler, cargo and a standard library"
            )));
        }
        releases.push(release);
    }
    Ok(ReleasesCatalog::new(channels, releases))
}

/// The catalog of what the folder `origin` lists: the manifest of each channel, and of each version in `versions`, read with `read`.
///
/// # Errors
///
/// What `read` fails with, or `GUATIAO_ERR_BAD_VALUE` for a manifest that is not one.
pub fn read_catalog(
    origin: &str,
    versions: &[String],
    read: impl Fn(&str, u64) -> Result<String, ProviderError>,
) -> Result<ReleasesCatalog, ProviderError> {
    let origin = origin.trim_end_matches('/');
    let mut manifests = Vec::new();
    for channel in CHANNELS {
        let text = read(
            &format!("{origin}/channel-rust-{channel}.toml"),
            MOST_DOCUMENT,
        )?;
        manifests.push((Some(channel), parse_manifest(&text)?));
    }
    for version in versions {
        let text = read(
            &format!("{origin}/channel-rust-{version}.toml"),
            MOST_DOCUMENT,
        )?;
        manifests.push((None, parse_manifest(&text)?));
    }
    catalog_of(origin, &manifests)
}

/// Read the channel manifests of the folder `origin` through the content registry.
///
/// # Errors
///
/// The content is unavailable or a manifest is not one.
pub fn content_catalog(
    origin: &str,
    versions: &[String],
    host: &Object<dyn ContentHost>,
) -> Result<ReleasesCatalog, ProviderError> {
    read_catalog(origin, versions, |uri, max| host.open_text(uri, max))
}

fn generate(
    source: &str,
    request: &GenerateRequest,
    host: &Object<dyn ContentHost>,
) -> Result<String, ProviderError> {
    let settings: RustSettings = request.fields().map_err(canoa::status::bad_value)?;
    Ok(content_catalog(source, &settings.named()?, host)?.to_json())
}

canoa::catalog_generator!(
    /// Rust's releases from the Rust project's distribution folder, as a catalog of the Rust program.
    RustReleases,
    "rust_releases",
    "Rust releases from the Rust project",
    "rust",
    "https://host/dist/",
    settings = [RustSettings],
    endpoints = [],
    keys = [],
    generate
);

#[cfg(test)]
#[path = "source_tests.rs"]
mod tests;
