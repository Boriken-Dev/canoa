//! The authority: limited to the hosts it is made for when it is, unlimited when it is not, its key at random or from a secret, and a
//! certificate for each host made on demand with a key of its own and made again shortly before it ends.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a test names what it uses from std"
)]
#![allow(
    deprecated,
    reason = "rustls deprecates the ring provider from 0.23.48; Canoa stays on it"
)]

use std::sync::Arc;

use rustls::RootCertStore;
use rustls::client::WebPkiServerVerifier;
use rustls::client::danger::ServerCertVerifier as _;
use rustls::pki_types::pem::PemObject as _;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};

use super::{LocalAuthority, now};

fn limited(hosts: &[String]) -> Result<LocalAuthority, String> {
    LocalAuthority::random(Some(hosts))
}

fn hosts(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

fn der_of(authority: &LocalAuthority) -> CertificateDer<'static> {
    CertificateDer::pem_slice_iter(authority.certificate_pem().as_bytes())
        .next()
        .expect("one")
        .expect("a certificate")
}

/// Whether a client that trusts `ca` and nothing else accepts the certificate the authority signs for `host`: what a program the
/// authority's certificate was given to does, name constraints included.
fn vouches(ca: &LocalAuthority, host: &str) -> bool {
    let mut roots = RootCertStore::empty();
    roots.add(der_of(ca)).expect("a root");
    let verifier = WebPkiServerVerifier::builder_with_provider(
        Arc::new(roots),
        Arc::new(rustls::crypto::ring::default_provider()),
    )
    .build()
    .expect("a verifier");
    let leaf = ca.leaf(host).expect("signed");
    verifier
        .verify_server_cert(
            &leaf.chain[0],
            &[],
            &ServerName::try_from(host.to_owned()).expect("a name"),
            &[],
            UnixTime::now(),
        )
        .is_ok()
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

#[test]
fn each_random_authority_is_new_holds_no_key_in_what_a_program_is_given_and_needs_a_host() {
    let names = hosts(&["api.example.test"]);
    let (first, second) = (
        limited(&names).expect("made"),
        limited(&names).expect("made"),
    );
    assert_ne!(first.certificate_pem(), second.certificate_pem());
    assert!(!first.certificate_pem().contains("PRIVATE"));
    assert!(!first.with_system_roots().contains("PRIVATE"));
    assert!(limited(&[]).is_err());
    assert!(LocalAuthority::derived(b"a secret", &[]).is_err());
}

#[test]
fn a_certificate_the_authority_signs_is_accepted_for_the_hosts_it_names_and_no_others() {
    let ca = limited(&hosts(&[
        "Api.Example.test",
        "*.corp.example",
        "10.0.0.7",
        "2001:db8::7",
    ]))
    .expect("made");
    for yes in [
        "api.example.test",
        "corp.example",
        "a.b.corp.example",
        "10.0.0.7",
        "2001:db8::7",
    ] {
        assert!(vouches(&ca, yes), "{yes} is named");
    }
    for no in [
        "other.example.test",
        "example.test",
        "evilcorp.example",
        "corp.example.evil.test",
        "localhost",
        "10.0.0.8",
        "10.0.0.70",
        "127.0.0.1",
        "::1",
        "2001:db8::8",
    ] {
        assert!(!vouches(&ca, no), "{no} is not named");
    }
}

#[test]
fn an_authority_for_names_alone_vouches_for_no_address_and_one_for_addresses_alone_for_no_name() {
    let names = limited(&hosts(&["api.example.test"])).expect("made");
    assert!(vouches(&names, "api.example.test"));
    for address in ["10.0.0.7", "127.0.0.1", "::1"] {
        assert!(!vouches(&names, address), "{address}");
    }
    let addresses = limited(&hosts(&["10.0.0.7"])).expect("made");
    assert!(vouches(&addresses, "10.0.0.7"));
    for no in ["api.example.test", "localhost", "10.0.0.8", "::1"] {
        assert!(!vouches(&addresses, no), "{no}");
    }
    let v6 = limited(&hosts(&["::1"])).expect("made");
    assert!(vouches(&v6, "::1"));
    assert!(!vouches(&v6, "127.0.0.1"));
}

#[test]
fn a_name_is_permitted_with_what_is_under_it_which_a_dns_constraint_cannot_stop_short_of() {
    let ca = limited(&hosts(&["api.example.test"])).expect("made");
    assert!(vouches(&ca, "x.api.example.test"));
    assert!(!vouches(&ca, "example.test"));
}

#[test]
fn the_constraint_is_in_the_certificate_and_critical_so_a_client_that_ignored_it_refuses_the_certificate()
 {
    let ca = limited(&hosts(&["api.example.test"])).expect("made");
    // The extension's identifier (2.5.29.30) followed by its `critical` flag, set.
    let marker = [0x06, 0x03, 0x55, 0x1D, 0x1E, 0x01, 0x01, 0xFF];
    assert!(
        contains(der_of(&ca).as_ref(), &marker),
        "a critical nameConstraints extension"
    );
}

#[test]
fn an_authority_with_no_limit_vouches_for_every_name_and_address_and_one_with_a_limit_does_not() {
    let everything = LocalAuthority::random(None).expect("made");
    for yes in [
        "api.example.test",
        "localhost",
        "10.0.0.7",
        "::1",
        "anything.example",
    ] {
        assert!(vouches(&everything, yes), "{yes}");
    }
    let marker = [0x06, 0x03, 0x55, 0x1D, 0x1E];
    assert!(
        !contains(der_of(&everything).as_ref(), &marker),
        "no nameConstraints extension"
    );
    assert!(!everything.certificate_pem().contains("PRIVATE"));
}

#[test]
fn each_certificate_for_a_host_has_a_key_of_its_own_and_an_address_is_carried_as_one() {
    let ca = limited(&hosts(&["api.example.test", "10.0.0.7", "::1"])).expect("made");
    let (one, two) = (
        ca.leaf("api.example.test").expect("signed"),
        ca.leaf("api.example.test").expect("signed"),
    );
    assert_ne!(one.chain[0].as_ref(), two.chain[0].as_ref());
    ca.leaf("10.0.0.7").expect("an address is carried");
    ca.leaf("::1").expect("so is a v6 one");
    assert!(ca.leaf("not a name").is_err());
}

#[test]
fn the_bundle_for_a_program_that_replaces_its_roots_begins_with_the_authority() {
    let ca = limited(&hosts(&["api.example.test"])).expect("made");
    let bundle = ca.with_system_roots();
    assert!(bundle.starts_with(ca.certificate_pem()));
    let all = CertificateDer::pem_slice_iter(bundle.as_bytes())
        .flatten()
        .count();
    assert!(all >= 1);
    assert!(!bundle.contains("PRIVATE"));
}

#[test]
fn a_certificate_made_for_a_host_is_kept_and_reused_until_a_day_before_it_ends() {
    let ca = LocalAuthority::random(None).expect("made");
    let start = now();
    let first = ca.answer_at("Api.Example.test.", start).expect("answers");
    let second = ca
        .answer_at("api.example.test", start + 3600)
        .expect("answers");
    assert!(
        Arc::ptr_eq(&first, &second),
        "the same certificate and key, whatever the spelling of the name"
    );
    assert_eq!(ca.made(), 1);
    ca.answer_at("10.0.0.7", start).expect("answers");
    ca.answer_at("10.0.0.7", start).expect("answers");
    assert_eq!(ca.made(), 2, "one for each host, an address included");
    // A day before it ends it is made again, and the new one is kept in its place.
    let near = start + 30 * 24 * 3600 - 3600;
    let renewed = ca.answer_at("api.example.test", near).expect("answers");
    assert!(!Arc::ptr_eq(&first, &renewed));
    assert_eq!(ca.made(), 3);
    assert!(Arc::ptr_eq(
        &renewed,
        &ca.answer_at("api.example.test", near + 60)
            .expect("answers")
    ));
    assert_eq!(ca.made(), 3);
    // A name no certificate can carry is no answer, and nothing is kept for it.
    assert!(ca.answer("not a name").is_err());
    assert_eq!(ca.made(), 3);
}

#[test]
fn a_certificate_lives_less_long_than_the_authority_and_never_past_it() {
    let ca = limited(&hosts(&["api.example.test"])).expect("made");
    let leaf = ca.leaf_at("api.example.test", now()).expect("signed");
    assert!(leaf.expires <= now() + 31 * 24 * 3600);
    assert!(leaf.expires < ca.not_after());
    // Asked for at the end of the authority's own life, it is not given more.
    let late = ca.not_after() - 3600;
    let last = ca.leaf_at("api.example.test", late).expect("signed");
    assert_eq!(last.expires, ca.not_after());
}

#[test]
fn a_derived_authority_is_the_same_for_the_same_secret_and_hosts_in_any_order_and_case() {
    let names = hosts(&["127.0.0.1", "*.corp.example"]);
    let first = LocalAuthority::derived(b"one", &names).expect("made");
    let again = LocalAuthority::derived(b"one", &names).expect("made");
    let reordered = LocalAuthority::derived(
        b"one",
        &hosts(&["*.CORP.example.", "127.0.0.1", "127.0.0.1"]),
    )
    .expect("made");
    let other = LocalAuthority::derived(b"two", &names).expect("made");
    // The certificate is signed afresh at each start with the key the secret makes, so what a program that trusts the first one is
    // shown by another is accepted exactly when the key is the same.
    let mut roots = RootCertStore::empty();
    roots.add(der_of(&first)).expect("a root");
    let verifier = WebPkiServerVerifier::builder_with_provider(
        Arc::new(roots),
        Arc::new(rustls::crypto::ring::default_provider()),
    )
    .build()
    .expect("a verifier");
    let accepted = |signer: &LocalAuthority| {
        let leaf = signer.leaf("127.0.0.1").expect("signed");
        verifier
            .verify_server_cert(
                &leaf.chain[0],
                &[],
                &ServerName::try_from("127.0.0.1".to_owned()).expect("a name"),
                &[],
                UnixTime::now(),
            )
            .is_ok()
    };
    assert!(accepted(&first));
    assert!(accepted(&again));
    assert!(accepted(&reordered));
    assert!(!accepted(&other), "another secret's authority is trusted");
}

#[test]
fn a_derived_authority_vouches_only_for_its_hosts_and_its_window_is_fixed() {
    let ca = LocalAuthority::derived(
        b"one",
        &hosts(&["127.0.0.1", "*.corp.example", "api.example.test"]),
    )
    .expect("made");
    for yes in ["127.0.0.1", "api.corp.example", "api.example.test"] {
        assert!(vouches(&ca, yes), "{yes}");
    }
    for no in ["evil.example", "127.0.0.2", "::1", "example.test"] {
        assert!(!vouches(&ca, no), "{no}");
    }
    assert_eq!(ca.not_after(), 4_859_740_800);
}

#[test]
fn the_authority_and_the_certificates_it_signs_use_ecdsa_p256_which_schannel_reads() {
    const ECDSA_SHA256: &[u8] = &[0x2a, 0x86, 0x48, 0xce, 0x3d, 0x04, 0x03, 0x02];
    const P256: &[u8] = &[0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07];
    const ED25519: &[u8] = &[0x06, 0x03, 0x2b, 0x65, 0x70];
    for ca in [
        LocalAuthority::derived(b"a secret", &hosts(&["127.0.0.1"])).expect("made"),
        LocalAuthority::random(Some(&hosts(&["127.0.0.1"]))).expect("made"),
    ] {
        let root = der_of(&ca);
        let leaf = ca.leaf("127.0.0.1").expect("signed").chain.remove(0);
        for (which, der) in [("authority", &root), ("leaf", &leaf)] {
            assert!(
                contains(der.as_ref(), ECDSA_SHA256),
                "{which} is not signed with ECDSA/SHA-256"
            );
            assert!(contains(der.as_ref(), P256), "{which} has no P-256 key");
            assert!(!contains(der.as_ref(), ED25519), "{which} uses Ed25519");
        }
    }
}
