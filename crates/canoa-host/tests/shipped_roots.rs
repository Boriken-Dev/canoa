//! The program ships no list of certificate authorities of its own: a server is checked against the operating system's, or
//! against the file the person names. `Cargo.lock` still names `webpki-roots` for a build script, so what is looked at is
//! what the program links on this platform.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

use std::process::Command;

#[test]
fn the_program_links_no_built_in_certificate_list() {
    let output = Command::new(env!("CARGO"))
        .args([
            "tree",
            "--frozen",
            "--package",
            "canoa-host",
            "--all-features",
            "--edges",
            "normal",
            "--prefix",
            "none",
            "--format",
            "{p}",
        ])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("cargo tree runs");
    let tree = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    // The tree was read: the library it verifies certificates with is in it.
    let linked = |name: &str| {
        tree.lines()
            .any(|line| line.split_whitespace().next() == Some(name))
    };
    assert!(linked("rustls-platform-verifier"), "{tree}");
    for list in ["webpki-roots", "webpki-root-certs"] {
        assert!(
            !linked(list),
            "`cargo tree -i {list}` says what brings it in"
        );
    }
}
