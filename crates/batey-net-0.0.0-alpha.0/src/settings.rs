//! What a network is made from, and why it cannot be: plain types, with no client behind them.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use core::time::Duration;
use std::path::PathBuf;

use guatiao::Secret;

/// Where requests are sent: what a route's `proxy` settings say.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum ProxyChoice {
    /// What the system says: the proxy variables of the environment, else the operating system's
    /// settings, PAC and WPAD included.
    #[default]
    System,
    /// No proxy at all.
    None,
    /// This proxy for every URL: `[scheme://][user[:password]@]host[:port]`.
    Proxy(String),
    /// One proxy per scheme, as `HTTP_PROXY`, `HTTPS_PROXY` and `ALL_PROXY` say them: the `http` one for `http` and `ws`
    /// addresses, the `https` one for `https` and `wss`, `all` for the rest. An address none of them covers goes direct. The
    /// system's own settings are not asked.
    Each {
        /// For `http` addresses.
        http: Option<String>,
        /// For `https` addresses.
        https: Option<String>,
        /// For every other address.
        all: Option<String>,
    },
    /// A PAC script chooses: a URL, a `file:` URL or a path.
    Pac(String),
}

/// Which client certificate is sent when a server asks for one: what a route's
/// `client_certificate` setting says.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum ClientCertificate {
    /// What a browser on this system would send, from the operating system's keystores, chosen by
    /// the authorities the server names.
    #[default]
    System,
    /// None.
    None,
    /// This certificate chain and its unencrypted private key, in one PEM file.
    File(PathBuf),
}

/// What a route's settings say. The default follows the system in everything.
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct NetworkSettings {
    /// Where requests go.
    pub proxy: ProxyChoice,
    /// A user name for every HTTP proxy that names none of its own.
    pub proxy_user: Option<String>,
    /// Its password.
    pub proxy_password: Option<Secret<String>>,
    /// The hosts that go direct, in `NO_PROXY` form, replacing the system's list; `None` keeps it.
    pub no_proxy: Option<Vec<String>>,
    /// Whether a proxy that asks for Negotiate or NTLM is answered with the logon session
    /// (default true where the build supports it).
    pub negotiate: Option<bool>,
    /// Which client certificate is sent.
    pub client_certificate: ClientCertificate,
    /// Whether, with `client_certificate` `system`, the keystores' only fitting certificate is sent to a server that asks for
    /// one although no rule, policy or chooser picked it (default false).
    pub send_sole_certificate: bool,
    /// Whether the next route of a proxy answer is tried when connecting through one fails (default true). Off, only the first
    /// route is tried.
    pub failover: Option<bool>,
    /// How long a proxy that failed to connect is tried after the others, by each agent (default 300 seconds): the memory of each agent and of the resolver that orders the answers.
    pub bad_proxy_ttl: Option<Duration>,
    /// Trust exactly the certificates of this PEM file, replacing the system's trust.
    pub ca_file: Option<PathBuf>,
    /// Certificates as PEM to trust in addition to `ca_file`, or instead of the system's trust
    /// when `ca_file` is absent.
    pub ca_pem: Option<String>,
    /// URLs a program the host starts will use, added to the built-in list a PAC script is asked
    /// about for it.
    pub endpoints: Vec<String>,
}

/// Why the network settings cannot be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkError(String);

impl NetworkError {
    /// An error that says `message`.
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl fmt::Display for NetworkError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl core::error::Error for NetworkError {}
