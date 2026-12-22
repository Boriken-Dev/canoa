//! Script packages an installed overlay carries, offered at the package digest in the host configuration.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "provider loading and filesystem paths are std's"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use coqui_acp_api::guatiao::library::{Placement, Registry, Role, Verify};
use coqui_aos::{OverlayTree, TreeDigest, TreeEntry, valid_overlay_name, valid_relative_path};
use serde::Serialize;

use crate::config::{Config, ImportSearch, Origin, Settings};
use crate::profile::{
    commands,
    hosted::{installed_overlay_digest, overlay_os, read_overlay_tree, same_digest},
    needs, prepare,
};

const PREFIX: &str = "canoa/extensions/";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct PackageInfo {
    pub name: String,
    pub runtime: String,
    pub kinds: Vec<String>,
    pub digest: String,
}

pub(crate) struct Package {
    name: String,
    source: Option<Source>,
    digest: TreeDigest,
}

struct Source {
    runtime: String,
    kinds: Vec<String>,
    manifests: Vec<String>,
}

impl Package {
    pub(crate) fn info(&self) -> Option<PackageInfo> {
        let source = self.source.as_ref()?;
        Some(PackageInfo {
            name: self.name.clone(),
            runtime: source.runtime.clone(),
            kinds: source.kinds.clone(),
            digest: self.digest.digest.to_string(),
        })
    }
}

/// Inspects the same bytes for the Store preview and for loading. Reading a manifest runs no provider code.
pub(crate) fn packages(tree: &OverlayTree) -> Vec<Package> {
    let mut folders = BTreeMap::<&str, BTreeMap<&str, &[u8]>>::new();
    for path in tree.paths() {
        if let Some((name, member)) = path.strip_prefix(PREFIX).and_then(|p| p.split_once('/'))
            && valid_overlay_name(name)
            && valid_relative_path(member)
            && let Some(bytes) = tree.bytes(path)
        {
            folders.entry(name).or_default().insert(member, bytes);
        }
    }
    folders
        .into_iter()
        .filter_map(|(name, files)| package(name, &files))
        .collect()
}

fn manifest_name(path: &str) -> bool {
    if path.contains('/') {
        return false;
    }
    let Some((stem, version)) = path.rsplit_once(".guatiao") else {
        return false;
    };
    !stem.is_empty()
        && (version.is_empty()
            || version.strip_prefix('.').is_some_and(|version| {
                version.split('.').count() <= 2
                    && version.split('.').all(|part| part.parse::<u32>().is_ok())
            }))
}

/// The fields of a script package's manifest that the host reads.
#[derive(serde::Deserialize)]
struct Manifest {
    #[serde(rename = "type")]
    runtime: String,
    paths: Option<Vec<String>>,
    kinds: Option<Vec<String>>,
}

fn source(files: &BTreeMap<&str, &[u8]>) -> Option<Source> {
    let mut runtimes = BTreeSet::new();
    let mut manifests = Vec::new();
    let mut kinds = BTreeSet::new();
    for (&path, &bytes) in files.iter().filter(|(path, _)| manifest_name(path)) {
        let manifest: Manifest =
            crate::format::read(bytes, anycfg::Options::new().name("manifest.cfg"))
                .ok()
                .and_then(|value| guatiao_serde::adapt::from_value(&value).ok())?;
        if !matches!(manifest.runtime.as_str(), "js" | "python") {
            return None;
        }
        if !manifest
            .paths
            .iter()
            .flatten()
            .all(|path| path == "." || valid_relative_path(path))
        {
            return None;
        }
        runtimes.insert(manifest.runtime);
        manifests.push(path.to_owned());
        kinds.extend(manifest.kinds.into_iter().flatten());
    }
    if runtimes.len() != 1 {
        return None;
    }
    Some(Source {
        runtime: runtimes.into_iter().next()?,
        kinds: kinds.into_iter().collect(),
        manifests,
    })
}

fn package(name: &str, files: &BTreeMap<&str, &[u8]>) -> Option<Package> {
    let entries: Vec<_> = files
        .iter()
        .map(|(path, bytes)| {
            (
                path.split('/').map(str::as_bytes).collect::<Vec<_>>(),
                TreeEntry::File(bytes.to_vec()),
            )
        })
        .collect();
    let digest =
        coqui_aos::digest_entries(entries.iter().map(|(path, entry)| (path.clone(), entry)))
            .ok()?;
    Some(Package {
        name: name.to_owned(),
        source: source(files),
        digest,
    })
}

/// The origin key keeps an overlay's providers apart from those of configured entries.
pub(crate) fn identity(origin: &str) -> Option<&str> {
    origin
        .strip_prefix("overlay:")
        .and_then(|rest| rest.split_once('/'))
        .map(|(overlay, _)| overlay)
}

pub(crate) fn launchers(config: &Config, origin: &str) -> Option<PathBuf> {
    Some(
        prepare::Home::new(config.local_profiles.directory.join("overlays"))
            .commands(identity(origin)?),
    )
}

pub(crate) fn open(config: &Config) -> Vec<(String, Arc<Registry>)> {
    let store = config.local_profiles.directory.join("overlays");
    let mut opened = Vec::new();
    for (overlay, allowed) in &config.allow_extensions {
        let root = store.join(overlay);
        let result = (|| {
            let installed = installed_overlay_digest(&store, overlay)
                .ok_or_else(|| "it has no install record".to_owned())?;
            let (tree, digest) = read_overlay_tree(&root)?;
            let intact = same_digest(&digest.digest.to_string(), &installed);
            let packages = packages(&tree);
            if !packages
                .iter()
                .any(|each| same_digest(&each.digest.digest.to_string(), allowed))
            {
                for each in &packages {
                    tracing::info!(
                        overlay,
                        extension = each.name,
                        allowed_digest = allowed,
                        found_digest = %each.digest.digest,
                        "overlay extension digest changed. Allow it again to load it"
                    );
                }
            }
            for package in packages {
                if !same_digest(&package.digest.digest.to_string(), allowed) {
                    continue;
                }
                if !intact {
                    return Err(
                        "its installed files differ from the install record. Sync the overlay"
                            .to_owned(),
                    );
                }
                let name = format!("overlay:{overlay}/{}", package.name);
                // The package is opened once per process at its digest: another reader of canoa.cfg gets the same registry.
                let digest = package.digest.digest.to_string();
                let registry = crate::generation::open_package(
                    &format!("{name}@{}", root.display()),
                    &digest,
                    || open_package(config, &root, package),
                )?;
                if let Ok(read) = coqui_aos::read_overlay(&tree, &coqui_aos::Settings::default()) {
                    let declared = commands::declared(&read.manifest, overlay_os());
                    let dir = prepare::Home::new(&store).commands(overlay);
                    if !declared.is_empty() || dir.is_dir() {
                        let runtimes = if declared.is_empty() {
                            Vec::new()
                        } else {
                            crate::sources::program_dirs()
                        };
                        let finder = needs::Finder::new(&|key| std::env::var(key).ok(), &runtimes);
                        for (command, result) in
                            commands::expose(&dir, &root, &declared, &finder, cfg!(windows))
                        {
                            if let Err(why) = result {
                                tracing::warn!(
                                    overlay,
                                    command = command.name,
                                    "overlay command is not exposed: {why}"
                                );
                            }
                        }
                    }
                }
                opened.push((name, registry));
            }
            Ok::<_, String>(())
        })();
        if let Err(why) = result {
            tracing::warn!(overlay, "overlay extension is not loaded: {why}");
        }
    }
    opened
}

fn open_package(config: &Config, overlay: &Path, package: Package) -> Result<Registry, String> {
    let Some(source) = package.source else {
        return Err(
            "the package needs manifests for one runtime with paths inside the package".to_owned(),
        );
    };
    let folder = overlay.join(PREFIX).join(&package.name);
    let manifests = source
        .manifests
        .iter()
        .map(|path| folder.join(path))
        .collect::<Vec<_>>();
    let (file, mut settings, import_search) = if source.runtime == "js" {
        (
            PathBuf::from(crate::provider::BUNDLED_JS),
            serde_json::Map::new(),
            ImportSearch::Library,
        )
    } else {
        let Some(Origin::Source {
            file,
            settings,
            import_search,
            ..
        }) = &config.overlay_python
        else {
            return Err("a Python package needs [host.overlay_python]".to_owned());
        };
        (file.clone(), settings.to_json(), *import_search)
    };
    settings.remove("dirs");
    settings.insert(
        "manifests".to_owned(),
        serde_json::to_value(&manifests).map_err(|error| error.to_string())?,
    );
    let mut trusted = vec![crate::descriptions::file()?];
    // typed-boundary: free-form the source's settings are the provider's own table
    if let Some(kinds) = settings.get("kinds").and_then(serde_json::Value::as_array) {
        trusted.extend(
            kinds
                .iter()
                .filter_map(serde_json::Value::as_str)
                .map(PathBuf::from),
        );
    }
    let origin = Origin::Source {
        file,
        settings: Settings::from_json(&settings)?,
        import_search,
        import_search_named: true,
    };
    let mut registry = Registry::new(canoa::brand::PROGRAM, env!("CARGO_PKG_VERSION"));
    // The source checks each script again at the read that supplies its bytes to the engine.
    let canonical = folder.canonicalize().map_err(|error| error.to_string())?;
    let placement = if cfg!(any(windows, target_os = "linux")) {
        Placement::Held
    } else {
        Placement::Copy(crate::scripts::root().join("source-copies"))
    };
    registry
        .set_verify(Some(Verify::new(placement, move |checked| {
            if checked.role != Role::File || trusted.iter().any(|path| path == checked.path) {
                return Ok(());
            }
            let relative = checked
                .path
                .strip_prefix(&folder)
                .or_else(|_| checked.path.strip_prefix(&canonical));
            if let Ok(relative) = relative {
                let path = relative.to_string_lossy().replace('\\', "/");
                if package
                    .digest
                    .files
                    .get(&path)
                    .is_some_and(|digest| digest.bytes() == checked.sha256)
                {
                    return Ok(());
                }
            }
            Err("the file is outside the allowed package or its bytes changed".to_owned())
        })))
        .map_err(|error| error.to_string())?;
    crate::provider::open_script_package(&mut registry, &origin)
        .map_err(|error| error.to_string())?;
    Ok(registry)
}
