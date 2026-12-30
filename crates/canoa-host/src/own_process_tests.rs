//! Runs a test again in a process that is that test's alone.

/// Whether this is a process the test `name` of the module `module` has to itself, where what the process does and keeps is that
/// test's and nothing else's. In any other process, runs the test again in one and checks that it passed there.
pub(crate) fn in_a_process_of_its_own(module: &str, name: &str) -> bool {
    const OWN: &str = "CANOA_TEST_OWN_PROCESS";
    if std::env::var_os(OWN).is_some_and(|own| own == name) {
        return true;
    }
    let module = module.split_once("::").map_or("", |(_, within)| within);
    let ran = std::process::Command::new(std::env::current_exe().expect("this test's program"))
        .args(["--exact", &format!("{module}::{name}"), "--nocapture"])
        .env(OWN, name)
        .output()
        .expect("the test runs again");
    let said = String::from_utf8_lossy(&ran.stdout);
    assert!(
        ran.status.success() && said.contains("test result: ok. 1 passed"),
        "{said}\n{}",
        String::from_utf8_lossy(&ran.stderr)
    );
    false
}
