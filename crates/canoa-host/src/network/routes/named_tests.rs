//! Judging a route by its name for a setup need: nothing is opened, a name nothing answers is a problem, and a route a provider finds
//! counts.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a test names what it uses from std"
)]

use super::discovery_tests::finder_catalog;
use super::*;
use crate::network::tests::Dir;

fn config(dir: &Dir, text: &str) -> Config {
    Config::from_str_in(text, &dir.0).expect("parses")
}

const TABLES: &str = "[network.routes.fine]\nprovider = \"manual\"\nsettings = { all_proxy = \"p:1\" }\n\
    [network.routes.empty]\nprovider = \"manual\"\n\
    [network.routes.program]\nprovider = \"command\"\nsettings = { command = [\"canoa-no-such-program-for-tests\"] }\n";

#[test]
fn a_route_is_judged_by_its_name_with_nothing_started() {
    let dir = Dir::new("named-route");
    let config = config(&dir, TABLES);
    let catalog = RouteCatalog::built_in();
    for ready in ["system", "direct", "fine", "program"] {
        assert_eq!(
            problems_of_named(&catalog, &config, ready, "host"),
            Vec::<String>::new(),
            "{ready}"
        );
    }
    assert!(!problems_of_named(&catalog, &config, "empty", "host").is_empty());
    // The program does not exist: opening the route would fail, so judging it opened nothing.
    let state = State::of(&config);
    assert!(held(&state, "program", "host").is_err());
    assert!(
        state.pinned.lock().expect("lock").is_empty(),
        "no lease was opened by judging"
    );
}

#[test]
fn a_name_nothing_answers_is_one_problem_and_a_route_a_provider_finds_counts() {
    let dir = Dir::new("named-route-found");
    let config = config(&dir, TABLES);
    let catalog = finder_catalog();
    assert_eq!(
        problems_of_named(&catalog, &config, "ghost", "host"),
        ["no route called ghost"]
    );
    assert!(problems_of_named(&catalog, &config, "lan-proxy", "host").is_empty());
    // A table of the same name wins over a found one.
    assert!(!problems_of_named(&catalog, &config, "empty", "account:work").is_empty());
}
