//! `network/client_certificates`: the client certificates this host can present, for a profile's network item to offer as a person
//! offers a browser's: which one each pattern of hosts is given. What it lists is what the certificate says of itself and never a
//! key.

use std::sync::Arc;

use batey_net::network::Network;
use serde::Serialize;

/// One client certificate of `network/client_certificates`.
#[derive(Debug, Serialize)]
pub(crate) struct CertificateRow {
    pub thumbprint: String,
    pub subject: String,
    pub issuer: String,
    pub not_after: u64,
    pub source: String,
}

/// `network/client_certificates`.
#[derive(Debug, Serialize)]
pub(crate) struct CertificatesList {
    pub certificates: Vec<CertificateRow>,
}

/// The certificates of the network the host presents them from.
#[derive(Clone, Default)]
pub(crate) struct ClientCertificates {
    /// The network they are listed from; the process's when `None`.
    network: Option<Arc<Network>>,
}

impl core::fmt::Debug for ClientCertificates {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("ClientCertificates").finish_non_exhaustive()
    }
}

impl ClientCertificates {
    /// Lists `network`'s certificates instead of the process's.
    #[cfg(test)]
    pub(crate) fn on(network: Arc<Network>) -> Self {
        Self {
            network: Some(network),
        }
    }

    /// `{"certificates": [{"thumbprint", "subject", "issuer", "not_after", "source"}]}`, the ones expiring last first: `thumbprint`
    /// is the SHA-256 of the certificate in lower-case hex, which a network item names a certificate by; `not_after` is seconds since
    /// the Unix epoch; `source` says where it is held (the operating system's keystore, a PKCS#11 token, or the file
    /// a route's `client_certificate` names).
    pub(crate) fn list(&self) -> CertificatesList {
        let network = self.network.clone().unwrap_or_else(canoa::network::current);
        let certificates = network
            .client_identities()
            .into_iter()
            .map(|identity| CertificateRow {
                thumbprint: identity.thumbprint,
                subject: identity.subject,
                issuer: identity.issuer,
                not_after: identity.not_after,
                source: identity.source,
            })
            .collect();
        CertificatesList { certificates }
    }
}
