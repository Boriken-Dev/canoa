//! The certificate authority the proxy signs with when it ends TLS for the hosts an identity names.
//!
//! Its key (ECDSA P-256) is derived from a secret the host made once and keeps in its store, so its key and name are the same at
//! every start and a program that trusts it keeps trusting it (its certificate is signed afresh, with the same key, each start). The authority is limited by a critical name constraint to the hosts the
//! identities name: a program that trusts it cannot be given a certificate for any other host, and the key is never written
//! anywhere. A certificate for a host is made when a program first connects to it and kept until shortly before it expires.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "clocks, files and the system's roots are std's"
)]

use core::net::IpAddr;
use core::time::Duration;
use std::collections::HashMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use rcgen::{
    BasicConstraints, CertificateParams, CidrSubnet, DistinguishedName, DnType,
    ExtendedKeyUsagePurpose, GeneralSubtree, IsCa, Issuer, KeyPair, KeyUsagePurpose,
    NameConstraints, SanType, SerialNumber,
};
use rustls::ServerConfig;
use rustls::crypto::ring::default_provider;
use rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
use sha2::{Digest as _, Sha256};
use time::OffsetDateTime;

/// How long a certificate for one host is valid.
const LEAF_VALID: Duration = Duration::from_secs(30 * 24 * 3600);
/// How long before a certificate expires it is made again instead of being reused.
const LEAF_REFRESH: Duration = Duration::from_secs(24 * 3600);
/// The authority's window, fixed so that the same secret and hosts make the same certificate: 2024-01-01 to 2124-01-01.
const BEGINS: i64 = 1_704_067_200;
const ENDS: i64 = 4_859_740_800;
/// A name no one can reach (RFC 6761), allowed in a constraint that must name some DNS name when only addresses are given.
const NO_NAME: &str = "canoa.invalid";

/// The authority, and what it has signed.
pub struct Authority {
    issuer: Issuer<'static, KeyPair>,
    certificate_pem: String,
    answers: Mutex<HashMap<String, Answer>>,
}

struct Answer {
    config: Arc<ServerConfig>,
    expires: i64,
}

impl core::fmt::Debug for Authority {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Authority").finish_non_exhaustive()
    }
}

/// Where [`Authority::write_trust_files`] wrote what programs are given.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct TrustFiles {
    /// The authority's certificate alone, for a program that adds to its roots (`NODE_EXTRA_CA_CERTS`).
    pub only: PathBuf,
    /// The system's roots and the authority's certificate, for a program that takes the place of its roots with a file
    /// (`SSL_CERT_FILE`, `REQUESTS_CA_BUNDLE`, `CURL_CA_BUNDLE`).
    pub roots: PathBuf,
}

/// The file names inside the folder the trust files go to.
pub const ONLY_FILE: &str = "proxy-ca.pem";
/// See [`ONLY_FILE`].
pub const ROOTS_FILE: &str = "proxy-roots.pem";

fn moment(seconds: i64) -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(seconds).unwrap_or(OffsetDateTime::UNIX_EPOCH)
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|elapsed| i64::try_from(elapsed.as_secs()).ok())
        .unwrap_or(0)
}

fn seconds(duration: Duration) -> i64 {
    i64::try_from(duration.as_secs()).unwrap_or(i64::MAX)
}

/// The name constraint that limits the authority to `hosts` (a name, `*.name` for the name and what is under it, or an address): a
/// name is permitted with everything under it, an address alone, and a kind of name none is given of is excluded outright, since a
/// constraint says nothing of a kind it does not mention.
fn constraints(hosts: &[String]) -> NameConstraints {
    let mut permitted = Vec::new();
    let (mut names, mut v4, mut v6) = (false, false, false);
    for host in hosts {
        let host = host.trim_end_matches('.').to_ascii_lowercase();
        let host = host.strip_prefix("*.").unwrap_or(&host);
        match host.parse::<IpAddr>() {
            Ok(address) => {
                let prefix = if address.is_ipv4() { 32 } else { 128 };
                permitted.push(GeneralSubtree::IpAddress(CidrSubnet::from_addr_prefix(
                    address, prefix,
                )));
                if address.is_ipv4() {
                    v4 = true;
                } else {
                    v6 = true;
                }
            }
            Err(_) => {
                permitted.push(GeneralSubtree::DnsName(host.to_owned()));
                names = true;
            }
        }
    }
    if !names {
        permitted.push(GeneralSubtree::DnsName(NO_NAME.to_owned()));
    }
    let mut excluded = Vec::new();
    if !v4 {
        excluded.push(GeneralSubtree::IpAddress(CidrSubnet::from_v4_prefix(
            [0; 4], 0,
        )));
    }
    if !v6 {
        excluded.push(GeneralSubtree::IpAddress(CidrSubnet::from_v6_prefix(
            [0; 16], 0,
        )));
    }
    NameConstraints {
        permitted_subtrees: permitted,
        excluded_subtrees: excluded,
    }
}

/// An ECDSA P-256 key made from `secret` alone, which every TLS stack reads (Windows' Schannel does not read Ed25519): the scalar is
/// a hash of it, hashed again with a counter in the rare case the hash is no scalar.
fn derived_key(secret: &[u8]) -> Result<KeyPair, String> {
    use p256::pkcs8::EncodePrivateKey as _;
    for round in 0_u8..=u8::MAX {
        let mut digest = Sha256::new();
        digest.update(b"canoa-proxy authority key\0");
        digest.update([round]);
        digest.update(secret);
        if let Ok(key) = p256::SecretKey::from_slice(&digest.finalize()) {
            let der = key.to_pkcs8_der().map_err(|error| error.to_string())?;
            return KeyPair::try_from(der.as_bytes()).map_err(|error| error.to_string());
        }
    }
    Err("no key could be made from the secret".to_owned())
}

impl Authority {
    /// The authority `secret` and `hosts` make: the same one every time. It vouches for `hosts` (names, `*.name`s and addresses)
    /// and for nothing else.
    ///
    /// # Errors
    ///
    /// No host is named, or the key or the certificate could not be made.
    pub fn derive(secret: &[u8], hosts: &[String]) -> Result<Self, String> {
        if hosts.is_empty() {
            return Err("an authority needs the hosts it is to vouch for".to_owned());
        }
        let mut hosts: Vec<String> = hosts
            .iter()
            .map(|host| host.trim_end_matches('.').to_ascii_lowercase())
            .collect();
        hosts.sort();
        hosts.dedup();
        let key = derived_key(secret)?;
        let mut params = CertificateParams::default();
        let mut name = DistinguishedName::new();
        name.push(DnType::CommonName, "Canoa local proxy");
        params.distinguished_name = name;
        params.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
        params.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
        params.name_constraints = Some(constraints(&hosts));
        params.serial_number = Some(SerialNumber::from_slice(&[1]));
        params.not_before = moment(BEGINS);
        params.not_after = moment(ENDS);
        let certificate_pem = params
            .self_signed(&key)
            .map_err(|error| error.to_string())?
            .pem();
        Ok(Self {
            issuer: Issuer::new(params, key),
            certificate_pem,
            answers: Mutex::new(HashMap::new()),
        })
    }

    /// The authority's certificate, which is all a program is given of it.
    #[must_use]
    pub fn certificate_pem(&self) -> &str {
        &self.certificate_pem
    }

    /// The authority's certificate and then every root the operating system trusts: what a program that takes the place of its own
    /// roots with a file is given, so it still reaches every host the proxy does not end.
    #[must_use]
    pub fn with_system_roots(&self) -> String {
        let mut text = self.certificate_pem.clone();
        for root in rustls_native_certs::load_native_certs().certs {
            text.push_str(&pem("CERTIFICATE", root.as_ref()));
        }
        text
    }

    /// Writes [`ONLY_FILE`] and [`ROOTS_FILE`] into `dir` (made when it is not there), each replaced whole.
    ///
    /// # Errors
    ///
    /// The folder or a file could not be written.
    pub fn write_trust_files(&self, dir: &Path) -> std::io::Result<TrustFiles> {
        std::fs::create_dir_all(dir)?;
        let files = TrustFiles {
            only: dir.join(ONLY_FILE),
            roots: dir.join(ROOTS_FILE),
        };
        replace(&files.only, self.certificate_pem.as_bytes())?;
        replace(&files.roots, self.with_system_roots().as_bytes())?;
        Ok(files)
    }

    /// What answers a program's TLS for `host`: a certificate with a key of its own, made the first time and kept until shortly
    /// before it expires. ALPN is `http/1.1`: the service is spoken to over the same, so a program is not offered more.
    ///
    /// # Errors
    ///
    /// The host is no name a certificate can carry, or signing failed.
    pub fn answer(&self, host: &str) -> Result<Arc<ServerConfig>, String> {
        let name = host.trim_end_matches('.').to_ascii_lowercase();
        let at = now();
        let mut held = self.answers.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(answer) = held.get(&name)
            && answer.expires - seconds(LEAF_REFRESH) > at
        {
            return Ok(Arc::clone(&answer.config));
        }
        let (chain, key, expires) = self.leaf(&name, at)?;
        let mut config = ServerConfig::builder_with_provider(Arc::new(default_provider()))
            .with_safe_default_protocol_versions()
            .map_err(|error| error.to_string())?
            .with_no_client_auth()
            .with_single_cert(chain, key)
            .map_err(|error| error.to_string())?;
        config.alpn_protocols = vec![b"http/1.1".to_vec()];
        let config = Arc::new(config);
        held.insert(
            name,
            Answer {
                config: Arc::clone(&config),
                expires,
            },
        );
        Ok(config)
    }

    #[allow(
        clippy::type_complexity,
        reason = "a certificate chain, its key and when it ends are all the caller wants"
    )]
    fn leaf(
        &self,
        host: &str,
        at: i64,
    ) -> Result<
        (
            Vec<rustls::pki_types::CertificateDer<'static>>,
            PrivateKeyDer<'static>,
            i64,
        ),
        String,
    > {
        let named = |name: &str| {
            !name.is_empty()
                && name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_'))
        };
        let address = host.parse::<IpAddr>();
        if address.is_err() && !named(host) {
            return Err(format!("{host} is not a name a certificate can carry"));
        }
        let mut params = CertificateParams::default();
        params.subject_alt_names = vec![match address {
            Ok(address) => SanType::IpAddress(address),
            Err(_) => SanType::DnsName(
                rcgen::string::Ia5String::try_from(host.to_owned())
                    .map_err(|_| format!("{host} is not a name a certificate can carry"))?,
            ),
        }];
        let mut name = DistinguishedName::new();
        name.push(DnType::CommonName, host);
        params.distinguished_name = name;
        params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
        params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
        params.use_authority_key_identifier_extension = true;
        let ends = at + seconds(LEAF_VALID);
        params.not_before = moment(at - 24 * 3600);
        params.not_after = moment(ends);
        let key = KeyPair::generate().map_err(|error| error.to_string())?;
        let certificate = params
            .signed_by(&key, &self.issuer)
            .map_err(|error| error.to_string())?;
        Ok((
            vec![certificate.der().clone()],
            PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key.serialize_der())),
            ends,
        ))
    }
}

/// Writes `bytes` to `path` as a whole file: a program that reads it while it is replaced reads the old one or the new one.
fn replace(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let temporary = path.with_extension("pem.new");
    let mut file = std::fs::File::create(&temporary)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(&temporary, path)
}

/// `der` as a PEM block of `label`.
fn pem(label: &str, der: &[u8]) -> String {
    let body = data_encoding::BASE64.encode(der);
    let mut text = format!("-----BEGIN {label}-----\n");
    for line in body.as_bytes().chunks(64) {
        text.push_str(&String::from_utf8_lossy(line));
        text.push('\n');
    }
    text.push_str(&format!("-----END {label}-----\n"));
    text
}
