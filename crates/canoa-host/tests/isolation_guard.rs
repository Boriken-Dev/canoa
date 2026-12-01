//! A test process that starts a host reads nothing of the person's: the folders a provider or the host falls back to are the
//! test's own, and no key that signs an agent in reaches it.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

mod support;

use std::path::Path;

use support::isolation::{FOLDERS, REMOVED, real_home, root};

#[test]
fn the_environment_of_a_test_process_is_its_own() {
    support::memory_credentials();
    let root = root();
    for name in FOLDERS {
        let value = std::env::var_os(name).unwrap_or_default();
        assert!(
            Path::new(&value).starts_with(root),
            "{name} is {value:?}, outside {}",
            root.display()
        );
    }
    for name in REMOVED {
        assert!(std::env::var_os(name).is_none(), "{name} is still set");
    }
    let home = std::env::home_dir().expect("a home");
    assert!(
        home.starts_with(root),
        "{} is not the test's home",
        home.display()
    );
    if let Some(real) = real_home() {
        assert!(
            !home.starts_with(real) || root.starts_with(real),
            "the home {} is inside the person's {}",
            home.display(),
            real.display()
        );
    }
    let host = canoa_host::Home::of_user().expect("a host home");
    assert!(
        host.dir().starts_with(root),
        "the host's home is {}",
        host.dir().display()
    );
    assert_eq!(
        std::env::var("CANOA_CREDENTIAL_STORE").as_deref(),
        Ok("memory")
    );
}
