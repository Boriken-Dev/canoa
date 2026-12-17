//! The certificate authority the proxy signs with when it ends TLS for the hosts an identity names.
//!
//! Its key (ECDSA P-256) is derived from a secret the host made once and keeps in its store, so its key and name are the same at
//! every start and a program that trusts it keeps trusting it (its certificate is signed afresh, with the same key, each start). The
//! authority is limited by a critical name constraint to the hosts the identities name: a program that trusts it cannot be given a
//! certificate for any other host, and the key is never written anywhere. A certificate for a host is made when a program first
//! connects to it and kept until shortly before it expires. The authority itself is [`canoa::local_authority::LocalAuthority`]; this
//! module adds the files a program is given to trust it by.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "files are std's"
)]

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use canoa::local_authority::LocalAuthority;
use rustls::ServerConfig;

/// The authority, and what it has signed.
#[derive(Debug)]
pub struct Authority {
    inner: LocalAuthority,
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

impl Authority {
    /// The authority `secret` and `hosts` make: the same one every time. It vouches for `hosts` (names, `*.name`s and addresses)
    /// and for nothing else.
    ///
    /// # Errors
    ///
    /// No host is named, or the key or the certificate could not be made.
    pub fn derive(secret: &[u8], hosts: &[String]) -> Result<Self, String> {
        Ok(Self {
            inner: LocalAuthority::derived(secret, hosts)?,
        })
    }

    /// The authority's certificate, which is all a program is given of it.
    #[must_use]
    pub fn certificate_pem(&self) -> &str {
        self.inner.certificate_pem()
    }

    /// The authority's certificate and then every root the operating system trusts: what a program that takes the place of its own
    /// roots with a file is given, so it still reaches every host the proxy does not end.
    #[must_use]
    pub fn with_system_roots(&self) -> String {
        self.inner.with_system_roots()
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
        replace(&files.only, self.certificate_pem().as_bytes())?;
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
        self.inner.answer(host)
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
