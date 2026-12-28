//! A name-constrained certificate authority for TLS this computer ends itself, and the certificates it signs for the hosts a program
//! connects to.
//!
//! The authority's certificate carries a critical name constraint that permits exactly the hosts it was made for, so a program that
//! trusts it cannot be shown a certificate for any other host, and its key is held in memory only. Its key is either made at random
//! ([`LocalAuthority::random`]) or derived from a secret ([`LocalAuthority::derived`]), which makes the authority the same at every
//! start. A certificate for a host is made the first time it is asked for and made again a day before it ends.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "clocks and the system's roots are std's"
)]

use core::net::IpAddr;
use core::time::Duration;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use rcgen::{
    BasicConstraints, CertificateParams, CidrSubnet, DistinguishedName, DnType,
    ExtendedKeyUsagePurpose, GeneralSubtree, IsCa, Issuer, KeyPair, KeyUsagePurpose,
    NameConstraints, SanType, SerialNumber,
};
use rustls::ServerConfig;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use sha2::{Digest as _, Sha256};
use time::OffsetDateTime;

/// How long a random authority is valid: far longer than a process runs, since its key goes with the process.
const RANDOM_VALID: Duration = Duration::from_secs(5 * 365 * 24 * 3600);
/// How long a certificate for one host is valid, at most: never past the authority's own end.
pub const LEAF_VALID: Duration = Duration::from_secs(30 * 24 * 3600);
/// How long before a certificate ends it is made again instead of being reused.
pub const LEAF_REFRESH: Duration = Duration::from_secs(24 * 3600);
/// A derived authority's window, fixed so that the same secret and hosts make the same certificate: 2024-01-01 to 2124-01-01.
const DERIVED_BEGINS: i64 = 1_704_067_200;
const DERIVED_ENDS: i64 = 4_859_740_800;
/// What a derived key's hash starts with; changing it changes every derived key.
const DERIVED_KEY_LABEL: &[u8] = b"canoa-proxy authority key\0";
/// A name no one can reach (RFC 6761), allowed in a constraint that has to name some DNS name when only addresses are given, so that
/// the authority cannot vouch for any.
const NO_NAME: &str = "canoa.invalid";

/// An authority, and the certificates it has signed.
pub struct LocalAuthority {
    issuer: Issuer<'static, KeyPair>,
    certificate_pem: String,
    not_after: OffsetDateTime,
    /// What answers a program's TLS for each host, made when first asked.
    answers: Mutex<HashMap<String, Answer>>,
    /// How many certificates were made.
    made: Mutex<usize>,
}

/// A configuration and when its certificate ends.
struct Answer {
    config: Arc<ServerConfig>,
    expires: i64,
}

impl core::fmt::Debug for LocalAuthority {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("LocalAuthority").finish_non_exhaustive()
    }
}

/// A certificate for one host, signed by an authority, and its key.
#[derive(Debug)]
#[non_exhaustive]
pub struct Leaf {
    /// The certificate: the chain a server sends, leaf only.
    pub chain: Vec<CertificateDer<'static>>,
    /// The certificate's own key (ECDSA P-256), PKCS#8.
    pub key: PrivateKeyDer<'static>,
    /// When the certificate ends, in seconds since the Unix epoch.
    pub expires: i64,
}

fn moment(seconds: i64) -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(seconds).unwrap_or(OffsetDateTime::UNIX_EPOCH)
}

/// Seconds since the Unix epoch.
#[must_use]
pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|elapsed| i64::try_from(elapsed.as_secs()).ok())
        .unwrap_or(0)
}

/// `duration` in whole seconds, saturating.
#[must_use]
pub fn seconds(duration: Duration) -> i64 {
    i64::try_from(duration.as_secs()).unwrap_or(i64::MAX)
}

/// `hosts` as the constraint compares them: no trailing dot, lower case, sorted, each once.
fn normalized(hosts: &[String]) -> Vec<String> {
    let mut names: Vec<String> = hosts
        .iter()
        .map(|host| host.trim_end_matches('.').to_ascii_lowercase())
        .collect();
    names.sort();
    names.dedup();
    names
}

/// The name constraint that limits an authority to `hosts` (a name, `*.name` for the name and what is under it, or an address): each
/// name is permitted with everything under it (a DNS constraint cannot stop short of that), each address alone. A kind of name none
/// is given of is excluded outright, since a constraint says nothing of a kind it does not mention.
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
        digest.update(DERIVED_KEY_LABEL);
        digest.update([round]);
        digest.update(secret);
        if let Ok(key) = p256::SecretKey::from_slice(&digest.finalize()) {
            let der = key.to_pkcs8_der().map_err(|error| error.to_string())?;
            return KeyPair::try_from(der.as_bytes()).map_err(|error| error.to_string());
        }
    }
    Err("no key could be made from the secret".to_owned())
}

/// What every authority is: the right to sign certificates for hosts and nothing below them, and, when `hosts` names them, no right
/// to vouch for any host but those.
fn authority(common_name: &str, hosts: Option<&[String]>) -> CertificateParams {
    let mut params = CertificateParams::default();
    let mut name = DistinguishedName::new();
    name.push(DnType::CommonName, common_name);
    params.distinguished_name = name;
    params.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
    params.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
    params.name_constraints = hosts.map(constraints);
    params
}

impl LocalAuthority {
    /// A new authority with a key made now, limited to `hosts` when given (names, `*.name`s and addresses) and to none when not, that
    /// exists only in this process. Its certificate is valid from a day ago, for a clock a little behind, for five years.
    ///
    /// # Errors
    ///
    /// `hosts` is given and empty, or the key or the certificate could not be made.
    pub fn random(hosts: Option<&[String]>) -> Result<Self, String> {
        if hosts.is_some_and(<[String]>::is_empty) {
            return Err(
                "an authority limited to hosts needs the hosts it is to vouch for".to_owned(),
            );
        }
        let key = KeyPair::generate().map_err(|error| error.to_string())?;
        let mut params = authority(
            if hosts.is_some() {
                "Canoa proxy (limited to the hosts a profile names, this run)"
            } else {
                "Canoa proxy (this run)"
            },
            hosts,
        );
        params.not_before = moment(now() - 24 * 3600);
        params.not_after = moment(now() + seconds(RANDOM_VALID));
        Self::made_of(params, key)
    }

    /// The authority `secret` and `hosts` make: the same one every time, with an ECDSA P-256 key, limited to `hosts` (in any order and
    /// case) and valid from 2024-01-01 to 2124-01-01.
    ///
    /// # Errors
    ///
    /// `hosts` is empty, or the key or the certificate could not be made.
    pub fn derived(secret: &[u8], hosts: &[String]) -> Result<Self, String> {
        if hosts.is_empty() {
            return Err("an authority needs the hosts it is to vouch for".to_owned());
        }
        let hosts = normalized(hosts);
        let key = derived_key(secret)?;
        let mut params = authority("Canoa local proxy", Some(hosts.as_slice()));
        params.serial_number = Some(SerialNumber::from_slice(&[1]));
        params.not_before = moment(DERIVED_BEGINS);
        params.not_after = moment(DERIVED_ENDS);
        Self::made_of(params, key)
    }

    fn made_of(params: CertificateParams, key: KeyPair) -> Result<Self, String> {
        let not_after = params.not_after;
        let certificate_pem = params
            .clone()
            .self_signed(&key)
            .map_err(|error| error.to_string())?
            .pem();
        Ok(Self {
            issuer: Issuer::new(params, key),
            certificate_pem,
            not_after,
            answers: Mutex::new(HashMap::new()),
            made: Mutex::new(0),
        })
    }

    /// The authority's certificate as PEM, which is all a program is given of it.
    #[must_use]
    pub fn certificate_pem(&self) -> &str {
        &self.certificate_pem
    }

    /// The authority's certificate and then every root the operating system trusts: what a program that takes the place of its own
    /// roots with a file is given, so it still reaches every host the authority does not vouch for.
    #[must_use]
    pub fn with_system_roots(&self) -> String {
        let mut text = self.certificate_pem.clone();
        for root in rustls_native_certs::load_native_certs().certs {
            text.push_str(&pem("CERTIFICATE", root.as_ref()));
        }
        text
    }

    /// What answers a program's TLS for `host` (a name or an address): a certificate with a key of its own, made the first time and
    /// made again a day before it ends, ALPN `http/1.1`.
    ///
    /// # Errors
    ///
    /// The host is no name a certificate can carry, or signing failed.
    pub fn answer(&self, host: &str) -> Result<Arc<ServerConfig>, String> {
        self.answer_at(host, now())
    }

    /// [`answer`](Self::answer) as it is at `at` (seconds since the Unix epoch).
    ///
    /// # Errors
    ///
    /// As [`answer`](Self::answer).
    pub fn answer_at(&self, host: &str, at: i64) -> Result<Arc<ServerConfig>, String> {
        let name = host.trim_end_matches('.').to_ascii_lowercase();
        let mut held = self.answers.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(answer) = held.get(&name)
            && answer.expires - seconds(LEAF_REFRESH) > at
        {
            return Ok(Arc::clone(&answer.config));
        }
        let leaf = self.leaf_at(&name, at)?;
        #[allow(
            deprecated,
            reason = "rustls deprecates the ring provider from 0.23.48; Canoa stays on it"
        )]
        let mut config =
            ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
                .with_safe_default_protocol_versions()
                .map_err(|error| error.to_string())?
                .with_no_client_auth()
                .with_single_cert(leaf.chain, leaf.key)
                .map_err(|error| error.to_string())?;
        config.alpn_protocols = vec![b"http/1.1".to_vec()];
        let config = Arc::new(config);
        held.insert(
            name,
            Answer {
                config: Arc::clone(&config),
                expires: leaf.expires,
            },
        );
        Ok(config)
    }

    /// How many certificates this authority has made.
    #[must_use]
    pub fn made(&self) -> usize {
        *self.made.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A certificate for `host` with a key made now, whatever has been kept. A host the authority is limited away from is signed all
    /// the same, and refused by whoever checks the constraint.
    ///
    /// # Errors
    ///
    /// The host is no name a certificate can carry, or signing failed.
    pub fn leaf(&self, host: &str) -> Result<Leaf, String> {
        self.leaf_at(host, now())
    }

    /// [`leaf`](Self::leaf) as it is at `at` (seconds since the Unix epoch): valid from a day before and for [`LEAF_VALID`], never
    /// past the end of the authority.
    ///
    /// # Errors
    ///
    /// As [`leaf`](Self::leaf).
    pub fn leaf_at(&self, host: &str, at: i64) -> Result<Leaf, String> {
        let address = host.parse::<IpAddr>();
        let named = !host.is_empty()
            && host
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_'));
        if address.is_err() && !named {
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
        let ends = (at + seconds(LEAF_VALID)).min(self.not_after.unix_timestamp());
        params.not_before = moment(at - 24 * 3600);
        params.not_after = moment(ends);
        let key = KeyPair::generate().map_err(|error| error.to_string())?;
        let certificate = params
            .signed_by(&key, &self.issuer)
            .map_err(|error| error.to_string())?;
        *self.made.lock().unwrap_or_else(PoisonError::into_inner) += 1;
        Ok(Leaf {
            chain: vec![certificate.der().clone()],
            key: PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key.serialize_der())),
            expires: ends,
        })
    }

    /// When the authority's certificate ends, in seconds since the Unix epoch.
    #[must_use]
    pub fn not_after(&self) -> i64 {
        self.not_after.unix_timestamp()
    }
}

/// `der` as a PEM block of `label`.
#[must_use]
pub fn pem(label: &str, der: &[u8]) -> String {
    let body = data_encoding::BASE64.encode(der);
    let mut text = format!("-----BEGIN {label}-----\n");
    for line in body.as_bytes().chunks(64) {
        text.push_str(&String::from_utf8_lossy(line));
        text.push('\n');
    }
    text.push_str(&format!("-----END {label}-----\n"));
    text
}

#[cfg(test)]
mod tests;
