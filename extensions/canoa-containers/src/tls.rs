//! The certificate authority and client certificate an `https` address is reached with, from files the settings name.

use alloc::sync::Arc;
use std::path::Path;

use batey_net::network::Network;

fn read(setting: &str, path: &str) -> Result<Vec<u8>, String> {
    if !Path::new(path).is_absolute() {
        return Err(format!("{setting}: an absolute path"));
    }
    std::fs::read(path).map_err(|error| format!("{setting}: {path} cannot be read: {error}"))
}

/// The network that reaches an address with `ca_file` as its only trust and `cert_file` (with `key_file` when the key is not in the
/// same file) as its client certificate; `None` when none is named, which leaves the host's own network.
///
/// # Errors
///
/// Why a file cannot be used: a path that is not absolute, a file that cannot be read, a certificate authority with no certificate,
/// a certificate with no key.
pub fn network(
    ca_file: Option<&str>,
    cert_file: Option<&str>,
    key_file: Option<&str>,
) -> Result<Option<Arc<Network>>, String> {
    let ca_file = ca_file.filter(|path| !path.is_empty());
    let cert_file = cert_file.filter(|path| !path.is_empty());
    let key_file = key_file.filter(|path| !path.is_empty());
    if key_file.is_some() && cert_file.is_none() {
        return Err(String::from("key_file: needs cert_file"));
    }
    if ca_file.is_none() && cert_file.is_none() {
        return Ok(None);
    }
    let ca = ca_file.map(|path| read("ca_file", path)).transpose()?;
    let client = match cert_file {
        None => None,
        Some(path) => {
            let chain = read("cert_file", path)?;
            let key = match key_file {
                Some(key) => read("key_file", key)?,
                None => chain.clone(),
            };
            Some((chain, key))
        }
    };
    canoa::network::with_pinned_trust(
        ca.as_deref(),
        client.as_ref().map(|(chain, key)| (&chain[..], &key[..])),
    )
    .map(|network| Some(Arc::new(network)))
    .map_err(|error| error.to_string())
}

/// The same from the text of the certificates, as a kubeconfig holds them.
///
/// # Errors
///
/// As [`network`].
pub fn network_of_pem(
    ca: Option<&[u8]>,
    client: Option<(&[u8], &[u8])>,
) -> Result<Option<Arc<Network>>, String> {
    if ca.is_none() && client.is_none() {
        return Ok(None);
    }
    canoa::network::with_pinned_trust(ca, client)
        .map(|network| Some(Arc::new(network)))
        .map_err(|error| error.to_string())
}
