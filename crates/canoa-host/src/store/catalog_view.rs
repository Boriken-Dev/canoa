//! What the control channel says of a catalog read in one of the host's formats: its items (models) or releases (a program's
//! versions), each with the catalog it came from and how far its digest can be believed.
//!
//! An item whose files all carry a digest the publisher states says which algorithm in `verified` (`"SHA-256"`, `"MD5"`, ...); one
//! with a file that has none says null, and is offered all the same.

use canoa::store::catalog::{
    CatalogFile, FileCheck, ItemEngine, MODELS_FORMAT, ModelItem, RELEASES_FORMAT, Release,
    parse_models, parse_releases, verified_with,
};
use serde_json::Value;

use super::catalog_rows::{
    CatalogInfo, Check, EngineRow, Fact, FileRow, ItemRow, ModelsView, PartRow, PlatformRow,
    ReleaseRow, ReleasesView, Signed, VariantRow,
};
use super::catalog_run::Reading;
use super::catalogs::{Entry, TypeCatalogs};
use crate::control::params::reply;

/// A file's check as the control channel words it, or none when the catalog gives none.
fn check_of(check: Option<&FileCheck>) -> Option<Check> {
    Some(match check? {
        FileCheck::Sha256(value) => Check::Sha256(value.clone()),
        FileCheck::Sha512(value) => Check::Sha512(value.clone()),
        FileCheck::Md5(value) => Check::Md5(value.clone()),
        FileCheck::GitBlob(value) => Check::GitBlob(value.clone()),
        FileCheck::Unverified(why) => Check::Unverified(why.clone()),
        _ => return None,
    })
}

fn file_row(file: &CatalogFile) -> FileRow {
    FileRow {
        uri: file.uri.clone(),
        file: file.file.clone(),
        bytes: file.bytes,
        check: check_of(file.check.as_ref()),
        derived: file.derived,
        verified: file.verified_with().map(str::to_owned),
    }
}

/// Which catalog an item came from and how it was read: the label, its generator, whether it is the type's own, what it is pinned at,
/// the revision the source read, and whether that is a fresh answer.
pub(crate) fn catalog_info(
    entry: &Entry,
    revision: Option<&str>,
    reading: &Reading,
) -> CatalogInfo {
    CatalogInfo {
        label: entry.label.clone(),
        generator: entry.generator.clone(),
        origin: entry.origin.word().to_owned(),
        trust: entry.trust().map(str::to_owned),
        pin: entry.pin.clone(),
        revision: revision.map(str::to_owned),
        fetched: reading.fetched,
        from: reading.from.to_owned(),
        stale: reading.stale,
        problem: reading.problem.clone(),
    }
}

fn engine_row(engine: &ItemEngine) -> EngineRow {
    EngineRow {
        id: engine.id.clone(),
        label: engine.label.clone(),
        files: engine.files.clone(),
        make: engine.make.clone(),
        variants: engine
            .variants
            .iter()
            .map(|variant| VariantRow {
                id: variant.id.clone(),
                label: variant.label.clone(),
                detail: variant.detail.clone(),
            })
            .collect(),
    }
}

fn item_row(item: &ModelItem, catalog: &CatalogInfo) -> ItemRow {
    ItemRow {
        id: item.id.clone(),
        label: item.label.clone(),
        by: item.by.clone(),
        tags: item.tags.clone(),
        license: item.license.clone(),
        facts: item
            .facts
            .iter()
            .map(|(label, value)| Fact {
                label: label.clone(),
                value: value.clone(),
            })
            .collect(),
        files: item.files.iter().map(file_row).collect(),
        engines: item.engines.iter().map(engine_row).collect(),
        verified: item.verified_with(),
        catalog: catalog.clone(),
    }
}

fn release_row(release: &Release, catalog: &CatalogInfo) -> ReleaseRow {
    let platforms = release
        .platforms
        .iter()
        .map(|(name, platform)| {
            (
                name.clone(),
                PlatformRow {
                    launch: platform.launch.clone(),
                    parts: platform
                        .parts
                        .iter()
                        .map(|part| PartRow {
                            file: file_row(&part.file),
                            path: part.path.clone(),
                            executable: part.executable,
                        })
                        .collect(),
                },
            )
        })
        .collect();
    let verified = verified_with(
        release
            .platforms
            .values()
            .flat_map(|platform| platform.parts.iter())
            .map(|part| &part.file),
    );
    ReleaseRow {
        version: release.version.clone(),
        channels: release.channels.clone(),
        notices: release.notices.clone(),
        platforms,
        verified,
        catalog: catalog.clone(),
    }
}

/// The answer of `store/catalog` for a scope whose catalogs answer in a format of the host's: the catalog's own facts, and its items
/// or releases.
///
/// # Errors
///
/// Why the text is no document of the type's format.
pub(crate) fn view(kind: &TypeCatalogs, entry: &Entry, reading: &Reading) -> Result<Value, String> {
    match kind.format.as_deref() {
        Some(MODELS_FORMAT) => {
            let catalog = parse_models(&reading.text)?;
            let info = catalog_info(entry, catalog.revision.as_deref(), reading);
            Ok(reply(&ModelsView {
                type_id: kind.id.clone(),
                label: entry.label.clone(),
                generator: entry.generator.clone(),
                format: MODELS_FORMAT.to_owned(),
                revision: catalog.revision.clone(),
                items: catalog
                    .items
                    .iter()
                    .map(|item| item_row(item, &info))
                    .collect(),
                catalog: info,
            }))
        }
        Some(RELEASES_FORMAT) => {
            let catalog = parse_releases(&reading.text)?;
            let info = catalog_info(entry, None, reading);
            Ok(reply(&ReleasesView {
                type_id: kind.id.clone(),
                label: entry.label.clone(),
                generator: entry.generator.clone(),
                format: RELEASES_FORMAT.to_owned(),
                channels: catalog.channels.clone(),
                signed: catalog.signed.as_ref().map(|(by, over)| Signed {
                    by: by.clone(),
                    over: over.clone(),
                }),
                releases: catalog
                    .releases
                    .iter()
                    .map(|release| release_row(release, &info))
                    .collect(),
                catalog: info,
            }))
        }
        _ => Err(format!(
            "{} lists nothing in a format of the host's",
            kind.title
        )),
    }
}

#[cfg(test)]
#[path = "catalog_view_tests.rs"]
mod tests;
