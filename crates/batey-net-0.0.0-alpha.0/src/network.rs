//! How a program reaches the network: the system's proxy (PAC and WPAD included), proxy login, the operating system's certificate
//! verifier and the client certificates of its keystores, unless a setting says otherwise.
//!
//! [`Network`] is a value: a program holds as many as it has routes, and this crate keeps none for the process.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use core::sync::atomic::{AtomicBool, Ordering};
use core::time::Duration;
use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

use coqui_syshttp::proxy::ProxyScheme;
use coqui_syshttp::proxy::settings::ResolverSettings;
use coqui_syshttp::tls::{CertificateInfo, ClientCertificates, Identity, Tls, TlsBuilder, Trust};
use coqui_syshttp::ureq::{AgentBuilder, OriginAgent};
use coqui_syshttp::{
    AdapterSettings, Credentials, Environment, Negotiate, Proxy, ProxyConnector, ProxySetting,
    Route,
};
use rustls::pki_types::pem::PemObject as _;
use rustls::pki_types::{CertificateDer, ServerName};
use rustls::{ClientConnection, StreamOwned};

pub use coqui_syshttp::ureq::OriginAgent as LoginAgent;
pub use coqui_syshttp::{
    BypassRules, ChildEnvironment, Connection, Dialect, OriginAuth, Resolver, Route as ProxyRoute,
};

use crate::route::Reach;
use crate::settings::{ClientCertificate, NetworkError, NetworkSettings, ProxyChoice};

/// How long the variables made for a program stay as they are before the system is asked again.
const CHILD_CACHE: Duration = Duration::from_secs(60);

impl From<coqui_syshttp::Error> for NetworkError {
    fn from(error: coqui_syshttp::Error) -> Self {
        Self::new(error.to_string())
    }
}

impl From<coqui_syshttp::proxy::Error> for NetworkError {
    fn from(error: coqui_syshttp::proxy::Error) -> Self {
        Self::new(error.to_string())
    }
}

impl From<coqui_syshttp::tls::Error> for NetworkError {
    fn from(error: coqui_syshttp::tls::Error) -> Self {
        Self::new(error.to_string())
    }
}

/// Who a server proved to be when [`Network::secure_tunnel`] verified it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ServerIdentity {
    /// The name the certificate was verified for: the host of the URL.
    pub name: String,
    /// The subject of the server's certificate (RFC 4514), when it can be read.
    pub subject: Option<String>,
    /// The SHA-256 of the server's certificate as lower-case hex, when it can be read.
    pub sha256: Option<String>,
}

/// A client certificate a network can present, as a person chooses among them. It carries nothing secret.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ClientIdentity {
    /// The SHA-256 of the certificate as lower-case hex, which names it.
    pub thumbprint: String,
    /// Its subject (RFC 4514).
    pub subject: String,
    /// Its issuer (RFC 4514).
    pub issuer: String,
    /// When it expires, in seconds since the Unix epoch.
    pub not_after: u64,
    /// Where it is held: the keystore, or the file.
    pub source: String,
}

/// A connection to a server over which TLS has been made and the server verified by this network's trust, and the client
/// certificate it asked for answered from this network's keystores. It reads and writes the bytes inside the TLS.
pub struct SecureConnection {
    stream: Box<StreamOwned<ClientConnection, Connection>>,
    server: ServerIdentity,
}

impl SecureConnection {
    /// Who the server proved to be.
    pub fn server(&self) -> &ServerIdentity {
        &self.server
    }

    /// The TCP socket underneath, for timeouts and shutdown.
    pub fn socket(&self) -> &TcpStream {
        self.stream.sock.socket()
    }

    /// Tells the server this side is done, so it can tell a close from a cut connection.
    pub fn close_notify(&mut self) {
        self.stream.conn.send_close_notify();
        let _ = self.stream.flush();
    }
}

impl fmt::Debug for SecureConnection {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SecureConnection")
            .field("server", &self.server)
            .finish_non_exhaustive()
    }
}

impl Read for SecureConnection {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.stream.read(buffer)
    }
}

impl Write for SecureConnection {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        self.stream.write(buffer)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.stream.flush()
    }
}

/// Gives the resolver of a connection, or none for the network's own.
type Dialing = Box<dyn Fn() -> Option<Resolver> + Send + Sync>;

/// One way to the network. Cheap to share.
pub struct Network {
    resolver: Resolver,
    tls: TlsBuilder,
    /// The identity of `client_certificate`'s file, which no keystore lists.
    file_identity: Option<Identity>,
    negotiate: bool,
    failover: bool,
    bad_proxy_ttl: Duration,
    endpoints: Vec<String>,
    children: Mutex<Option<ChildCache>>,
    /// Set by [`Network::revoke`]: a request made after it is refused.
    revoked: AtomicBool,
    /// Set by [`Network::refused`]: every request is refused with this reason instead of using another route.
    refusal: Option<String>,
    /// Set by [`Network::dialing_by`].
    dialing: Option<Dialing>,
}

struct ChildCache {
    at: Instant,
    endpoints: Vec<String>,
    written: Written,
}

/// A network's proxy as a program's variables.
#[derive(Clone)]
struct Written {
    variables: Vec<(String, String)>,
    /// Why a program given them would go direct where the network goes through a proxy.
    lost: Option<String>,
}

impl fmt::Debug for Network {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Network")
            .field("negotiate", &self.negotiate)
            .finish_non_exhaustive()
    }
}

impl Network {
    /// The settings' network.
    ///
    /// # Errors
    ///
    /// A proxy that cannot be read, or a certificate file that is missing or holds nothing usable.
    pub fn new(settings: &NetworkSettings) -> Result<Self, NetworkError> {
        let mut resolver = Resolver::builder();
        resolver = match &settings.proxy {
            ProxyChoice::System => resolver,
            ProxyChoice::None => resolver.proxy(ProxySetting::Direct),
            ProxyChoice::Proxy(text) => {
                resolver.proxy(ProxySetting::Proxy(Proxy::parse(text).map_err(|_| {
                    NetworkError::new(
                        "proxy is none, system, pac:LOCATION or a proxy as [scheme://][user[:password]@]host[:port]",
                    )
                })?))
            }
            ProxyChoice::Each { http, https, all } => {
                let mut pairs: Vec<(&str, &String)> = Vec::new();
                for (name, value) in [("http_proxy", http), ("https_proxy", https), ("all_proxy", all)]
                {
                    let Some(text) = value else { continue };
                    Proxy::parse(text).map_err(|_| {
                        NetworkError::new(alloc::format!(
                            "{name} is a proxy as [scheme://][user[:password]@]host[:port]"
                        ))
                    })?;
                    pairs.push((name, text));
                }
                if pairs.is_empty() {
                    return Err(NetworkError::new(
                        "a proxy is needed: http_proxy, https_proxy or all_proxy",
                    ));
                }
                resolver.environment(Environment::from_pairs(pairs))
            }
            ProxyChoice::Pac(location) => resolver.proxy(ProxySetting::Pac(location.clone())),
        };
        if let Some(entries) = &settings.no_proxy {
            resolver = resolver.no_proxy(BypassRules::from_entries(
                entries.iter().map(String::as_str),
                Dialect::NoProxy,
            ));
        }
        if let Some(user) = &settings.proxy_user {
            let password = settings
                .proxy_password
                .as_ref()
                .map_or("", |secret| secret.expose().as_str());
            resolver = resolver.credentials(Credentials::new(user.clone(), password));
        }
        if let Some(ttl) = settings.bad_proxy_ttl {
            // The resolver keeps its own memory of proxies that refused a connection, besides each client's.
            let mut bounds = ResolverSettings::default();
            bounds.failure_memory = ttl;
            resolver = resolver.resolver_settings(bounds);
        }
        let mut tls = TlsBuilder::default();
        let mut roots = Vec::new();
        if let Some(path) = &settings.ca_file {
            roots.extend(read_roots(path)?);
        }
        if let Some(pem) = &settings.ca_pem {
            roots.extend(parse_roots(pem.as_bytes(), "route trust")?);
        }
        if !roots.is_empty() {
            tls = tls.trust(Trust::Roots(roots));
        }
        let mut file_identity = None;
        tls = tls.send_sole_candidate(
            settings.send_sole_certificate
                && matches!(settings.client_certificate, ClientCertificate::System),
        );
        tls = tls.client_certificates(match &settings.client_certificate {
            ClientCertificate::System => ClientCertificates::System,
            ClientCertificate::None => ClientCertificates::None,
            ClientCertificate::File(path) => {
                let identity = read_identity(path)?;
                file_identity = Some(identity.clone());
                ClientCertificates::Identity(identity)
            }
        });
        let mut network = Self::from_parts(
            resolver.build(),
            tls,
            settings.negotiate.unwrap_or(true),
            settings.endpoints.clone(),
        );
        network.file_identity = file_identity;
        if let Some(failover) = settings.failover {
            network.failover = failover;
        }
        if let Some(ttl) = settings.bad_proxy_ttl {
            network.bad_proxy_ttl = ttl;
        }
        Ok(network)
    }

    /// The network a lease's [`Reach`] says: its HTTP clients, tunnels and the variables of the programs it serves.
    ///
    /// # Errors
    ///
    /// As [`Reach::settings`], and as [`Network::new`].
    pub fn from_reach(reach: &Reach) -> Result<Self, NetworkError> {
        Self::new(&reach.settings()?)
    }

    /// A network that trusts exactly the certificates of `ca_pem` (the system's trust when `None`) and presents `client`, a
    /// certificate chain and its unencrypted private key, both PEM, to a server that asks for one. For an address reached with a
    /// certificate authority and a client certificate of its own, such as a cluster's API server, whose material is held as text
    /// rather than in a file.
    ///
    /// # Errors
    ///
    /// `ca_pem` holds no certificate, or the client certificate and key are not a usable pair.
    pub fn pinned(
        ca_pem: Option<&[u8]>,
        client: Option<(&[u8], &[u8])>,
    ) -> Result<Self, NetworkError> {
        let mut tls = TlsBuilder::default();
        if let Some(pem) = ca_pem {
            let roots: Vec<CertificateDer<'static>> = CertificateDer::pem_slice_iter(pem)
                .filter_map(Result::ok)
                .collect();
            if roots.is_empty() {
                return Err(NetworkError::new(
                    "the certificate authority holds no certificate",
                ));
            }
            tls = tls.trust(Trust::Roots(roots));
        }
        tls = tls.client_certificates(match client {
            None => ClientCertificates::None,
            Some((chain, key)) => {
                ClientCertificates::Identity(Identity::from_pem(chain, key).map_err(|error| {
                    NetworkError::new(alloc::format!(
                        "the client certificate and key are not a usable pair: {error}"
                    ))
                })?)
            }
        });
        Ok(Self::from_parts(Resolver::system(), tls, false, Vec::new()))
    }

    /// A network that verifies no server's certificate and presents `client`, a certificate chain and its unencrypted private key, both
    /// PEM, to a server that asks for one. For an address the person's own configuration says is reached without a check (a
    /// kubeconfig's `insecure-skip-tls-verify`); whether that is allowed is the policy's to say, not this function's.
    ///
    /// # Errors
    ///
    /// The client certificate and key are not a usable pair.
    pub fn unverified(client: Option<(&[u8], &[u8])>) -> Result<Self, NetworkError> {
        let mut tls = TlsBuilder::default().trust(Trust::Disabled);
        tls = tls.client_certificates(match client {
            None => ClientCertificates::None,
            Some((chain, key)) => {
                ClientCertificates::Identity(Identity::from_pem(chain, key).map_err(|error| {
                    NetworkError::new(alloc::format!(
                        "the client certificate and key are not a usable pair: {error}"
                    ))
                })?)
            }
        });
        Ok(Self::from_parts(Resolver::system(), tls, false, Vec::new()))
    }

    /// A network from a resolver and TLS settings of the caller's own, for a host or a test that
    /// builds them itself.
    pub fn with(resolver: Resolver, tls: TlsBuilder) -> Self {
        Self::from_parts(resolver, tls, false, Vec::new())
    }

    fn from_parts(
        resolver: Resolver,
        tls: TlsBuilder,
        negotiate: bool,
        endpoints: Vec<String>,
    ) -> Self {
        Self {
            resolver,
            tls,
            file_identity: None,
            negotiate,
            failover: AdapterSettings::DEFAULT_FAILOVER,
            bad_proxy_ttl: AdapterSettings::DEFAULT_BAD_PROXY_TTL,
            endpoints,
            children: Mutex::new(None),
            revoked: AtomicBool::new(false),
            refusal: None,
            dialing: None,
        }
    }

    /// A network that refuses every outbound request with `reason`, so traffic never leaves by another route when
    /// the chosen route could not open. A program asked about ([`Network::child_variables`]) is given a proxy that
    /// nothing listens at, so it reaches nothing rather than going direct.
    pub fn refused(reason: impl Into<String>) -> Self {
        let mut resolver = Resolver::builder();
        // The discard port: a constant that parses, so the setting is never left to the system's.
        if let Ok(proxy) = Proxy::parse("http://127.0.0.1:9") {
            resolver = resolver.proxy(ProxySetting::Proxy(proxy));
        }
        let mut network =
            Self::from_parts(resolver.build(), TlsBuilder::default(), false, Vec::new());
        network.revoked = AtomicBool::new(true);
        network.refusal = Some(reason.into());
        network
    }

    /// The reason this network refuses every request, when built with [`Network::refused`].
    #[must_use]
    pub fn refusal(&self) -> Option<&str> {
        self.refusal.as_deref()
    }

    /// This network with every connection it makes asking the resolver `ask` gives, where it gives one: the guard of a test process,
    /// say. What the network says of its settings (`resolver`, `goes_direct`, `child_variables`) stays what the settings say.
    #[must_use]
    pub fn dialing_by(
        mut self,
        ask: impl Fn() -> Option<Resolver> + Send + Sync + 'static,
    ) -> Self {
        self.dialing = Some(Box::new(ask));
        self
    }

    /// The resolver the connections of this network ask.
    fn dialing(&self) -> Resolver {
        self.dialing
            .as_ref()
            .and_then(|ask| ask())
            .unwrap_or_else(|| self.resolver.clone())
    }

    /// The system's network: no setting of the person's.
    pub fn system() -> Self {
        Self::from_parts(Resolver::system(), TlsBuilder::default(), true, Vec::new())
    }

    /// Takes this network away: every request made with it from now on (`agent`, `login_agent`, `tunnel`, `secure_tunnel`,
    /// `secure_tunnel_as`) is refused, wherever the `Arc` was passed on to. A connection already carrying bytes is not cut.
    pub fn revoke(&self) {
        self.revoked.store(true, Ordering::SeqCst);
    }

    /// Whether [`revoke`](Self::revoke) was called.
    pub fn is_revoked(&self) -> bool {
        self.revoked.load(Ordering::SeqCst)
    }

    fn ensure_open(&self) -> Result<(), NetworkError> {
        if let Some(reason) = &self.refusal {
            return Err(NetworkError::new(reason.clone()));
        }
        if self.is_revoked() {
            Err(NetworkError::new(
                "this route was taken back: nothing is sent through it any more",
            ))
        } else {
            Ok(())
        }
    }

    /// The resolver, for a caller that asks which proxy a URL goes through.
    pub fn resolver(&self) -> &Resolver {
        &self.resolver
    }

    /// Whether a request to `url` goes straight to its host, with no proxy between: what a caller needs to know to close the
    /// connection itself, since only an agent that opens its own sockets can.
    pub fn goes_direct(&self, url: &str) -> bool {
        matches!(
            self.resolver.lookup(url).as_deref(),
            Ok([] | [Route::Direct, ..])
        )
    }

    /// A `ureq` agent with `config`'s timeouts, redirects and limits that sends through this
    /// network's proxy, logs in to it, verifies servers and answers certificate requests as it
    /// says. The proxy and TLS settings of `config` are not used.
    ///
    /// # Errors
    ///
    /// The operating system's certificate verifier cannot start, or a proxy login cannot.
    pub fn agent(&self, config: ureq::config::Config) -> Result<ureq::Agent, NetworkError> {
        self.ensure_open()?;
        let tls = self.tls.clone().build()?;
        let connector = self.connector(&tls)?;
        Ok(AgentBuilder::new()
            .failover(self.failover)
            .bad_proxy_ttl(self.bad_proxy_ttl)
            .resolver(self.dialing())
            .tls(tls)
            .connector(connector)
            .config(config)
            .build()?)
    }

    /// A connection to the host and port of `url` (`http` or `https`, the scheme only choosing the
    /// default port) through the proxy this network chooses for it, logged in as
    /// [`agent`](Self::agent) logs in; `None` when the URL goes direct, which the caller then opens
    /// itself. The bytes it carries are the caller's: no TLS to the server is made here.
    ///
    /// # Errors
    ///
    /// The proxy cannot be asked or reached, or refuses the login. A SOCKS proxy is spoken to directly and carries the connection as
    /// an HTTP proxy's CONNECT does.
    pub fn tunnel(&self, url: &str) -> Result<Option<Connection>, NetworkError> {
        self.ensure_open()?;
        if matches!(
            self.resolver.lookup(url)?.first(),
            None | Some(Route::Direct)
        ) {
            return Ok(None);
        }
        let tls = self.tls.clone().build()?;
        let connector = self.connector(&tls)?;
        self.connect_url(&connector, url).map(Some)
    }

    /// A connection to the host and port of `url` as [`tunnel`](Self::tunnel) reaches it (through the proxy this network
    /// chooses, logged in, or straight to it when none applies), with TLS to the server made here: the server is verified for the
    /// URL's host by this network's trust (the operating system's, or exactly `ca_file`), and a client certificate it asks for is
    /// answered from the keystores (or `client_certificate`), as [`agent`](Self::agent) does. The connection reads and writes
    /// the bytes inside the TLS.
    ///
    /// # Errors
    ///
    /// The address has no usable host, the proxy cannot be asked or reached or refuses the login, the server cannot be reached,
    /// or the handshake fails (an untrusted or mismatched certificate, a server that wants a certificate this network cannot
    /// give).
    pub fn secure_tunnel(&self, url: &str) -> Result<SecureConnection, NetworkError> {
        self.secure_tunnel_with(url, self.tls.clone())
    }

    /// [`secure_tunnel`](Self::secure_tunnel) presenting the certificate with `thumbprint` (SHA-256 in hex, as
    /// [`client_identities`](Self::client_identities) lists it) to a server that asks for one, whatever authorities it names; `None`
    /// presents what the keystores choose, and their only fitting certificate when no rule picks one, since the caller named this server.
    ///
    /// # Errors
    ///
    /// As [`secure_tunnel`](Self::secure_tunnel); and no connection is made when this network holds no certificate with that
    /// thumbprint, it has expired or may not authenticate a client, or `client_certificate` is `none`.
    pub fn secure_tunnel_as(
        &self,
        url: &str,
        thumbprint: Option<&str>,
    ) -> Result<SecureConnection, NetworkError> {
        let Some(thumbprint) = thumbprint else {
            // The caller names this destination as one that gets the keystores' choice, so their only
            // fitting certificate is sent although no rule or chooser picked it.
            return self.secure_tunnel_with(url, self.tls.clone().send_sole_candidate(true));
        };
        let wanted = thumbprint.to_ascii_lowercase();
        let identity = self
            .identities()?
            .into_iter()
            .find(|identity| {
                data_encoding::HEXLOWER.encode(identity.info().fingerprint()) == wanted
            })
            .ok_or_else(|| {
                NetworkError::new(alloc::format!(
                    "no client certificate with the thumbprint {wanted} is available here"
                ))
            })?;
        if !identity.info().valid_at(std::time::SystemTime::now()) {
            return Err(NetworkError::new(alloc::format!(
                "the client certificate {} is not valid now (expired or not yet valid)",
                identity.info().subject()
            )));
        }
        self.secure_tunnel_with(
            url,
            self.tls
                .clone()
                .client_certificates(ClientCertificates::Identity(identity)),
        )
    }

    /// The client certificates this network can present, with what a person needs to tell them apart and never a key: the
    /// operating system's keystores (the Windows store, the macOS Keychain, a PKCS#11 module where one is set up) when
    /// `client_certificate` is `system`, the PEM file when it names one, none when it is `none`. Only those that may authenticate a
    /// client are listed, those expiring last first.
    pub fn client_identities(&self) -> Vec<ClientIdentity> {
        let mut found: Vec<ClientIdentity> = self
            .identities()
            .unwrap_or_default()
            .iter()
            .map(|identity| {
                let info = identity.info();
                ClientIdentity {
                    thumbprint: data_encoding::HEXLOWER.encode(info.fingerprint()),
                    subject: info.subject().to_owned(),
                    issuer: info.issuer().to_owned(),
                    not_after: info
                        .not_after()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map_or(0, |elapsed| elapsed.as_secs()),
                    source: identity.label().to_owned(),
                }
            })
            .collect();
        found.sort_by_key(|identity| core::cmp::Reverse(identity.not_after));
        found
    }

    /// Every identity this network may present, once each.
    fn identities(&self) -> Result<Vec<Identity>, NetworkError> {
        let tls = self.tls.clone().build()?;
        let mut found: Vec<Identity> = self.file_identity.iter().cloned().collect();
        if let Some(selector) = tls.selector() {
            found.extend(selector.identities());
        }
        found.retain(|identity| identity.info().client_auth());
        let mut seen = Vec::new();
        found.retain(|identity| {
            let print = *identity.info().fingerprint();
            let new = !seen.contains(&print);
            seen.push(print);
            new
        });
        Ok(found)
    }

    fn secure_tunnel_with(
        &self,
        url: &str,
        tls: TlsBuilder,
    ) -> Result<SecureConnection, NetworkError> {
        self.ensure_open()?;
        let uri: ureq::http::Uri = url
            .parse()
            .map_err(|_| NetworkError::new("the address cannot be read"))?;
        let host = uri
            .host()
            .map(|host| {
                host.trim_start_matches('[')
                    .trim_end_matches(']')
                    .to_owned()
            })
            .filter(|host| !host.is_empty())
            .ok_or_else(|| NetworkError::new("the address names no host"))?;
        let default_port = if uri.scheme_str() == Some("http") {
            80
        } else {
            443
        };
        let at = alloc::format!(
            "{}:{}",
            uri.host().unwrap_or_default(),
            uri.port_u16().unwrap_or(default_port)
        );
        let name = ServerName::try_from(host.clone())
            .map_err(|_| NetworkError::new("the address names no valid server name"))?;
        let tls = tls.build()?;
        let connector = self.connector(&tls)?;
        let connection = self.connect_url(&connector, url)?;
        let config = tls.client_config(&host)?;
        let session = ClientConnection::new(config, name)
            .map_err(|error| NetworkError::new(alloc::format!("TLS to {at}: {error}")))?;
        let mut stream = Box::new(StreamOwned::new(session, connection));
        // Finish the handshake here, so a certificate that is not trusted is reported as that.
        while stream.conn.is_handshaking() {
            stream
                .conn
                .complete_io(&mut stream.sock)
                .map_err(|error| NetworkError::new(alloc::format!("TLS to {at}: {error}")))?;
        }
        let certificate = stream
            .conn
            .peer_certificates()
            .and_then(|chain| CertificateInfo::from_chain(chain).ok());
        let server = ServerIdentity {
            name: host,
            subject: certificate.as_ref().map(|info| info.subject().to_owned()),
            sha256: certificate
                .as_ref()
                .map(|info| data_encoding::HEXLOWER.encode(info.fingerprint())),
        };
        Ok(SecureConnection { stream, server })
    }

    fn connect_url(
        &self,
        connector: &ProxyConnector,
        url: &str,
    ) -> Result<Connection, NetworkError> {
        connector
            .connect_url(&self.dialing(), url)
            .map_err(|error| {
                let Ok(url) = url::Url::parse(url.trim()) else {
                    return NetworkError::from(error);
                };
                match (url.host(), url.port_or_known_default()) {
                    (Some(host), Some(port)) => {
                        NetworkError::new(alloc::format!("connecting to {host}:{port}: {error}"))
                    }
                    _ => NetworkError::from(error),
                }
            })
    }

    fn connector(&self, tls: &Tls) -> Result<ProxyConnector, NetworkError> {
        let mut connector = ProxyConnector::builder();
        connector = connector
            .failover(self.failover)
            .bad_proxy_ttl(self.bad_proxy_ttl);
        if self.negotiate && coqui_syshttp::auth::negotiate_available() {
            connector = connector.negotiate(Negotiate::builder().proxies(["*"]).build()?);
        }
        // A proxy reached over TLS is verified by the same trust; it is no one's client-certificate
        // host, so what a server would be sent is never asked for it.
        connector = connector.proxy_tls(tls.client_config("proxy")?);
        Ok(connector.build())
    }

    /// [`Network::agent`] that also answers a server's `401` as `auth` says (Basic, or Negotiate and NTLM with the logon
    /// session), for the hosts `auth` names. A request to such a host goes through [`LoginAgent::run`]: a request made with the
    /// inner agent's own methods is not answered.
    ///
    /// # Errors
    ///
    /// As [`Network::agent`].
    pub fn login_agent(
        &self,
        config: ureq::config::Config,
        auth: OriginAuth,
    ) -> Result<LoginAgent, NetworkError> {
        Ok(OriginAgent::new(self.agent(config)?, auth))
    }

    /// The proxy variables for a program started with an environment that names none: from this
    /// network's proxy for `endpoints` (and the person's `endpoints` setting), as
    /// [`ChildEnvironment::pairs`] gives them. Answers are kept for a minute. A proxy that cannot be written is left out; see
    /// [`Network::try_child_variables`].
    pub fn child_variables(&self, endpoints: &[String]) -> Vec<(String, String)> {
        match self.written(endpoints) {
            Ok(Written { variables, lost }) => {
                if let Some(why) = lost {
                    tracing::debug!("a program is not given the whole proxy: {why}");
                }
                variables
            }
            Err(error) => {
                tracing::debug!(%error, "no proxy variables for a program");
                if self.refusal.is_some() {
                    return self.variables_for(endpoints);
                }
                Vec::new()
            }
        }
    }

    /// [`Network::child_variables`] that refuses where a program given them would go direct and this network goes through a
    /// proxy. No variables then mean that the network goes direct. A bypass entry with no written form (`<local>`), or an
    /// endpoint a PAC script sends through another proxy than the first one, refuses nothing.
    ///
    /// # Errors
    ///
    /// An endpoint is not a URL with a scheme and host, the proxy's answer could not be had, or a proxy the network goes through
    /// has no form as a variable (a SOCKS proxy for one scheme alone).
    pub fn try_child_variables(
        &self,
        endpoints: &[String],
    ) -> Result<Vec<(String, String)>, NetworkError> {
        let Written { variables, lost } = self.written(endpoints)?;
        match lost {
            Some(why) => Err(NetworkError::new(why)),
            None => Ok(variables),
        }
    }

    fn written(&self, endpoints: &[String]) -> Result<Written, NetworkError> {
        if let Some(reason) = &self.refusal {
            return Err(NetworkError::new(reason.clone()));
        }
        let mut asked: Vec<String> = endpoints.to_vec();
        asked.extend(self.endpoints.iter().cloned());
        let mut cache = self.children.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(kept) = cache.as_ref()
            && kept.at.elapsed() < CHILD_CACHE
            && kept.endpoints == asked
        {
            return Ok(kept.written.clone());
        }
        let environment = self
            .resolver
            .child_environment(&asked)
            .map_err(|error| NetworkError::new(alloc::format!("{error}")))?;
        tracing::debug!(
            per_endpoint = environment.per_endpoint(),
            unexpressed = ?environment.unexpressed(),
            "the proxy variables of a program"
        );
        let written = Written {
            lost: self.lost(&environment, &asked),
            variables: environment.pairs(),
        };
        *cache = Some(ChildCache {
            at: Instant::now(),
            endpoints: asked,
            written: written.clone(),
        });
        Ok(written)
    }

    /// Why a program given `environment` would go direct to one of `asked`, or to any other address, where this network goes
    /// through a proxy.
    fn lost(&self, environment: &ChildEnvironment, asked: &[String]) -> Option<String> {
        let mut urls: Vec<&str> = asked.iter().map(String::as_str).collect();
        // A proxy chosen for each address says nothing of the ones not asked about, unless a program is told of no proxy at all.
        if !environment.per_endpoint() || environment.pairs().is_empty() {
            urls.extend([
                "http://child-probe.invalid/",
                "https://child-probe.invalid/",
            ]);
        }
        urls.into_iter().find_map(|url| {
            let (scheme, own) = match url.split_once(':')?.0.to_ascii_lowercase().as_str() {
                "http" | "ws" => ("http", environment.http_proxy()),
                "https" | "wss" => ("https", environment.https_proxy()),
                _ => return None,
            };
            let routes = match self.resolver.lookup(url) {
                Ok(routes) => routes,
                Err(error) => return Some(alloc::format!("{error}")),
            };
            let told = own.or(environment.socks_proxy()).is_some();
            // "This SOCKS proxy, else direct" is told to a program as direct.
            let told_direct = routes.iter().find(|route| match route {
                Route::Proxy(proxy) => {
                    matches!(proxy.scheme(), ProxyScheme::Http | ProxyScheme::Https)
                }
                _ => true,
            }) == Some(&Route::Direct);
            (matches!(routes.first(), Some(Route::Proxy(_))) && (!told || told_direct)).then(|| {
                alloc::format!("the proxy for {scheme} addresses has no form as a variable")
            })
        })
    }

    /// The same, as [`Network::child_variables`] for URLs the caller names alone (a git remote),
    /// with the host's own list left out.
    pub fn variables_for(&self, urls: &[String]) -> Vec<(String, String)> {
        self.resolver
            .child_environment(urls)
            .map(|environment| environment.pairs())
            .unwrap_or_default()
    }
}

fn parse_roots(bytes: &[u8], source: &str) -> Result<Vec<CertificateDer<'static>>, NetworkError> {
    let roots: Vec<CertificateDer<'static>> = CertificateDer::pem_slice_iter(bytes)
        .filter_map(Result::ok)
        .collect();
    if roots.is_empty() {
        return Err(NetworkError::new(alloc::format!(
            "{source} holds no certificate"
        )));
    }
    Ok(roots)
}

fn read_roots(path: &Path) -> Result<Vec<CertificateDer<'static>>, NetworkError> {
    let bytes = std::fs::read(path).map_err(|error| {
        NetworkError::new(alloc::format!(
            "ca_file: {} cannot be read: {error}",
            path.display()
        ))
    })?;
    parse_roots(&bytes, &alloc::format!("ca_file: {}", path.display()))
}

fn read_identity(path: &Path) -> Result<Identity, NetworkError> {
    let bytes = std::fs::read(path).map_err(|error| {
        NetworkError::new(alloc::format!(
            "client_certificate: {} cannot be read: {error}",
            path.display()
        ))
    })?;
    Identity::from_pem(&bytes, &bytes).map_err(|error| {
        NetworkError::new(alloc::format!(
            "client_certificate: {} holds no usable certificate and key: {error}",
            path.display()
        ))
    })
}

#[cfg(test)]
mod tests {
    use alloc::sync::Arc;

    use super::*;

    #[test]
    fn a_failed_tunnel_reports_the_host_and_port_without_the_url() {
        let network = Network::new(&NetworkSettings {
            proxy: ProxyChoice::None,
            ..NetworkSettings::default()
        })
        .expect("a direct network");
        // Bound and closed again, so the connection is refused.
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .and_then(|listener| listener.local_addr())
            .expect("a free port")
            .port();
        let url = alloc::format!("https://127.0.0.1:{port}/private?token=sample-secret");
        let why = network
            .secure_tunnel(&url)
            .map(|_| ())
            .expect_err("nothing listens there")
            .to_string();
        assert!(why.contains(&alloc::format!("127.0.0.1:{port}")), "{why}");
        // No proxy was on the way, so what is said is why the server could not be reached.
        assert!(!why.contains("proxy"), "{why}");
        assert!(!why.contains("private"), "{why}");
        assert!(!why.contains("sample-secret"), "{why}");
    }

    #[test]
    fn a_failed_handshake_reports_the_host_and_port() {
        let network = Network::new(&NetworkSettings {
            proxy: ProxyChoice::None,
            ..NetworkSettings::default()
        })
        .expect("a direct network");
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a listener");
        let port = listener.local_addr().expect("its address").port();
        // Takes the connection and closes it without a word of TLS.
        let server = std::thread::spawn(move || drop(listener.accept()));
        let why = network
            .secure_tunnel(&alloc::format!("https://127.0.0.1:{port}/private"))
            .map(|_| ())
            .expect_err("no handshake is answered")
            .to_string();
        server.join().expect("accepted");
        assert!(
            why.contains(&alloc::format!("TLS to 127.0.0.1:{port}")),
            "{why}"
        );
        assert!(!why.contains("private"), "{why}");
    }

    #[test]
    fn a_revoked_network_refuses_each_request_made_with_it_afterwards() {
        let network = Arc::new(Network::system());
        let shared = Arc::clone(&network);
        assert!(shared.agent(ureq::config::Config::default()).is_ok());
        assert!(!shared.is_revoked());
        network.revoke();
        assert!(shared.is_revoked(), "every holder of the Arc sees it");
        let words = |error: NetworkError| error.to_string();
        assert!(
            shared
                .agent(ureq::config::Config::default())
                .map(|_| ())
                .map_err(words)
                .unwrap_err()
                .contains("taken back")
        );
        assert!(shared.tunnel("http://127.0.0.1:9").is_err());
        assert!(shared.secure_tunnel("https://127.0.0.1:9").is_err());
        assert!(
            shared
                .secure_tunnel_as("https://127.0.0.1:9", None)
                .is_err()
        );
    }

    fn told(proxy: ProxyChoice, no_proxy: &[&str]) -> Result<Vec<(String, String)>, NetworkError> {
        let no_proxy = no_proxy.iter().map(|each| String::from(*each)).collect();
        Network::new(&NetworkSettings {
            proxy,
            no_proxy: Some(no_proxy),
            ..NetworkSettings::default()
        })
        .expect("a network")
        .try_child_variables(&[String::from("https://api.example.test/")])
    }

    fn each(http: Option<&str>, https: Option<&str>) -> ProxyChoice {
        ProxyChoice::Each {
            http: http.map(String::from),
            https: https.map(String::from),
            all: None,
        }
    }

    #[test]
    fn no_variables_mean_direct_and_a_proxy_that_has_none_is_an_error() {
        const SOCKS: &str = "socks5://ana:sample-secret@socks.example.test:1080";
        const HTTP: &str = "http://proxy.example.test:3128";
        assert_eq!(told(ProxyChoice::None, &[]).expect("direct"), []);
        for lost in [each(None, Some(SOCKS)), each(Some(SOCKS), None)] {
            let why = told(lost, &[]).expect_err("no form").to_string();
            assert!(why.contains("no form as a variable"), "{why}");
            assert!(!why.contains("sample-secret"), "{why}");
        }
        // One scheme is written, and the other is a SOCKS proxy: both have a form, as `ALL_PROXY` serves what is left.
        let both = told(each(Some(HTTP), Some(SOCKS)), &[]).expect("written");
        assert!(both.iter().any(|(name, _)| name == "ALL_PROXY"), "{both:?}");
        // The bypass entry has no written form, and the proxy has.
        let plain = told(ProxyChoice::Proxy(HTTP.into()), &["<local>"]).expect("written");
        assert!(plain.iter().any(|(name, _)| name == "HTTPS_PROXY"));
    }

    #[test]
    fn a_pac_script_that_would_send_a_program_direct_by_its_variables_is_an_error() {
        let dir = std::env::temp_dir().join(alloc::format!("batey-net-pac-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a directory");
        let by = |name: &str, answer: &str| {
            let file = dir.join(name);
            std::fs::write(
                &file,
                alloc::format!("function FindProxyForURL(url, host) {{ {answer} }}"),
            )
            .expect("written");
            told(ProxyChoice::Pac(file.display().to_string()), &[])
        };
        let api = "if (host == 'api.example.test')";
        assert_eq!(by("direct.pac", "return 'DIRECT';").expect("direct"), []);
        assert!(
            by("proxy.pac", "return 'PROXY proxy.example.test:3128';")
                .expect("written")
                .iter()
                .any(|(name, _)| name == "HTTPS_PROXY")
        );
        for (name, answer) in [
            (
                "socks.pac",
                "return 'SOCKS5 socks.example.test:1080; DIRECT';",
            ),
            (
                "others.pac",
                &*alloc::format!("{api} return 'DIRECT'; return 'PROXY proxy.example.test:3128';"),
            ),
        ] {
            by(name, answer).expect_err(name);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn sole_sent(settings: &NetworkSettings) -> bool {
        let network = Network::new(settings).expect("a network");
        network
            .tls
            .non_defaults()
            .iter()
            .any(|each| each.value.contains("sole candidate"))
    }

    #[test]
    fn the_keystores_only_fitting_certificate_is_sent_unasked_only_when_the_setting_says_so() {
        let mut settings = NetworkSettings::default();
        assert!(!sole_sent(&settings));
        settings.send_sole_certificate = true;
        assert!(sole_sent(&settings));
        // A certificate that is not the keystores' choice is not what the switch is about.
        settings.client_certificate = ClientCertificate::None;
        assert!(!sole_sent(&settings));
    }

    #[test]
    fn a_refused_network_sends_nothing_and_never_leaves_a_program_to_go_direct() {
        let seen = Network::refused("route corp: it did not open within 2 seconds");
        let why = seen
            .agent(ureq::config::Config::default())
            .map(|_| ())
            .expect_err("refused")
            .to_string();
        assert!(why.contains("route corp"), "{why}");
        assert!(seen.tunnel("http://127.0.0.1:9").is_err());
        assert!(seen.secure_tunnel("https://127.0.0.1:9").is_err());
        let urls = ["https://example.test".to_owned()];
        assert!(seen.try_child_variables(&urls).is_err());
        for given in [seen.child_variables(&urls), seen.variables_for(&urls)] {
            assert!(
                given.iter().any(|(name, value)| {
                    name.eq_ignore_ascii_case("https_proxy") && value.contains("127.0.0.1:9")
                }),
                "{given:?}"
            );
        }
    }

    #[test]
    fn a_host_can_put_a_resolver_of_its_own_before_every_connection() {
        let network = Network::new(&NetworkSettings {
            proxy: ProxyChoice::None,
            ..NetworkSettings::default()
        })
        .expect("a direct network")
        .dialing_by(|| {
            let nowhere = Proxy::parse("http://127.0.0.1:9").ok()?;
            Some(
                Resolver::builder()
                    .proxy(ProxySetting::Proxy(nowhere))
                    .no_proxy(BypassRules::from_entries([], Dialect::NoProxy))
                    .build(),
            )
        });
        assert!(
            network.goes_direct("https://api.example.test/"),
            "what the settings say stays"
        );
        let why = network
            .secure_tunnel("https://api.example.test/")
            .map(|_| ())
            .expect_err("nothing listens there")
            .to_string();
        assert!(why.contains("api.example.test:443"), "{why}");
    }
}
