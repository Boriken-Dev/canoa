//! A test process of this crate reads nothing of the person's: every place a provider or the host falls back to is inside the
//! folder `test_isolation::ensure` made, and each harness's own login is "not signed in" there.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

use std::path::Path;

use coqui_acp_api::{Environment, SignedInQuery, SignedInState};

use crate::config::Settings;
use crate::kind::{account_instance, registry};
use crate::test_isolation::{
    FOLDERS, HELD, OF_A_RUN, PREFIX, REMOVED, forget_left_folders, real_home, root, says_a_session,
};

fn inside(path: &Path, root: &Path) -> bool {
    path.starts_with(root)
}

/// What the account provider `id` itself says of the login its program keeps, asked with no variable of its own so that it
/// falls back to where the program looks by default: `Harness::login` is answered by the unit tests' stand-in and proves nothing.
fn own_login(id: &str) -> (SignedInState, Option<String>) {
    let registry = registry(None).expect("the built-in providers");
    let provider = account_instance(
        &registry,
        id,
        &[],
        &Settings::default(),
        &Settings::default(),
    )
    .expect("the provider builds")
    .unwrap_or_else(|| panic!("{id} is offered"));
    let check = provider
        .signed_in(
            SignedInQuery::new()
                .environment(Environment::from_iter(Vec::<(String, String)>::new())),
        )
        .expect("the provider answers");
    (check.state, check.reason)
}

#[test]
fn a_harness_with_nothing_configured_is_not_signed_in_and_the_environment_is_the_tests() {
    let logins: Vec<_> = [
        "claude_accounts",
        "codex_accounts",
        "pi_accounts",
        "antigravity_accounts",
    ]
    .into_iter()
    .map(|id| (id, own_login(id)))
    .collect();
    let root = root();
    for (id, (state, reason)) in &logins {
        assert!(
            !matches!(state, SignedInState::SignedIn),
            "{id} reads a login of the person's: {reason:?}"
        );
    }
    for name in FOLDERS {
        let value = std::env::var_os(name).unwrap_or_default();
        assert!(
            inside(Path::new(&value), root),
            "{name} is {value:?}, outside {}",
            root.display()
        );
    }
    for name in REMOVED.iter().chain(&OF_A_RUN) {
        assert!(std::env::var_os(name).is_none(), "{name} is still set");
    }
    for (name, _) in std::env::vars_os() {
        let name = name.to_string_lossy();
        assert!(!says_a_session(&name), "{name} is still set");
    }
    let home = std::env::home_dir().expect("a home");
    assert!(
        inside(&home, root),
        "{} is not the test's home",
        home.display()
    );
    if let Some(real) = real_home() {
        assert!(
            !inside(&home, real) || inside(root, real),
            "the home {} is inside the person's {}",
            home.display(),
            real.display()
        );
    }
    let host = crate::home::Home::of_user().expect("a host home");
    assert!(
        inside(host.dir(), root),
        "the host's home is {}",
        host.dir().display()
    );
    assert_eq!(
        std::env::var("CANOA_CREDENTIAL_STORE").as_deref(),
        Ok("memory")
    );
    let temp = std::env::temp_dir();
    assert!(
        inside(&temp, root),
        "temporary files go to {}",
        temp.display()
    );
    let modules =
        std::env::var_os("PSModuleAnalysisCachePath").expect("PowerShell's cache is named");
    assert!(inside(Path::new(&modules), root), "{modules:?}");
}

#[test]
fn the_proxy_variables_name_a_refusing_proxy_on_loopback_and_loopback_is_exempt() {
    crate::test_isolation::ensure();
    for name in ["ALL_PROXY", "HTTPS_PROXY", "HTTP_PROXY"] {
        let value = std::env::var(name).unwrap_or_default();
        assert!(
            value.starts_with("http://127.0.0.1:"),
            "{name} is {value:?}, not the refusing proxy"
        );
    }
    let exempt = std::env::var("NO_PROXY").unwrap_or_default();
    for host in ["localhost", "127.0.0.1", "::1"] {
        assert!(
            exempt.split(',').any(|entry| entry == host),
            "{host} is not exempt: {exempt}"
        );
    }
}

#[test]
fn a_folder_is_removed_once_the_process_that_holds_it_is_gone() {
    crate::test_isolation::ensure();
    let temp = std::env::temp_dir().join("forget");
    let folder = temp.join(format!("{PREFIX}held"));
    std::fs::create_dir_all(&folder).expect("a folder");
    let held = std::fs::File::create(folder.join(HELD)).expect("its lock");
    held.lock().expect("held");
    forget_left_folders(&temp);
    assert!(folder.is_dir(), "removed while it was held");
    drop(held);
    forget_left_folders(&temp);
    assert!(!folder.exists(), "kept after its holder let go");
    std::fs::remove_dir_all(&temp).expect("removed");
}
