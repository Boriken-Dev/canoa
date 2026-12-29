//! The way of an account: the route it names now, by its id, and what a cache of what was read by it is told apart by.

use std::sync::Arc;

use super::{Way, account_way};
use crate::config::Config;
use crate::network::routes::State;
use crate::network::tests::Dir;

fn state(dir: &Dir, text: &str) -> State {
    State::of(&Config::from_str_in(text, &dir.0).expect("parses"))
}

fn corp(proxy: &str) -> String {
    format!(
        "[network.routes.corp]\nprovider = \"manual\"\nsettings = {{ all_proxy = \"http://{proxy}\" }}\n"
    )
}

const WORK: &str = "[host.accounts.work]\nkind = \"k\"\nid = \"way-1\"\nroute = \"corp\"\n";

fn proxy_of(way: &Way) -> String {
    way.variables()
        .expect("written")
        .into_iter()
        .find(|(name, _)| name == "HTTPS_PROXY")
        .map_or_else(String::new, |(_, value)| value)
}

#[test]
fn work_under_way_keeps_its_way_and_its_mark_and_the_edited_route_has_another() {
    let dir = Dir::new("way-mark");
    let before = Way::of(
        &state(&dir, &format!("{}{WORK}", corp("one.test:1"))),
        "way-1",
    )
    .expect("opens");
    let after = Way::of(
        &state(&dir, &format!("{}{WORK}", corp("two.test:2"))),
        "way-1",
    )
    .expect("opens");
    assert!(proxy_of(&before).contains("one.test:1"));
    assert!(proxy_of(&after).contains("two.test:2"));
    assert_ne!(before.mark(), after.mark());
    let nested = before.run("way-1", || account_way("way-1")).expect("known");
    assert_eq!(nested.mark(), before.mark());
    assert!(Arc::ptr_eq(
        nested.network().expect("a network"),
        before.network().expect("a network")
    ));
    // It is that account's alone, and only while the work runs.
    let other = before.run("way-1", || account_way("way-2")).expect("known");
    assert_eq!(other.route(), None);
    assert_eq!(account_way("way-1").expect("known").route(), None);
}

#[test]
fn a_command_that_runs_no_host_takes_the_default_route_for_an_account_with_none() {
    let dir = Dir::new("way-default");
    let text = format!(
        "[network]\nroute = \"corp\"\n{}[host.accounts.plain]\nkind = \"k\"\nid = \"way-3\"\n",
        corp("one.test:1")
    );
    let mut state = state(&dir, &text);
    assert!(
        Way::of(&state, "way-3")
            .expect("the host's")
            .network()
            .is_none(),
        "a host's own network is this route's already"
    );
    state.standalone = true;
    // One that is there, and one that is being signed in to for the first time.
    for id in ["way-3", ""] {
        let way = Way::of(&state, id).expect("opens");
        assert!(proxy_of(&way).contains("one.test:1"), "{id:?}");
        assert_eq!(way.route(), None);
    }
}

#[test]
fn a_route_says_no_proxy_only_when_it_goes_direct_and_refuses_one_with_no_form() {
    let dir = Dir::new("way-no-form");
    let by = |provider: &str, settings: &str| {
        let text = format!(
            "[network.routes.corp]\nprovider = \"{provider}\"\nsettings = {{ {settings} }}\n{WORK}"
        );
        Way::of(&state(&dir, &text), "way-1")
            .expect("opens")
            .variables()
    };
    let direct = by("direct", "").expect("direct");
    assert_eq!(direct, crate::network::session::direct_variables());
    for settings in [
        "https_proxy = \"socks5://socks.test:1080\"",
        "http_proxy = \"socks5://socks.test:1080\"",
    ] {
        let why = by("manual", settings).expect_err("no form");
        assert!(why.contains("cannot be written as variables"), "{why}");
    }
    let both = "http_proxy = \"http://one.test:1\", https_proxy = \"socks5://socks.test:1080\"";
    let both = by("manual", both).expect("written");
    assert!(
        both.iter()
            .any(|(name, value)| name == "ALL_PROXY" && value.contains("socks.test:1080")),
        "{both:?}"
    );
}
