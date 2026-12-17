//! Rust for Canoa: `rust_store`, the Rust project's own compiler, Cargo and standard library, each archive checked against the
//! SHA-256 its channel manifest lists and merged into one user-owned toolchain folder. Nothing runs `rustup`, and nothing is
//! written outside the Store's folder.
#![forbid(unsafe_code)]
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "files and paths are std's"
)]

extern crate alloc;

use alloc::collections::BTreeMap;
use alloc::string::String;
use std::path::Path;

use canoa::status::internal;
use canoa::store::catalog::RELEASES_FORMAT;
use canoa::store::extension::{CatalogWords, DefaultCatalog};
use canoa::store::recipe::{Finish, Recipe, Release, UnpackStep, dotted, path_has};
use canoa::store::{MANAGER_UNKNOWN, Platform, StoreInfo, Updatable};
use canoa::store_provider;
use coqui_acp_api::guatiao::library::ProviderError;

/// The name this crate's library is registered under.
pub const LIBRARY: &str = "canoa-rust";

/// The origin the Rust project's files and manifests are served from.
pub const RUST_ORIGIN: &str = source::OFFICIAL;

store_provider!(
    /// The Rust store.
    RustStore,
    RustRecipe,
    "rust_store"
);

// What this crate offers as a library the host links: handed to `Registry::register_local`, the same way a loaded library is read.
coqui_acp_api::guatiao::local_providers!(
    id = "canoa-rust",
    version = env!("CARGO_PKG_VERSION"),
    providers = [RustStore, RustReleases]
);

mod source;

pub use source::{
    CHANNELS, COMPONENTS, Manifest, OFFICIAL, RustReleases, RustSettings, SOURCE, catalog_of,
    content_catalog, parse_manifest, read_catalog,
};

/// The folder, in a version's, that the components are merged into and the toolchain runs from.
const TOOLCHAIN: &str = "toolchain";

/// The folder the unpacked components wait in until they are merged.
const PARTS: &str = "components";

/// Rust: the compiler, Cargo and the standard library of the platform.
#[derive(Debug, Default, Clone, Copy)]
pub struct RustRecipe;

impl Recipe for RustRecipe {
    fn info(&self) -> StoreInfo {
        let mut info = StoreInfo::new("rust", "Rust", "The Rust Project");
        info.homepage = Some("https://www.rust-lang.org".to_owned());
        info.summary = Some(
            "A Rust toolchain of your own: the compiler and Cargo, put in a folder only you own, with no rustup and nothing outside it.".to_owned(),
        );
        info.icon = Some("crucible".to_owned());
        info.commands = ["rustc", "cargo", "rustdoc"].map(str::to_owned).into();
        info.platforms = ["windows", "linux", "macos"]
            .into_iter()
            .flat_map(|os| ["x86_64", "aarch64"].map(|arch| Platform::new(os, arch)))
            .collect();
        info.channels = CHANNELS.map(str::to_owned).to_vec();
        info.endpoints = vec![RUST_ORIGIN.to_owned()];
        info.services = ["https://index.crates.io/", "https://static.crates.io/"]
            .map(str::to_owned)
            .into();
        info.catalogs = Some(
            CatalogWords::new("source", "sources", "releases")
                .in_format(RELEASES_FORMAT)
                .registering([DefaultCatalog::generated("rustlang", SOURCE, RUST_ORIGIN)]),
        );
        info
    }

    fn names(&self) -> &'static [&'static str] {
        &["rustc"]
    }

    fn dirs(&self) -> &'static [&'static str] {
        &["~/.cargo/bin"]
    }

    fn version_args(&self) -> &'static [&'static str] {
        &["--version"]
    }

    fn parse_version(&self, line: &str) -> Option<String> {
        line.trim().strip_prefix("rustc ").and_then(dotted)
    }

    fn classify(&self, path: &str) -> (&'static str, Updatable) {
        let elsewhere = |how: &str| Updatable::Elsewhere {
            how: how.to_owned(),
        };
        if path_has(path, ".cargo/bin") || path_has(path, ".rustup") {
            (MANAGER_UNKNOWN, elsewhere("rustup update"))
        } else if path_has(path, "homebrew") || path_has(path, "cellar") {
            (MANAGER_UNKNOWN, elsewhere("brew upgrade rust"))
        } else {
            (
                MANAGER_UNKNOWN,
                Updatable::No {
                    why: "its origin is not known".to_owned(),
                },
            )
        }
    }

    fn launch_environment(&self) -> BTreeMap<String, String> {
        BTreeMap::new()
    }

    fn adjust(&self, mut release: Release, platform: &Platform) -> Result<Release, ProviderError> {
        for part in &mut release.parts {
            let component = COMPONENTS
                .iter()
                .find(|component| {
                    part.path
                        .strip_prefix(*component)
                        .is_some_and(|rest| rest.starts_with('-'))
                })
                .ok_or_else(|| internal(format!("{} is no component of a toolchain", part.path)))?;
            part.path = format!("{component}-archive");
            part.unpack = Some(UnpackStep::new(
                "tar.gz",
                format!("{PARTS}/{component}"),
                1,
                true,
            ));
        }
        release.launch = if platform.os == "windows" {
            format!("{TOOLCHAIN}/bin/rustc.exe")
        } else {
            format!("{TOOLCHAIN}/bin/rustc")
        };
        release.notices.push(format!(
            "Rust {} is checked against the SHA-256 the Rust project's channel manifest lists for each of its three archives. The manifest's own signature is not checked.",
            release.version
        ));
        release.notices.push(
            "Compiling also needs a linker this toolchain does not carry: the Visual Studio C++ build tools on Windows, a C compiler on Linux, the Xcode command line tools on macOS."
                .to_owned(),
        );
        release.steps.push(
            "Merge the compiler, Cargo and the standard library into one toolchain folder"
                .to_owned(),
        );
        Ok(release)
    }

    fn finish(&self, finish: &Finish<'_>) -> Result<(), ProviderError> {
        merge_components(Path::new(finish.staging))
    }
}

/// Merges the components unpacked in `staging` into its one toolchain folder and removes what they were unpacked into.
///
/// # Errors
///
/// `GUATIAO_ERR_INTERNAL` when a component is missing or lists what it does not hold, or two components hold the same file.
pub fn merge_components(staging: &Path) -> Result<(), ProviderError> {
    let parts = staging.join(PARTS);
    let toolchain = staging.join(TOOLCHAIN);
    std::fs::create_dir_all(&toolchain)
        .map_err(|error| internal(format!("{}: {error}", toolchain.display())))?;
    for component in COMPONENTS {
        let from = parts.join(component);
        // An archive names the folders it holds in its `components` file: `rustc`, `cargo`, `rust-std-<target>`.
        let names = std::fs::read_to_string(from.join("components"))
            .map_err(|error| internal(format!("{component}: {error}")))?;
        for name in names.lines().map(str::trim).filter(|name| !name.is_empty()) {
            merge(&from.join(name), &toolchain)?;
        }
    }
    std::fs::remove_dir_all(&parts)
        .map_err(|error| internal(format!("{}: {error}", parts.display())))
}

/// Moves what the folder `from` holds into `into`, joining the folders both have. A file both hold is refused: the components of one
/// release do not overlap, so one that does is not the release that was checked.
fn merge(from: &Path, into: &Path) -> Result<(), ProviderError> {
    let failed =
        |path: &Path, error: &std::io::Error| internal(format!("{}: {error}", path.display()));
    std::fs::create_dir_all(into).map_err(|error| failed(into, &error))?;
    for entry in std::fs::read_dir(from).map_err(|error| failed(from, &error))? {
        let entry = entry.map_err(|error| failed(from, &error))?;
        let source = entry.path();
        let target = into.join(entry.file_name());
        let is_dir = entry
            .file_type()
            .map_err(|error| failed(&source, &error))?
            .is_dir();
        if is_dir {
            merge(&source, &target)?;
        } else if target.exists() {
            return Err(internal(format!(
                "{} is in two components of the toolchain",
                target.display()
            )));
        } else {
            std::fs::rename(&source, &target).map_err(|error| failed(&source, &error))?;
        }
    }
    Ok(())
}

mod texts;

pub use texts::SPANISH;

#[cfg(test)]
#[path = "lib_tests.rs"]
mod tests;
