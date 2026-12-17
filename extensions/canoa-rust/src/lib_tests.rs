use std::path::PathBuf;

use canoa::store::recipe::Part;
use canoa::store::{Check, Download, ProgramStore};
use coqui_acp_api::guatiao::library::Registry;

use super::*;

#[test]
fn the_library_offers_the_rust_store_and_its_releases_generator() {
    let mut registry = Registry::new("canoa", env!("CARGO_PKG_VERSION"));
    let loading = registry
        .register_local(LIBRARY, library)
        .expect("registers");
    assert!(loading.loaded().is_some(), "accepted");
    assert!(registry.offer::<dyn ProgramStore>("rust_store").is_some());
    assert!(
        registry
            .offer::<dyn canoa::content::CatalogGeneratorProvider>("rust_releases")
            .is_some()
    );
}

#[test]
fn what_rustc_prints_is_the_version_and_the_store_says_what_it_reaches() {
    assert_eq!(
        RustRecipe
            .parse_version("rustc 1.85.0 (4d91de4e4 2025-02-17)")
            .as_deref(),
        Some("1.85.0")
    );
    assert_eq!(
        RustRecipe
            .parse_version("rustc 1.86.0-beta.1 (abcdef012 2025-03-05)")
            .as_deref(),
        Some("1.86.0-beta.1")
    );
    assert_eq!(RustRecipe.parse_version("cargo 1.85.0"), None);
    let info = RustRecipe.info();
    assert_eq!(
        info.channels,
        ["stable", "beta"],
        "the stable channel is the default"
    );
    assert_eq!(info.commands, ["rustc", "cargo", "rustdoc"]);
    assert_eq!(info.endpoints, [OFFICIAL]);
    assert!(
        info.catalogs.is_some(),
        "its releases are a catalog of its own"
    );
}

#[test]
fn a_copy_rustup_or_a_package_manager_put_there_is_theirs_to_update() {
    let how = |path: &str| match RustRecipe.classify(path).1 {
        Updatable::Elsewhere { how } => how,
        other => format!("{other:?}"),
    };
    assert_eq!(how("C:\\Users\\a\\.cargo\\bin\\rustc.exe"), "rustup update");
    assert_eq!(how("/opt/homebrew/bin/rustc"), "brew upgrade rust");
    assert!(matches!(
        RustRecipe.classify("/usr/bin/rustc").1,
        Updatable::No { .. }
    ));
}

fn part(name: &str) -> Part {
    Part::new(
        Download::new(
            format!("https://static.rust-lang.org/dist/2025-02-20/{name}"),
            None,
            Check::Sha256 {
                value: "0".repeat(64),
            },
        ),
        name,
    )
}

#[test]
fn each_component_is_unpacked_on_its_own_and_the_compiler_starts_from_the_merged_folder() {
    let release = Release::new(
        "1.85.0",
        "",
        vec![
            part("rustc-1.85.0-x86_64-unknown-linux-gnu.tar.gz"),
            part("cargo-1.85.0-x86_64-unknown-linux-gnu.tar.gz"),
            part("rust-std-1.85.0-x86_64-unknown-linux-gnu.tar.gz"),
        ],
    );
    let linux = RustRecipe
        .adjust(release.clone(), &Platform::new("linux", "x86_64"))
        .expect("adjusts");
    let into: Vec<&str> = linux
        .parts
        .iter()
        .map(|part| part.unpack.as_ref().expect("unpacked").into.as_str())
        .collect();
    assert_eq!(
        into,
        [
            "components/rustc",
            "components/cargo",
            "components/rust-std"
        ]
    );
    assert_eq!(linux.launch, "toolchain/bin/rustc");
    assert!(
        linux
            .notices
            .iter()
            .any(|note| note.contains("1.85.0") && note.contains("SHA-256"))
    );
    assert!(linux.notices.iter().any(|note| note.contains("linker")));
    let windows = RustRecipe
        .adjust(release, &Platform::new("windows", "x86_64"))
        .expect("adjusts");
    assert_eq!(windows.launch, "toolchain/bin/rustc.exe");
    let stray = Release::new("1.85.0", "", vec![part("docs-1.85.0.tar.gz")]);
    assert!(
        RustRecipe
            .adjust(stray, &Platform::new("linux", "x86_64"))
            .is_err()
    );
}

fn put(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().expect("parent")).expect("dir");
    std::fs::write(path, text).expect("file");
}

fn unpacked(root: &Path, with_overlap: bool) {
    let target = "x86_64-unknown-linux-gnu";
    for (component, inner, files) in [
        (
            "rustc",
            "rustc",
            vec![
                "bin/rustc",
                "lib/rustlib/etc/lldb",
                "share/doc/rustc/README",
            ],
        ),
        (
            "cargo",
            "cargo",
            vec!["bin/cargo", "share/doc/cargo/README"],
        ),
        (
            "rust-std",
            "rust-std-x86_64-unknown-linux-gnu",
            vec![
                "lib/rustlib/x86_64-unknown-linux-gnu/lib/libcore.rlib",
                if with_overlap {
                    "bin/cargo"
                } else {
                    "lib/rustlib/etc/std"
                },
            ],
        ),
    ] {
        let base = root.join("components").join(component);
        put(&base.join("components"), &format!("{inner}\n"));
        put(&base.join("install.sh"), "#!/bin/sh\n");
        for file in files {
            put(
                &base.join(inner).join(file),
                &format!("{component}:{file}:{target}"),
            );
        }
    }
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("canoa-rust-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");
    dir
}

#[test]
fn the_components_are_merged_into_one_toolchain_folder_and_what_they_were_unpacked_in_is_gone() {
    let root = scratch("merge");
    unpacked(&root, false);
    merge_components(&root).expect("merges");
    for file in [
        "bin/rustc",
        "bin/cargo",
        "lib/rustlib/etc/lldb",
        "lib/rustlib/etc/std",
        "lib/rustlib/x86_64-unknown-linux-gnu/lib/libcore.rlib",
        "share/doc/rustc/README",
        "share/doc/cargo/README",
    ] {
        assert!(root.join("toolchain").join(file).is_file(), "{file}");
    }
    assert!(!root.join("components").exists());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_file_two_components_hold_is_refused_and_so_is_a_component_that_is_missing() {
    let root = scratch("overlap");
    unpacked(&root, true);
    let error = merge_components(&root).unwrap_err();
    assert!(
        error.message().contains("two components"),
        "{}",
        error.message()
    );
    let _ = std::fs::remove_dir_all(&root);
    let empty = scratch("missing");
    assert!(merge_components(&empty).is_err());
    let _ = std::fs::remove_dir_all(&empty);
}
