//! Reading a client identity: PKCS#12 of any size, with or without a password, PEM with the key encrypted or not, and a refusal
//! that names its cause.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a test names what it uses from std"
)]

mod common;

use canoa_proxy::identity::{Identity, IdentityError};
use common::{client, pem, pkcs12};
use p12_keystore::EncryptionAlgorithm;

const AES: EncryptionAlgorithm = EncryptionAlgorithm::PbeWithHmacSha256AndAes256;

#[test]
fn a_pkcs12_file_gives_its_chain_leaf_first_and_its_key() {
    let made = client("alice", 0);
    let file = pkcs12(&made.chain, &made.key, "s3cret", AES);
    let identity = Identity::from_pkcs12(&file, "s3cret").expect("opens");
    assert_eq!(identity.chain().len(), 3);
    assert_eq!(identity.chain()[0].as_ref(), made.chain[0].as_slice());
    assert_eq!(identity.chain()[2].as_ref(), made.chain[2].as_slice());
}

#[test]
fn a_pkcs12_file_with_an_empty_password_opens() {
    let made = client("alice", 0);
    let file = pkcs12(&made.chain, &made.key, "", AES);
    Identity::from_pkcs12(&file, "").expect("an empty password is a password");
}

#[test]
fn the_older_triple_des_container_opens() {
    let made = client("alice", 0);
    let file = pkcs12(
        &made.chain,
        &made.key,
        "old",
        EncryptionAlgorithm::PbeWithShaAnd3KeyTripleDesCbc,
    );
    Identity::from_pkcs12(&file, "old").expect("opens");
}

#[test]
fn a_large_pkcs12_file_with_a_long_chain_opens() {
    let made = client("alice", 70_000);
    let file = pkcs12(&made.chain, &made.key, "big", AES);
    assert!(file.len() > 200_000, "the file is {} bytes", file.len());
    let identity = Identity::from_pkcs12(&file, "big").expect("no size limit");
    assert_eq!(identity.chain().len(), 3);
}

#[test]
fn an_identity_says_whose_certificate_it_is_and_until_when_and_nothing_of_its_key() {
    let made = client("alice", 0);
    let file = pkcs12(&made.chain, &made.key, "s3cret", AES);
    let identity = Identity::from_pkcs12(&file, "s3cret").expect("opens");
    let summary = identity.summary().expect("readable");
    assert_eq!(summary.subject, "CN=alice");
    assert_eq!(summary.issuer, "CN=client intermediate");
    assert_eq!(summary.not_after, "4096-01-01");
    assert_eq!(summary.not_before, "1975-01-01");
    assert!(!summary.expired);
    let shown = format!("{summary:?} {identity:?}");
    assert!(!shown.contains("s3cret"), "{shown}");
}

#[test]
fn a_certificate_past_its_end_date_is_said_to_be_expired() {
    let key = rcgen::KeyPair::generate().expect("a key");
    let mut params = rcgen::CertificateParams::default();
    params
        .distinguished_name
        .push(rcgen::DnType::CommonName, "old");
    params.not_before = rcgen::date_time_ymd(2000, 1, 1);
    params.not_after = rcgen::date_time_ymd(2001, 2, 3);
    let certificate = params.self_signed(&key).expect("signs");
    let mut text = pem("CERTIFICATE", certificate.der());
    text.push_str(&pem("PRIVATE KEY", &key.serialize_der()));
    let summary = Identity::from_pem(&text, "")
        .expect("opens")
        .summary()
        .expect("readable");
    assert_eq!(summary.not_after, "2001-02-03");
    assert!(summary.expired);
}

#[test]
fn a_wrong_password_is_refused_by_name() {
    let made = client("alice", 0);
    let file = pkcs12(&made.chain, &made.key, "right", AES);
    let error = Identity::from_pkcs12(&file, "wrong").expect_err("refused");
    assert_eq!(error, IdentityError::WrongPassword);
    assert!(error.to_string().contains("password"), "{error}");
    let empty = Identity::from_pkcs12(&file, "").expect_err("an empty password is not it");
    assert_eq!(empty, IdentityError::WrongPassword);
}

#[test]
fn a_key_that_belongs_to_no_certificate_is_refused_by_name() {
    let made = client("alice", 0);
    let other = client("mallory", 0);
    let file = pkcs12(&made.chain, &other.key, "pw", AES);
    let error = Identity::from_pkcs12(&file, "pw").expect_err("refused");
    assert_eq!(error, IdentityError::KeyMismatch);
    assert!(error.to_string().contains("differ"), "{error}");
}

#[test]
fn pem_with_the_chain_and_a_plain_key_opens_and_the_key_may_come_first() {
    let made = client("alice", 0);
    let mut text = pem("PRIVATE KEY", &made.key);
    for der in &made.chain {
        text.push_str(&pem("CERTIFICATE", der));
    }
    let identity = Identity::from_pem(&text, "").expect("opens");
    assert_eq!(identity.chain().len(), 3);
    assert_eq!(identity.chain()[0].as_ref(), made.chain[0].as_slice());
}

#[test]
fn pem_whose_line_breaks_were_lost_in_a_one_line_field_still_opens() {
    let made = client("alice", 0);
    let mut text = String::new();
    for der in &made.chain {
        text.push_str(&pem("CERTIFICATE", der));
    }
    text.push_str(&pem("PRIVATE KEY", &made.key));
    let one_line = text.replace('\n', "");
    Identity::load(&one_line, "").expect("opens");
}

#[test]
fn a_wrong_password_that_leaves_right_padding_is_still_a_wrong_password() {
    use pkcs8::der::asn1::OctetStringRef;
    use pkcs8::der::{Decode as _, Encode as _};
    let made = client("alice", 0);
    let info = pkcs8::PrivateKeyInfoRef::from_der(&made.key).expect("a key");
    let sealed = info.encrypt("key-pw").expect("encrypts");
    // What the wrong password makes of the bytes, padded as it should be: no structure at all, and one that holds no key.
    for left in [
        &b"\xd4\x05 these are not a key"[..],
        b"\x30\x14 these are not a key",
    ] {
        let mut key =
            pkcs8::EncryptedPrivateKeyInfoRef::from_der(sealed.as_bytes()).expect("a key");
        let bytes = key
            .encryption_algorithm
            .encrypt("nope", left)
            .expect("encrypts");
        key.encrypted_data = OctetStringRef::new(&bytes).expect("bytes");
        let mut text = pem("ENCRYPTED PRIVATE KEY", &key.to_der().expect("encodes"));
        for der in &made.chain {
            text.push_str(&pem("CERTIFICATE", der));
        }
        assert_eq!(
            Identity::from_pem(&text, "nope").expect_err("refused"),
            IdentityError::WrongPassword,
            "{left:02x?}"
        );
    }
}

#[test]
fn an_encrypted_pem_key_opens_with_its_password_and_a_wrong_one_is_refused() {
    use pkcs8::der::Decode as _;
    let made = client("alice", 0);
    let info = pkcs8::PrivateKeyInfoRef::from_der(&made.key).expect("a key");
    let encrypted = info.encrypt("key-pw").expect("encrypts");
    let mut text = pem("ENCRYPTED PRIVATE KEY", encrypted.as_bytes());
    for der in &made.chain {
        text.push_str(&pem("CERTIFICATE", der));
    }
    Identity::from_pem(&text, "key-pw").expect("opens");
    assert_eq!(
        Identity::from_pem(&text, "nope").expect_err("refused"),
        IdentityError::WrongPassword
    );
}

#[test]
fn a_file_with_no_key_or_no_certificate_is_refused_by_name() {
    let made = client("alice", 0);
    let certificates_only = pem("CERTIFICATE", &made.chain[0]);
    assert_eq!(
        Identity::from_pem(&certificates_only, "").expect_err("refused"),
        IdentityError::NoPrivateKey
    );
    let key_only = pem("PRIVATE KEY", &made.key);
    assert_eq!(
        Identity::from_pem(&key_only, "").expect_err("refused"),
        IdentityError::NoCertificate
    );
}

#[test]
fn text_that_is_neither_pem_nor_a_pkcs12_file_is_unreadable() {
    assert!(matches!(
        Identity::load("this is not an identity", ""),
        Err(IdentityError::Unreadable(_))
    ));
    let garbage = data_encoding::BASE64.encode(b"definitely not a pkcs12 file");
    assert!(matches!(
        Identity::load(&garbage, ""),
        Err(IdentityError::Unreadable(_))
    ));
}

#[test]
fn a_pkcs12_file_given_as_base64_with_line_breaks_opens() {
    let made = client("alice", 0);
    let file = pkcs12(&made.chain, &made.key, "pw", AES);
    let text = data_encoding::BASE64_MIME.encode(&file);
    Identity::load(&text, "pw").expect("opens");
}
