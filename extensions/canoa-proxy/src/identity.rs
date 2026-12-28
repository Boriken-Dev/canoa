//! A client identity: the certificate chain and private key the proxy presents to a service that asks for a client certificate.
//!
//! The person gives it as the text of a secret: PEM (the chain and the key, the key encrypted or not) or a PKCS#12 file as base64.
//! A PKCS#12 file has no size limit here, may have an empty password, and is read whatever its container: AES-256 with HMAC-SHA-256
//! or the older triple-DES and RC2 forms. A refusal names its cause ([`IdentityError`]) and never quotes the file or its password.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "a program's own text and the crates it reads with are std's"
)]

use std::sync::Arc;

use p12_keystore::error::Error as Pkcs12Error;
use p12_keystore::{Certificate, Pkcs12Archive};
use rustls::RootCertStore;
use rustls::client::ClientConfig;
#[allow(
    deprecated,
    reason = "rustls deprecates the ring provider from 0.23.48; Canoa stays on it"
)]
use rustls::crypto::ring::default_provider;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use rustls::sign::CertifiedKey;

/// Why an identity could not be used. No variant holds the file's content or its password.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum IdentityError {
    /// The text is neither PEM nor base64 of a PKCS#12 file, or the file is damaged.
    Unreadable(String),
    /// The password does not open the file (or, for a PEM key, the key).
    WrongPassword,
    /// The file holds no private key.
    NoPrivateKey,
    /// The file holds no certificate.
    NoCertificate,
    /// No certificate of the file belongs to its private key.
    KeyMismatch,
    /// The file uses an algorithm this proxy does not implement.
    Unsupported(String),
}

impl core::fmt::Display for IdentityError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Unreadable(why) => write!(f, "the identity file cannot be read: {why}"),
            Self::WrongPassword => f.write_str("the identity's password is wrong"),
            Self::NoPrivateKey => f.write_str("the identity file holds no private key"),
            Self::NoCertificate => f.write_str("the identity file holds no certificate"),
            Self::KeyMismatch => f.write_str(
                "the private key and the certificate of the identity file differ: no certificate belongs to the key",
            ),
            Self::Unsupported(what) => {
                write!(f, "the identity file uses {what}, which is not supported")
            }
        }
    }
}

impl core::error::Error for IdentityError {}

/// What a person is shown of an identity: whose certificate it is and until when. Never the key or the password.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Summary {
    /// The leaf certificate's subject, as `CN=alice, O=Example`.
    pub subject: String,
    /// Who issued it, in the same form.
    pub issuer: String,
    /// The first day it is valid, `YYYY-MM-DD` (UTC).
    pub not_before: String,
    /// The last day it is valid, `YYYY-MM-DD` (UTC).
    pub not_after: String,
    /// Whether it is outside its validity now.
    pub expired: bool,
}

/// A certificate chain, leaf first, and the private key of its leaf.
pub struct Identity {
    chain: Vec<CertificateDer<'static>>,
    key: PrivateKeyDer<'static>,
}

impl core::fmt::Debug for Identity {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Identity")
            .field("certificates", &self.chain.len())
            .finish_non_exhaustive()
    }
}

impl Identity {
    /// The identity a secret's `text` holds: PEM when it holds a `-----BEGIN` line, otherwise base64 of a PKCS#12 file (line breaks
    /// and spaces ignored). `password` opens the PKCS#12 file or the PEM key; an empty one is a password like any other.
    ///
    /// # Errors
    ///
    /// [`IdentityError`] names why it could not be used.
    pub fn load(text: &str, password: &str) -> Result<Self, IdentityError> {
        if text.contains("-----BEGIN") {
            return Self::from_pem(text, password);
        }
        let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
        let bytes = data_encoding::BASE64_NOPAD
            .decode(compact.trim_end_matches('=').as_bytes())
            .map_err(|_| IdentityError::Unreadable("it is neither PEM nor base64".to_owned()))?;
        Self::from_pkcs12(&bytes, password)
    }

    /// The identity a PKCS#12 file holds.
    ///
    /// # Errors
    ///
    /// [`IdentityError`] names why it could not be used.
    pub fn from_pkcs12(file: &[u8], password: &str) -> Result<Self, IdentityError> {
        let archive = Pkcs12Archive::from_pkcs12(file, password).map_err(read_error)?;
        let key = archive.keys.first().ok_or(IdentityError::NoPrivateKey)?;
        let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key.key.as_der().to_vec()));
        let certs = archive
            .certs
            .iter()
            .map(|bag| CertificateDer::from(bag.cert.as_der().to_vec()))
            .collect();
        Self::assemble(certs, key)
    }

    /// The identity PEM text holds: certificates (`CERTIFICATE`) and one private key (`PRIVATE KEY`, `RSA PRIVATE KEY`,
    /// `EC PRIVATE KEY` or `ENCRYPTED PRIVATE KEY`, whose password is `password`).
    ///
    /// # Errors
    ///
    /// [`IdentityError`] names why it could not be used.
    pub fn from_pem(text: &str, password: &str) -> Result<Self, IdentityError> {
        let mut certs = Vec::new();
        let mut key = None;
        for (label, body) in pem_blocks(text)? {
            if body.contains("Proc-Type:") {
                return Err(IdentityError::Unsupported(
                    "an OpenSSL-encrypted PEM key (convert it to an `ENCRYPTED PRIVATE KEY`)"
                        .to_owned(),
                ));
            }
            let der = decode_body(&body)?;
            match label.as_str() {
                "CERTIFICATE" => certs.push(CertificateDer::from(der)),
                "PRIVATE KEY" if key.is_none() => {
                    key = Some(PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(der)));
                }
                "RSA PRIVATE KEY" if key.is_none() => {
                    key = Some(PrivateKeyDer::Pkcs1(der.into()));
                }
                "EC PRIVATE KEY" if key.is_none() => {
                    key = Some(PrivateKeyDer::Sec1(der.into()));
                }
                "ENCRYPTED PRIVATE KEY" if key.is_none() => {
                    key = Some(decrypt(&der, password)?);
                }
                _ => {}
            }
        }
        Self::assemble(certs, key.ok_or(IdentityError::NoPrivateKey)?)
    }

    /// Puts the certificates in order, the one that belongs to `key` first, then the issuers that follow it, and drops the others.
    fn assemble(
        certs: Vec<CertificateDer<'static>>,
        key: PrivateKeyDer<'static>,
    ) -> Result<Self, IdentityError> {
        if certs.is_empty() {
            return Err(IdentityError::NoCertificate);
        }
        #[allow(
            deprecated,
            reason = "rustls deprecates the ring provider from 0.23.48; Canoa stays on it"
        )]
        let signing = default_provider()
            .key_provider
            .load_private_key(key.clone_key())
            .map_err(|_| IdentityError::Unsupported("a private key algorithm".to_owned()))?;
        let belongs = |cert: &CertificateDer<'static>| {
            // A key the certificate's algorithm cannot be compared with is taken to belong: only a proven difference refuses.
            !matches!(
                CertifiedKey::new(vec![cert.clone()], Arc::clone(&signing)).keys_match(),
                Err(rustls::Error::InconsistentKeys(
                    rustls::InconsistentKeys::KeyMismatch
                ))
            )
        };
        let names: Vec<(String, String)> = certs
            .iter()
            .map(|cert| {
                Certificate::from_der(cert.as_ref())
                    .map(|parsed| (parsed.subject().to_owned(), parsed.issuer().to_owned()))
                    .map_err(|error| IdentityError::Unreadable(error.to_string()))
            })
            .collect::<Result<_, _>>()?;
        let leaf = certs
            .iter()
            .position(belongs)
            .ok_or(IdentityError::KeyMismatch)?;
        let mut used = vec![false; certs.len()];
        used[leaf] = true;
        let mut chain = vec![certs[leaf].clone()];
        let mut at = leaf;
        while let Some(next) = (0..certs.len()).find(|&each| {
            !used[each] && names[each].0 == names[at].1 && names[each].0 != names[at].0
        }) {
            used[next] = true;
            chain.push(certs[next].clone());
            at = next;
        }
        Ok(Self { chain, key })
    }

    /// The certificates, the one the key belongs to first.
    #[must_use]
    pub fn chain(&self) -> &[CertificateDer<'static>] {
        &self.chain
    }

    /// The subject and the validity of the leaf certificate.
    ///
    /// # Errors
    ///
    /// [`IdentityError::Unreadable`] when the certificate cannot be read.
    pub fn summary(&self) -> Result<Summary, IdentityError> {
        let leaf = self.chain.first().ok_or(IdentityError::NoCertificate)?;
        let (_, certificate) = x509_parser::parse_x509_certificate(leaf.as_ref())
            .map_err(|error| IdentityError::Unreadable(error.to_string()))?;
        let validity = certificate.validity();
        let day = |time: &x509_parser::time::ASN1Time| {
            let date = time.to_datetime();
            format!(
                "{:04}-{:02}-{:02}",
                date.year(),
                u8::from(date.month()),
                date.day()
            )
        };
        Ok(Summary {
            subject: certificate.subject().to_string(),
            issuer: certificate.issuer().to_string(),
            not_before: day(&validity.not_before),
            not_after: day(&validity.not_after),
            expired: !validity.is_valid(),
        })
    }

    /// What a TLS connection to a service presents this identity with, trusting `roots` for the service.
    ///
    /// # Errors
    ///
    /// The key cannot sign for TLS.
    pub fn client_config(&self, roots: RootCertStore) -> Result<ClientConfig, String> {
        #[allow(
            deprecated,
            reason = "rustls deprecates the ring provider from 0.23.48; Canoa stays on it"
        )]
        let mut config = ClientConfig::builder_with_provider(Arc::new(default_provider()))
            .with_safe_default_protocol_versions()
            .map_err(|error| error.to_string())?
            .with_root_certificates(roots)
            .with_client_auth_cert(self.chain.clone(), self.key.clone_key())
            .map_err(|error| error.to_string())?;
        config.alpn_protocols = vec![b"http/1.1".to_vec()];
        Ok(config)
    }
}

/// What a failed read of a PKCS#12 file says.
fn read_error(error: Pkcs12Error) -> IdentityError {
    match error {
        Pkcs12Error::MacError(_) | Pkcs12Error::UnpadError => IdentityError::WrongPassword,
        Pkcs12Error::Pkcs5Error(why) if why.to_ascii_lowercase().contains("decrypt") => {
            IdentityError::WrongPassword
        }
        Pkcs12Error::UnsupportedEncryptionScheme | Pkcs12Error::Pkcs5Error(_) => {
            IdentityError::Unsupported("an encryption scheme".to_owned())
        }
        Pkcs12Error::UnsupportedMacAlgorithm => {
            IdentityError::Unsupported("a MAC algorithm".to_owned())
        }
        Pkcs12Error::UnsupportedContentType | Pkcs12Error::UnsupportedCertificateType => {
            IdentityError::Unsupported("a kind of content".to_owned())
        }
        other => IdentityError::Unreadable(other.to_string()),
    }
}

/// The PKCS#8 key an `ENCRYPTED PRIVATE KEY` holds.
fn decrypt(der: &[u8], password: &str) -> Result<PrivateKeyDer<'static>, IdentityError> {
    use pkcs8::der::Decode as _;
    use pkcs8::pkcs5::Error as Pkcs5Error;
    use pkcs8::{EncryptedPrivateKeyInfoRef, Error, PrivateKeyInfoRef};
    let info = EncryptedPrivateKeyInfoRef::from_der(der)
        .map_err(|error| IdentityError::Unreadable(error.to_string()))?;
    match info.decrypt(password) {
        // One wrong password in about 256 leaves bytes whose padding happens to be right: what they hold is then no key.
        Ok(document) if PrivateKeyInfoRef::from_der(document.as_bytes()).is_err() => {
            Err(IdentityError::WrongPassword)
        }
        Ok(document) => Ok(PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(
            document.as_bytes().to_vec(),
        ))),
        Err(Error::EncryptedPrivateKey(Pkcs5Error::DecryptFailed) | Error::Asn1(_)) => {
            Err(IdentityError::WrongPassword)
        }
        Err(Error::EncryptedPrivateKey(_)) => Err(IdentityError::Unsupported(
            "an encryption scheme".to_owned(),
        )),
        Err(other) => Err(IdentityError::Unreadable(other.to_string())),
    }
}

/// The `-----BEGIN LABEL-----` blocks of `text`, each with its label and the text between the lines, which may have lost its line
/// breaks (a secret typed into a one-line field arrives as one line).
fn pem_blocks(text: &str) -> Result<Vec<(String, String)>, IdentityError> {
    const BEGIN: &str = "-----BEGIN ";
    let mut blocks = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find(BEGIN) {
        let after = &rest[at + BEGIN.len()..];
        let label_end = after
            .find("-----")
            .ok_or_else(|| IdentityError::Unreadable("a PEM header is not closed".to_owned()))?;
        let label = after[..label_end].to_owned();
        let body_start = &after[label_end + 5..];
        let end_marker = format!("-----END {label}-----");
        let body_end = body_start
            .find(&end_marker)
            .ok_or_else(|| IdentityError::Unreadable(format!("no `{end_marker}` follows")))?;
        blocks.push((label, body_start[..body_end].to_owned()));
        rest = &body_start[body_end + end_marker.len()..];
    }
    Ok(blocks)
}

/// The bytes of a PEM block's base64 body.
fn decode_body(body: &str) -> Result<Vec<u8>, IdentityError> {
    let compact: String = body.chars().filter(|c| !c.is_whitespace()).collect();
    data_encoding::BASE64_NOPAD
        .decode(compact.trim_end_matches('=').as_bytes())
        .map_err(|_| IdentityError::Unreadable("a PEM block is not base64".to_owned()))
}
