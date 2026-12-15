//! Certificates and identities the tests make as they run: nothing a test reads is a file in the repository.
#![allow(
    dead_code,
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "each test file uses some of these, and a test names what it uses from std"
)]

use p12_keystore::{
    Certificate, EncryptionAlgorithm, KeyStore, KeyStoreEntry, PrivateKey, PrivateKeyChain,
};
use rcgen::{
    BasicConstraints, CertificateParams, CustomExtension, DistinguishedName, DnType,
    ExtendedKeyUsagePurpose, IsCa, Issuer, KeyPair, KeyUsagePurpose, SanType,
};

/// A certificate with the key that signed it: an authority, or a leaf.
pub struct Made {
    /// The certificate, DER.
    pub der: Vec<u8>,
    /// Its key, PKCS#8 DER.
    pub key: Vec<u8>,
}

/// Extra bytes in a certificate, as an extension nothing reads, so a chain can be made large.
fn padding(bytes: usize) -> CustomExtension {
    let mut content = vec![0x04, 0x83];
    content.extend_from_slice(&u32::try_from(bytes).expect("small").to_be_bytes()[1..]);
    content.resize(content.len() + bytes, 0x5a);
    CustomExtension::from_oid_content(&[1, 3, 6, 1, 4, 1, 99_999, 1], content)
}

fn name(common: &str) -> DistinguishedName {
    let mut name = DistinguishedName::new();
    name.push(DnType::CommonName, common);
    name
}

/// A self-signed authority named `common`, whose certificate carries `pad` extra bytes.
pub fn authority(common: &str, pad: usize) -> (Made, CertificateParams, KeyPair) {
    let key = KeyPair::generate().expect("a key");
    let mut params = CertificateParams::default();
    params.distinguished_name = name(common);
    params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    params.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
    if pad > 0 {
        params.custom_extensions.push(padding(pad));
    }
    let certificate = params.self_signed(&key).expect("signs");
    (
        Made {
            der: certificate.der().to_vec(),
            key: key.serialize_der(),
        },
        params,
        key,
    )
}

/// A certificate signed by `(params, key)`; `server` makes it a server's (named `names`) and otherwise a client's.
pub fn leaf(
    common: &str,
    names: &[&str],
    server: bool,
    issuer: (&CertificateParams, &KeyPair),
    pad: usize,
) -> Made {
    let key = KeyPair::generate().expect("a key");
    let mut params = CertificateParams::default();
    params.distinguished_name = name(common);
    params.subject_alt_names = names
        .iter()
        .map(|each| match each.parse::<std::net::IpAddr>() {
            Ok(address) => SanType::IpAddress(address),
            Err(_) => SanType::DnsName((*each).to_owned().try_into().expect("a name")),
        })
        .collect();
    params.extended_key_usages = vec![if server {
        ExtendedKeyUsagePurpose::ServerAuth
    } else {
        ExtendedKeyUsagePurpose::ClientAuth
    }];
    params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
    if pad > 0 {
        params.custom_extensions.push(padding(pad));
    }
    let certificate = params
        .signed_by(&key, &Issuer::from_params(issuer.0, issuer.1))
        .expect("signs");
    Made {
        der: certificate.der().to_vec(),
        key: key.serialize_der(),
    }
}

/// A client's certificate and the authority that signed it.
pub struct Client {
    /// The leaf, then the intermediate, then the root.
    pub chain: Vec<Vec<u8>>,
    /// The leaf's key, PKCS#8 DER.
    pub key: Vec<u8>,
    /// The root, which a server that asks for the certificate trusts.
    pub root: Vec<u8>,
}

/// A client certificate under an intermediate under a root, each with `pad` extra bytes.
pub fn client(common: &str, pad: usize) -> Client {
    let (root, root_params, root_key) = authority("client root", pad);
    let (intermediate_made, intermediate_params, intermediate_key) = {
        let key = KeyPair::generate().expect("a key");
        let mut params = CertificateParams::default();
        params.distinguished_name = name("client intermediate");
        params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        params.key_usages = vec![KeyUsagePurpose::KeyCertSign];
        if pad > 0 {
            params.custom_extensions.push(padding(pad));
        }
        let certificate = params
            .signed_by(&key, &Issuer::from_params(&root_params, &root_key))
            .expect("signs");
        (
            Made {
                der: certificate.der().to_vec(),
                key: key.serialize_der(),
            },
            params,
            key,
        )
    };
    let leaf = leaf(
        common,
        &[],
        false,
        (&intermediate_params, &intermediate_key),
        pad,
    );
    Client {
        chain: vec![leaf.der, intermediate_made.der, root.der.clone()],
        key: leaf.key,
        root: root.der,
    }
}

/// `chain` and `key` as a PKCS#12 file under `password`.
pub fn pkcs12(chain: &[Vec<u8>], key: &[u8], password: &str, how: EncryptionAlgorithm) -> Vec<u8> {
    pkcs12_with(chain, key, password, how, &[])
}

/// The same file, which also holds the certificates `others` (a bundle of authorities, as a person's export often is).
pub fn pkcs12_with(
    chain: &[Vec<u8>],
    key: &[u8],
    password: &str,
    how: EncryptionAlgorithm,
    others: &[Vec<u8>],
) -> Vec<u8> {
    let certificates = chain
        .iter()
        .map(|der| Certificate::from_der(der).expect("a certificate"));
    let mut store = KeyStore::new();
    store.add_entry(
        "client",
        KeyStoreEntry::PrivateKeyChain(PrivateKeyChain::new(
            vec![1_u8, 2, 3, 4],
            PrivateKey::from_der(key).expect("a key"),
            certificates,
        )),
    );
    for (at, der) in others.iter().enumerate() {
        store.add_entry(
            &format!("other {at}"),
            KeyStoreEntry::Certificate(Certificate::from_der(der).expect("a certificate")),
        );
    }
    store
        .writer(password)
        .encryption_algorithm(how)
        .write()
        .expect("writes")
}

/// `der` as a PEM block.
pub fn pem(label: &str, der: &[u8]) -> String {
    let body = data_encoding::BASE64.encode(der);
    let mut text = format!("-----BEGIN {label}-----\n");
    for line in body.as_bytes().chunks(64) {
        text.push_str(std::str::from_utf8(line).expect("ascii"));
        text.push('\n');
    }
    text.push_str(&format!("-----END {label}-----\n"));
    text
}
