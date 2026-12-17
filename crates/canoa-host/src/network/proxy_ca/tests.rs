//! What the host adds to the authority: one for each limit a process asks for, held for as long as it runs. The authority's own
//! behaviour is tested beside it, in `canoa::local_authority`.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a test names what it uses from std"
)]

use std::sync::Arc;

use super::ProxyCa;

fn hosts(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

#[test]
fn the_process_makes_one_authority_for_each_limit_and_gives_every_proxy_that_asks_the_same_one() {
    let a = ProxyCa::shared(Some(&hosts(&["Api.Example.test", "*.corp.example"]))).expect("made");
    let again = ProxyCa::shared(Some(&hosts(&[
        "*.corp.example",
        "api.example.test",
        "api.example.test",
    ])))
    .expect("made");
    assert!(
        Arc::ptr_eq(&a, &again),
        "the same set of hosts, in any order and case, is one authority"
    );
    let other = ProxyCa::shared(Some(&hosts(&["other.example.test"]))).expect("made");
    assert!(!Arc::ptr_eq(&a, &other));
    assert_ne!(a.certificate_pem(), other.certificate_pem());
    let everything = ProxyCa::shared(None).expect("made");
    assert!(Arc::ptr_eq(
        &everything,
        &ProxyCa::shared(None).expect("made")
    ));
    assert!(!Arc::ptr_eq(&everything, &a));
    assert_ne!(everything.certificate_pem(), a.certificate_pem());
}

#[test]
fn an_answer_is_a_certificate_for_the_host_asked_and_a_limit_needs_hosts() {
    let ca = ProxyCa::new(Some(&hosts(&["api.example.test"]))).expect("made");
    assert!(ca.answer("api.example.test").is_ok());
    assert!(ca.answer("not a name").is_err());
    assert!(ca.with_system_roots().starts_with(ca.certificate_pem()));
    assert!(ProxyCa::new(Some(&[])).is_err());
}
