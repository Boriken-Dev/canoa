//! What the proxy's authority adds to the shared one: the files a program is given to trust it by.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a test names what it uses from std"
)]

use canoa_proxy::authority::{Authority, ONLY_FILE, ROOTS_FILE};

#[test]
fn the_trust_files_hold_the_certificate_alone_and_then_with_the_systems_roots_each_replaced_whole()
{
    let dir = std::env::temp_dir().join(format!("canoa-proxy-authority-{}", std::process::id()));
    let authority = Authority::derive(b"a secret", &["127.0.0.1".to_owned()]).expect("made");
    let files = authority.write_trust_files(&dir).expect("written");
    assert_eq!(files.only, dir.join(ONLY_FILE));
    assert_eq!(files.roots, dir.join(ROOTS_FILE));
    let only = std::fs::read_to_string(&files.only).expect("read");
    assert_eq!(only, authority.certificate_pem());
    let roots = std::fs::read_to_string(&files.roots).expect("read");
    assert!(roots.starts_with(authority.certificate_pem()));
    assert!(!roots.contains("PRIVATE"));
    // Written again, each file is replaced and no temporary is left beside it.
    authority.write_trust_files(&dir).expect("written again");
    let names: Vec<_> = std::fs::read_dir(&dir)
        .expect("a folder")
        .map(|entry| entry.expect("an entry").file_name())
        .collect();
    assert_eq!(names.len(), 2, "{names:?}");
    std::fs::remove_dir_all(&dir).expect("removed");
}

#[test]
fn an_authority_needs_hosts_to_vouch_for() {
    assert!(Authority::derive(b"a secret", &[]).is_err());
}
