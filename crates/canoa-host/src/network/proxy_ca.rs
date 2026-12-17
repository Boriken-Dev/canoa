//! The certificate authority a host's proxies sign with when a profile asks a proxy to end TLS for some destinations so as to present a
//! client certificate to them.
//!
//! The process makes an authority when a proxy first needs one and keeps it in memory for as long as it runs: its key is never
//! written anywhere. Which authority depends on what the profile names: when every pattern is a plain host, a `*.name` or an address,
//! the authority is limited by its own certificate (a critical name constraint) to exactly those, and one is made for each distinct
//! set; when any pattern is a regular expression, which no constraint can say, the process's one unconstrained authority is used.
//! Either way a certificate for a destination is made when a program first connects to it and kept, by destination, until shortly
//! before it expires. The authority's certificate is handed to the programs of a session in a file of its private directory; it is
//! never added to the operating system's store or any other the person's own programs read.
//!
//! The authority itself is [`canoa::local_authority::LocalAuthority`]; this module keeps which one a process holds for each limit.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "clocks and the system's roots are std's"
)]

use std::sync::{Arc, Mutex, PoisonError};

use canoa::local_authority::LocalAuthority;
use rustls::ServerConfig;

/// The authority.
#[derive(Debug)]
pub(crate) struct ProxyCa {
    authority: LocalAuthority,
}

/// The authorities this process has made: one for every limit that was asked for, and the unconstrained one.
static AUTHORITIES: Mutex<Vec<Held>> = Mutex::new(Vec::new());

/// An authority and what it is limited to: the hosts, or nothing.
type Held = (Option<Vec<String>>, Arc<ProxyCa>);

impl ProxyCa {
    /// This process's authority for `hosts` (names, `*.name`s and addresses, which the authority is limited to), or for every host
    /// when there are none to limit it to. It is made the first time and the same one is returned after, so every proxy that asks
    /// for the same limit signs with the same authority and every program it is given to trust trusts one certificate.
    ///
    /// # Errors
    ///
    /// The key or the certificate could not be made.
    pub(crate) fn shared(hosts: Option<&[String]>) -> Result<Arc<Self>, String> {
        let wanted = hosts.map(|hosts| {
            let mut names: Vec<String> = hosts
                .iter()
                .map(|host| host.trim_end_matches('.').to_ascii_lowercase())
                .collect();
            names.sort();
            names.dedup();
            names
        });
        let mut held = AUTHORITIES.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, ca)) = held.iter().find(|(limit, _)| *limit == wanted) {
            return Ok(Arc::clone(ca));
        }
        let ca = Arc::new(Self::new(wanted.as_deref())?);
        held.push((wanted, Arc::clone(&ca)));
        Ok(ca)
    }

    /// A new authority, limited to `hosts` when given, that exists only in this process.
    ///
    /// # Errors
    ///
    /// No host is named in a limit, or the key or certificate could not be made.
    pub(crate) fn new(hosts: Option<&[String]>) -> Result<Self, String> {
        Ok(Self {
            authority: LocalAuthority::random(hosts)?,
        })
    }

    /// The authority's certificate, which is all a program is given of it.
    pub(crate) fn certificate_pem(&self) -> &str {
        self.authority.certificate_pem()
    }

    /// The authority's certificate and then every root the operating system trusts: what a program that takes the place of its own
    /// roots with a file is given, so it still reaches every destination the proxy does not end.
    pub(crate) fn with_system_roots(&self) -> String {
        self.authority.with_system_roots()
    }

    /// What answers a program's TLS for `host` (a name or an address): a certificate with a key of its own, made the first time and
    /// kept until shortly before it expires, ALPN `http/1.1` (what the destination is asked is plain HTTP/1.1 inside a TLS the network
    /// makes with no ALPN, so that is all a program is offered).
    ///
    /// # Errors
    ///
    /// The host is no name a certificate can carry, or signing failed.
    pub(crate) fn answer(&self, host: &str) -> Result<Arc<ServerConfig>, String> {
        self.authority.answer(host)
    }

    /// How many certificates this authority has made.
    #[cfg(test)]
    pub(crate) fn made(&self) -> usize {
        self.authority.made()
    }
}

#[cfg(test)]
mod tests;
