use canoa::content::GenerateRequest;
use canoa::store::catalog::FileCheck;

use super::*;

const STABLE: &str = include_str!("../tests/fixtures/channel-rust-stable.toml");
const BETA: &str = include_str!("../tests/fixtures/channel-rust-beta.toml");

/// What a loopback stand-in of the project's folder serves: the manifests the fixtures hold, and nothing else. No network is touched.
fn served(uri: &str, _max: u64) -> Result<String, ProviderError> {
    let name = uri.rsplit('/').next().unwrap_or_default();
    match name {
        "channel-rust-stable.toml" | "channel-rust-1.85.0.toml" => Ok(STABLE.to_owned()),
        "channel-rust-beta.toml" => Ok(BETA.to_owned()),
        other => Err(canoa::status::unsupported(format!("{other} is not served"))),
    }
}

fn parts<'a>(
    release: &'a canoa::store::catalog::Release,
    platform: &str,
) -> Vec<(&'a str, &'a FileCheck)> {
    release.platforms[platform]
        .parts
        .iter()
        .map(|part| {
            (
                part.file.uri.as_str(),
                part.file.check.as_ref().expect("a digest"),
            )
        })
        .collect()
}

#[test]
fn a_channel_manifest_makes_the_release_each_channel_is_at_with_three_checked_archives_a_platform()
{
    let catalog = read_catalog("https://mirror.test/dist/", &[], served).expect("catalog");
    assert_eq!(catalog.channels["stable"], "1.85.0");
    assert_eq!(
        catalog.channels["beta"], "1.86.0-beta.1",
        "a version carries its pre-release word"
    );
    assert_eq!(catalog.releases.len(), 2);
    let stable = catalog
        .releases
        .iter()
        .find(|each| each.version == "1.85.0")
        .expect("stable");
    assert_eq!(stable.channels, ["stable"]);
    let linux = parts(stable, "linux-x86_64");
    assert_eq!(
        linux.len(),
        3,
        "the compiler, Cargo and the standard library"
    );
    assert!(
        linux[0].0.starts_with(
            "https://mirror.test/dist/2025-02-20/rustc-1.85.0-x86_64-unknown-linux-gnu"
        ),
        "the project's folder is read as the mirror's: {linux:?}"
    );
    assert_eq!(
        linux[0].1,
        &FileCheck::Sha256(
            "9b7c6dbe7e9ceadd3cb0fdd7f9d54f6caab7c8bf3a0bcde23bf06f7e8d9cab1c".to_owned()
        ),
        "the manifest's own digest of the gz archive, not the xz one"
    );
    assert!(stable.platforms.contains_key("windows-x86_64"));
    assert!(
        !stable.platforms.contains_key("linux-aarch64"),
        "a platform whose standard library is not available is not offered"
    );
    assert!(
        !stable.platforms.contains_key("macos-aarch64"),
        "one the manifest lists nothing for either"
    );
}

#[test]
fn a_version_the_entry_names_is_read_from_its_own_manifest_and_is_listed_once_with_the_channel_that_names_it()
 {
    let versions = RustSettings {
        versions: Some("1.85.0, 1.85.0".to_owned()),
    }
    .named()
    .expect("named");
    assert_eq!(versions, ["1.85.0"], "each once");
    let catalog = read_catalog(OFFICIAL, &versions, served).expect("catalog");
    assert_eq!(catalog.releases.len(), 2, "1.85.0 is the stable head too");
    let stable = catalog
        .releases
        .iter()
        .find(|each| each.version == "1.85.0")
        .expect("stable");
    assert_eq!(stable.channels, ["stable"]);
    let none = read_catalog(OFFICIAL, &["1.1.0".to_owned()], served).unwrap_err();
    assert!(
        none.message().contains("channel-rust-1.1.0.toml"),
        "{}",
        none.message()
    );
}

#[test]
fn a_word_that_is_no_version_and_a_text_that_is_no_manifest_are_refused_with_why() {
    assert!(
        RustSettings {
            versions: Some("../x".to_owned())
        }
        .named()
        .is_err()
    );
    assert!(RustSettings::default().named().expect("none").is_empty());
    let error = parse_manifest("this = is not [a manifest").unwrap_err();
    assert!(error.message().contains("not read"), "{}", error.message());
    let empty = parse_manifest("manifest-version = \"2\"").expect("parses");
    assert!(
        empty.version().is_err(),
        "a manifest with no compiler names no release"
    );
    let broken = STABLE.replace(
        "9b7c6dbe7e9ceadd3cb0fdd7f9d54f6caab7c8bf3a0bcde23bf06f7e8d9cab1c",
        "not-a-digest",
    );
    let catalog = catalog_of(
        OFFICIAL,
        &[(Some("stable"), parse_manifest(&broken).expect("parses"))],
    )
    .expect("catalog");
    assert!(
        !catalog.releases[0].platforms.contains_key("linux-x86_64"),
        "an archive with no digest to check it against is not offered"
    );
}

#[test]
fn the_project_folder_is_rebased_on_a_mirror_and_another_address_is_kept() {
    assert_eq!(
        rebased(
            "https://mirror.test/dist/",
            "https://static.rust-lang.org/dist/2025-02-20/a.tar.gz"
        ),
        "https://mirror.test/dist/2025-02-20/a.tar.gz"
    );
    assert_eq!(
        rebased("https://mirror.test/dist", "https://other.test/a.tar.gz"),
        "https://other.test/a.tar.gz"
    );
}

#[test]
fn the_fields_of_an_entry_read_as_the_settings_of_the_form_with_the_source_beside_them() {
    let request = GenerateRequest::new(
        "rust",
        "mine",
        Some("https://mirror.test/dist/".to_owned()),
        r#"{"source":"https://mirror.test/dist/","versions":"1.84.1"}"#,
    );
    let settings: RustSettings = request.fields().expect("fields");
    assert_eq!(settings.versions.as_deref(), Some("1.84.1"));
    let empty = GenerateRequest::new("rust", "mine", None, "{}");
    assert_eq!(
        empty.fields::<RustSettings>().expect("fields"),
        RustSettings::default()
    );
}
