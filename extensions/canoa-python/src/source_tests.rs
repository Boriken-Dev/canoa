use canoa::content::{Listing, Resolved, Stat};
use canoa::store::catalog::parse_releases;
use canoa::store::feed::FixedReleases;
use canoa::store::recipe::Recipe;
use canoa::store::{Check, Platform};
use coqui_acp_api::guatiao::Bytes;
use serde_json::json;

use super::*;
use crate::PythonRecipe;

/// Selected assets from GitHub's 20261124 release document. Checksum files are omitted.
const LISTING: &str = include_str!("../tests/fixtures/release.json");
const LATEST: &str = "github-release://astral-sh/python-build-standalone/latest";
const FIXED: &str = "github-release://astral-sh/python-build-standalone/20261124";

struct Recorded {
    listing: String,
    files: BTreeMap<String, String>,
}

impl ContentHost for Recorded {
    fn stat(&self, _: &str) -> Result<Stat, ProviderError> {
        panic!("unexpected stat")
    }

    fn list(&self, _: &str, _: u32) -> Result<Listing, ProviderError> {
        panic!("unexpected list")
    }

    fn open_text(&self, uri: &str, _: u64) -> Result<String, ProviderError> {
        let (_, body) = self
            .files
            .iter()
            .find(|(name, _)| self.child(FIXED, name).as_deref().ok() == Some(uri))
            .unwrap_or_else(|| panic!("unexpected checksum read: {uri}"));
        Ok(body.clone())
    }

    fn open_json(&self, uri: &str, _: u64) -> Result<String, ProviderError> {
        assert_eq!(uri, LATEST);
        Ok(self.listing.clone())
    }

    fn open_bytes(&self, _: &str, _: u64) -> Result<Bytes, ProviderError> {
        panic!("unexpected byte read")
    }

    fn resolve(&self, _: &str) -> Result<Resolved, ProviderError> {
        panic!("unexpected resolve")
    }

    fn child(&self, base: &str, name: &str) -> Result<String, ProviderError> {
        guamo::Uri::parse(base)
            .and_then(|uri| uri.child(name))
            .map(|uri| uri.as_str().to_owned())
            .map_err(|why| canoa::status::bad_value(why.to_string()))
    }
}

fn read(
    listing: String,
    files: BTreeMap<String, String>,
) -> Result<ReleasesCatalog, ProviderError> {
    let host = Recorded { listing, files }.into_object();
    let request = GenerateRequest::new("python", "astral", Some(LATEST.to_owned()), "{}");
    let text = generate(LATEST, &request, &host)?;
    Ok(parse_releases(&text).expect("a release catalog"))
}

fn catalog() -> ReleasesCatalog {
    read(LISTING.to_owned(), BTreeMap::new()).expect("a catalog from asset digests")
}

#[test]
fn each_minor_series_is_a_channel_at_its_newest_final_build_and_the_stripped_build_is_not_taken() {
    let catalog = catalog();
    assert_eq!(catalog.channels["3.13"], "3.13.18");
    assert_eq!(catalog.channels["3.11"], "3.11.18");
    let versions: Vec<&str> = catalog
        .releases
        .iter()
        .map(|release| release.version.as_str())
        .collect();
    assert_eq!(
        versions,
        ["3.14.10", "3.13.18", "3.12.16", "3.11.18"],
        "by number"
    );
    let part = &catalog.releases[1].platforms["linux-x86_64"].parts[0];
    assert!(
        part.file.file.ends_with("-install_only.tar.gz"),
        "{}",
        part.file.file
    );
}

#[test]
fn the_generator_reads_a_release_with_asset_digests_and_no_checksum_files() {
    let catalog = catalog();
    let release = catalog
        .releases
        .iter()
        .find(|release| release.version == "3.13.18")
        .expect("3.13");
    assert_eq!(release.platforms.len(), 6);
    let part = &release.platforms["macos-aarch64"].parts[0];
    assert_eq!(
        part.file.uri,
        format!("{FIXED}/cpython-3.13.18%2B20261124-aarch64-apple-darwin-install_only.tar.gz")
    );
    assert_eq!(
        part.file.check,
        Some(FileCheck::Sha256(
            "ae7030747b3daddea6925f4e270918c5d977f0347fe5d03adae94ce3a630ed74".to_owned()
        ))
    );
    let part = &release.platforms["macos-x86_64"].parts[0];
    assert_eq!(
        part.file.check,
        Some(FileCheck::Sha256(
            "0c3b06cbceff2c45077eb81718e604893401365a394f16a7ac380e92ce150e41".to_owned()
        ))
    );
    let part = &release.platforms["windows-aarch64"].parts[0];
    assert_eq!(
        part.file.uri,
        format!("{FIXED}/cpython-3.13.18%2B20261124-aarch64-pc-windows-msvc-install_only.tar.gz")
    );
    assert_eq!(
        part.file.check,
        Some(FileCheck::Sha256(
            "2ade2f9c1b4fcb68dc0e54768ed94777516d7767fbff74e35bf04aaf40536b7a".to_owned()
        ))
    );
}

#[test]
fn a_prerelease_and_a_list_with_no_final_build_are_never_offered() {
    let alpha = json!({
        "name": "cpython-3.15.0a1+20261124-x86_64-unknown-linux-gnu-install_only.tar.gz",
        "digest": format!("sha256:{}", "a".repeat(64))
    });
    let listing = json!({"tag_name": "20261124", "assets": [alpha]});
    assert!(read(listing.to_string(), BTreeMap::new()).is_err());
}

#[test]
fn checksums_fall_back_per_archive_and_an_archive_without_a_valid_digest_is_omitted() {
    let [metadata, sidecar, legacy, unchecked, _, _] = TRIPLES
        .map(|(_, _, triple)| format!("cpython-3.13.18+20261124-{triple}-install_only.tar.gz"));
    let hashes = ['a', 'b', 'c', 'd'].map(|digit| digit.to_string().repeat(64));
    let sidecar_file = format!("{sidecar}.sha256");
    let legacy_sidecar = format!("{legacy}.sha256");
    let listing = json!({
        "tag_name": "20261124",
        "assets": [
            {"name": metadata, "digest": format!("sha256:{}", hashes[0])},
            {"name": format!("{metadata}.sha256")},
            {"name": sidecar, "digest": null},
            {"name": sidecar_file},
            {"name": legacy},
            {"name": legacy_sidecar},
            {"name": unchecked, "digest": "sha256:invalid"},
            {"name": SUMS}
        ]
    });
    let files = BTreeMap::from([
        (sidecar_file, format!("{}\n", hashes[1].to_uppercase())),
        (legacy_sidecar, format!("{}  wrong.tar.gz\n", hashes[3])),
        (
            SUMS.to_owned(),
            format!(
                "{}  {sidecar}\n{}  *{legacy}\ninvalid  {unchecked}\n",
                hashes[3], hashes[2]
            ),
        ),
    ]);
    let catalog = read(listing.to_string(), files).expect("three digested archives");
    let platforms = &catalog.releases[0].platforms;
    assert_eq!(platforms.len(), 3);
    for ((os, arch, _), hash) in TRIPLES.into_iter().zip(hashes).take(3) {
        assert_eq!(
            platforms[&platform_key(os, arch)].parts[0].file.check,
            Some(FileCheck::Sha256(hash))
        );
    }
}

#[test]
fn the_recipe_plans_the_archive_unpacked_with_the_interpreters_names_for_each_system() {
    let tools = FixedReleases(catalog().to_json()).object();
    let windows = PythonRecipe
        .release(None, None, &Platform::new("windows", "x86_64"), &tools)
        .expect("a release");
    assert_eq!(windows.version, "3.13.18", "3.13 is the default channel");
    assert_eq!(windows.launch, "python/python.exe");
    let part = &windows.parts[0];
    assert_eq!(part.path, "python-archive");
    assert_eq!(
        part.unpack
            .as_ref()
            .map(|step| (step.format, step.into.as_str(), step.strip)),
        Some(("tar.gz", "python", 1))
    );
    assert!(matches!(part.download.check, Check::Sha256 { .. }));
    let linux = PythonRecipe
        .release(
            None,
            Some("3.11"),
            &Platform::new("linux", "aarch64"),
            &tools,
        )
        .expect("a release");
    assert_eq!(linux.version, "3.11.18");
    assert_eq!(linux.launch, "python/bin/python3.11");
    assert_eq!(linux.facts.get("minor").map(String::as_str), Some("3.11"));
    assert!(linux.steps.iter().any(|step| step.contains("python3")));
    let mac = PythonRecipe
        .release(None, None, &Platform::new("macos", "aarch64"), &tools)
        .expect("a release");
    assert_eq!(mac.launch, "python/bin/python3.13");
    assert!(matches!(mac.parts[0].download.check, Check::Sha256 { .. }));
    let named = PythonRecipe
        .release(
            Some("3.12.16"),
            None,
            &Platform::new("linux", "x86_64"),
            &tools,
        )
        .expect("a listed version");
    assert_eq!(named.launch, "python/bin/python3.12");
    assert_eq!(
        PythonRecipe.latest(Some("3.14"), &tools).version.as_deref(),
        Some("3.14.10")
    );
}
