//! A local proxy for Canoa, and the worked example of an extension that has the host run a process.
//!
//! [`library`] is what a Canoa host loads. It offers two providers. [`ProxyExtension`] (an `extension_contribution`, id `proxy`)
//! declares one daemon, `proxy`, and what keeps it from starting. [`ProxyDaemon`] (a `host_daemon`, id `proxy`) plans it: the program
//! the person's `[ext.proxy]` names, started with a credential the host made once and keeps in its secret store, announcing the port
//! it listens on. While it is ready the host puts in force what its plan publishes: `HTTPS_PROXY` and `NO_PROXY` for every program
//! the host starts, the endpoint under `[ext.proxy]` for providers and scripts, and the route `localproxy` for the host's own
//! traffic. When it is not ready none of that is in force, so nothing is told to use a proxy that is down.
//!
//! The person may give it client identities (`[ext.proxy] identities`): for the hosts one names, the proxy ends the program's TLS with
//! a certificate of an [`authority`] the host made once and presents the identity to the service, so a program that cannot hold a
//! client certificate reaches a service that asks for one. Those hosts' traffic is the one thing it reads; every other host stays a
//! blind tunnel. While an identity is set, the authority's certificate is published to programs beside the system's roots.
//!
//! The program is the person's: any program that takes `--listen ADDR`, reads its credential from `CANOA_PROXY_CREDENTIAL`, says
//! `listening on 127.0.0.1:PORT` on its standard output once it listens, and ends when its standard input does. [`server`] is a
//! small one of those, which `examples/standin.rs` runs.
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::collections::BTreeMap;

use canoa::contribution::{
    ContributeRequest, Contribution, ContributionInfo, DaemonDecl, EnvAction, EnvOp,
    ExtensionContribution,
};
use canoa::host_daemon::{DaemonPlan, DaemonRequest, HostDaemon, Ready, SecretFile};
use canoa::reach::HostReach;
use canoa::setup::Need;
use coqui_acp_api::guatiao::library::ProviderError;
use coqui_acp_api::guatiao::{FromValue, Provider, Schema, ToValue, Value};

pub mod authority;
pub mod identities;
pub mod identity;
pub mod server;

/// The name this crate's library is registered under.
pub const LIBRARY: &str = "canoa-proxy";

/// The id of the extension and of its daemon's provider, which is also the key of its `[ext.proxy]` table.
pub const ID: &str = "proxy";

/// The id of the provider that plans the daemon, which is also the daemon's name in the host.
pub const DAEMON: &str = "proxy_daemon";

/// The id of the secret the host makes for the proxy's credential.
pub const CREDENTIAL: &str = "proxy_credential";

/// The program a plan runs when the person names none.
pub const DEFAULT_PROGRAM: &str = "canoa-proxy";

/// The name of the route the host's own traffic reaches the proxy by.
pub const ROUTE: &str = "localproxy";

/// The variable the program is given its credential in.
pub const CREDENTIAL_VARIABLE: &str = "CANOA_PROXY_CREDENTIAL";

/// The variable the program is given the upstream proxy's password in.
pub const UPSTREAM_PASSWORD_VARIABLE: &str = "CANOA_PROXY_UPSTREAM_PASSWORD";

/// The line the program says once it listens; `{port}` stands for the digits of its port.
pub const READY_LINE: &str = "listening on 127.0.0.1:{port}";

/// The id of the secret the host makes once for the authority that signs for the hosts an identity names.
pub const AUTHORITY: &str = "proxy_authority";

/// The variable the program is given the authority's secret in.
pub const AUTHORITY_VARIABLE: &str = "CANOA_PROXY_AUTHORITY";

/// The variable the program is given the `n`th identity's file in (`CANOA_PROXY_IDENTITY_0`, ...): the path of a file the host wrote
/// with the text of its secret, which no variable could hold if it is large.
#[must_use]
pub fn identity_variable(n: usize) -> String {
    format!("CANOA_PROXY_IDENTITY_{n}")
}

/// The variable the program is given the `n`th identity's password in.
#[must_use]
pub fn identity_password_variable(n: usize) -> String {
    format!("CANOA_PROXY_IDENTITY_PASSWORD_{n}")
}

/// What the person's `[ext.proxy]` table says.
#[derive(ToValue, FromValue, Schema, Debug, Clone, Default, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
pub struct ProxySettings {
    /// Whether the proxy runs at all. Off by default: the extension is the worked example of one that runs a process, and a host
    /// that was not asked for a proxy declares no daemon, no need and publishes nothing.
    #[map(default)]
    pub enabled: bool,
    /// The program that is the proxy, found as the operating system finds a command; [`DEFAULT_PROGRAM`] when none.
    pub program: Option<String>,
    /// Arguments it is given first.
    #[map(default)]
    pub args: Vec<String>,
    /// The port it listens on, on loopback; a free one when none.
    pub port: Option<u16>,
    /// The proxy its tunnels go through, `host:port`; none goes straight out.
    #[schema(destination)]
    pub upstream: Option<String>,
    /// The user the upstream proxy is logged in as.
    pub upstream_user: Option<String>,
    /// The id of the secret of the host's store that holds the upstream proxy's password. The proxy stays stopped until the store
    /// holds it.
    #[schema(secret_name)]
    pub upstream_password_secret: Option<String>,
    /// Whether the host waits for the proxy to be ready before it serves.
    #[map(default)]
    pub required: bool,
    /// Hosts that go direct, in `NO_PROXY` form, when the person's own environment names none.
    #[map(default)]
    pub no_proxy: Vec<String>,
    /// Services that ask for a client certificate, and the identity the proxy presents to each. The proxy ends TLS for these hosts
    /// and only these.
    #[map(default)]
    pub identities: Vec<IdentitySettings>,
    /// The folder the files programs are told to trust are written to while identities are set: the authority's certificate, and the
    /// system's roots with it. The brand's folder in the person's home, under `proxy`, when none.
    pub trust_dir: Option<String>,
}

/// One client identity, and the hosts it is presented to.
#[derive(ToValue, FromValue, Schema, Debug, Clone, PartialEq, Eq)]
#[map(crate = ::coqui_acp_api::guatiao, deny_unknown_fields)]
pub struct IdentitySettings {
    /// The name the Settings section knows the identity by; its file and password are the secrets `proxy_identity_NAME` and
    /// `proxy_identity_NAME_password`. An entry written by hand has none and is changed in canoa.cfg.
    #[schema(identity)]
    pub name: Option<String>,
    /// The hosts that ask for the certificate: a name, `*.name` for the name and what is under it, or an address, on any port.
    #[schema(destination)]
    pub hosts: Vec<String>,
    /// The id of the secret of the host's store that holds the identity: PEM with the chain and the key (the key encrypted or not),
    /// or a PKCS#12 file as base64.
    #[schema(secret_name)]
    pub identity_secret: String,
    /// The id of the secret that holds its password; none for a file that has none (an empty password is a password).
    #[schema(secret_name)]
    pub password_secret: Option<String>,
}

impl ProxySettings {
    fn read(settings: &Value) -> Result<Self, ProviderError> {
        let read = Self::from_value(settings)
            .map_err(|error| canoa::status::bad_value(error.to_string()))?;
        match read.problem() {
            Some(problem) => Err(canoa::status::bad_value(problem)),
            None => Ok(read),
        }
    }

    /// Why these settings cannot be used, or `None` when they can.
    fn problem(&self) -> Option<String> {
        for (at, identity) in self.identities.iter().enumerate() {
            let which = format!("[ext.proxy] identities[{at}]");
            if let Some(name) = &identity.name
                && (!canoa::setup::word(name, 32)
                    || self.identities[..at]
                        .iter()
                        .any(|earlier| earlier.name.as_ref() == Some(name)))
            {
                return Some(format!(
                    "{which} has the name {name:?}, which is not 1 to 32 of a-z, 0-9, _, . and -, or is used twice"
                ));
            }
            if identity.hosts.is_empty()
                || identity.hosts.iter().any(|host| {
                    host.is_empty() || host.contains(|c: char| c.is_whitespace() || c == ',')
                })
            {
                return Some(format!("{which} names no hosts, or a host that is not one"));
            }
            for secret in
                core::iter::once(&identity.identity_secret).chain(&identity.password_secret)
            {
                if !canoa::setup::word(secret, canoa::contribution::MAX_SERVICE) {
                    return Some(format!(
                        "{which} names the secret {secret:?}, which is no id"
                    ));
                }
            }
        }
        None
    }
}

/// `[network.routes.NAME]` as a layer of defaults holds it.
#[derive(ToValue, Schema)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct Defaults {
    network: Network,
}

#[derive(ToValue, Schema)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct Network {
    routes: BTreeMap<String, Route>,
}

#[derive(ToValue, Schema)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct Route {
    provider: String,
    settings: RouteSettings,
}

/// The settings of the host's `manual` route that send its traffic through the proxy, with the credential as a secret's id.
#[derive(ToValue, Schema)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct RouteSettings {
    https_proxy: String,
    user: String,
    password_secret: String,
}

/// What providers and scripts read under `[ext.proxy]`: where the proxy is and which secret is its credential.
#[derive(ToValue, Schema)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct Shared {
    endpoint: String,
    user: String,
    credential: SecretRef,
}

/// A secret named by its id, which a reader resolves with its own access to the store.
#[derive(ToValue, Schema)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct SecretRef {
    secret: String,
}

/// The variables that name a file of roots a program trusts in place of its own.
const TRUST_FILE_VARIABLES: [&str; 7] = [
    "SSL_CERT_FILE",
    "REQUESTS_CA_BUNDLE",
    "CURL_CA_BUNDLE",
    "GIT_SSL_CAINFO",
    "PIP_CERT",
    "CARGO_HTTP_CAINFO",
    "NPM_CONFIG_CAFILE",
];

/// What the proxy asks of the host before it starts, and its declaration.
#[derive(Default, Debug, Provider)]
#[provider(ExtensionContribution, id = "proxy", crate = ::coqui_acp_api::guatiao)]
pub struct ProxyExtension;

impl ExtensionContribution for ProxyExtension {
    fn describe(&self) -> Result<ContributionInfo, ProviderError> {
        Ok(ContributionInfo::new(ID, "Local proxy"))
    }

    fn contribute(
        &self,
        request: ContributeRequest,
        _reach: &dyn HostReach,
    ) -> Result<Contribution, ProviderError> {
        let settings = ProxySettings::read(&request.settings)?;
        if !settings.enabled {
            return Ok(Contribution::new());
        }
        let mut daemon = DaemonDecl::new(ID, DAEMON);
        daemon.title = Some("The local proxy".to_owned());
        daemon.required = settings.required;
        if let Some(secret) = &settings.upstream_password_secret {
            daemon = daemon.needing(
                Need::secret("upstream_password", "The upstream proxy's password", secret)
                    .detailed("The local proxy logs in to the upstream proxy with it.")
                    .required(),
            );
        }
        for (at, identity) in settings.identities.iter().enumerate() {
            let hosts = identity.hosts.join(", ");
            daemon = daemon.needing(
                Need::secret(
                    format!("identity_{}", at + 1),
                    format!("The client identity for {hosts}"),
                    &identity.identity_secret,
                )
                .detailed(
                    "The local proxy presents it to those hosts when they ask for a client certificate: a PEM file with the chain and the key, or a PKCS#12 file.",
                )
                .asking_file()
                .required(),
            );
            if let Some(secret) = &identity.password_secret {
                daemon = daemon.needing(
                    Need::secret(
                        format!("identity_{}_password", at + 1),
                        format!("The password of the client identity for {hosts}"),
                        secret,
                    )
                    .detailed("It opens the identity's file; a file with no password needs none.")
                    .required(),
                );
            }
        }
        let mut contribution = Contribution::new();
        contribution.daemons.push(daemon);
        Ok(contribution)
    }
}

/// How the proxy is run.
#[derive(Default, Debug, Provider)]
#[provider(HostDaemon, id = "proxy_daemon", crate = ::coqui_acp_api::guatiao)]
pub struct ProxyDaemon;

impl HostDaemon for ProxyDaemon {
    fn plan(
        &self,
        request: DaemonRequest,
        reach: &dyn HostReach,
    ) -> Result<DaemonPlan, ProviderError> {
        let settings = ProxySettings::read(&request.settings)?;
        let mut plan = DaemonPlan::new(settings.program.as_deref().unwrap_or(DEFAULT_PROGRAM));
        plan.args.clone_from(&settings.args);
        plan.args.push("--listen".to_owned());
        plan.args
            .push(format!("127.0.0.1:{}", settings.port.unwrap_or(0)));
        if let Some(upstream) = &settings.upstream {
            plan.args.push("--upstream".to_owned());
            plan.args.push(upstream.clone());
            if let Some(user) = &settings.upstream_user {
                plan.args.push("--upstream-user".to_owned());
                plan.args.push(user.clone());
            }
        }
        plan.env.push(EnvOp::from_secret(
            CREDENTIAL_VARIABLE,
            EnvAction::Set,
            CREDENTIAL,
        ));
        if let Some(secret) = &settings.upstream_password_secret {
            plan.env.push(EnvOp::from_secret(
                UPSTREAM_PASSWORD_VARIABLE,
                EnvAction::Set,
                secret,
            ));
        }
        plan.generate.push(CREDENTIAL.to_owned());
        let mut trust = None;
        if !settings.identities.is_empty() {
            let dir = trust_dir(&settings, reach)?;
            plan.args.push("--trust-dir".to_owned());
            plan.args.push(dir.to_string_lossy().into_owned());
            for (at, identity) in settings.identities.iter().enumerate() {
                plan.args.push("--present".to_owned());
                plan.args.push(identity.hosts.join(","));
                plan.secret_files.push(SecretFile::new(
                    identity_variable(at),
                    &identity.identity_secret,
                ));
                if let Some(secret) = &identity.password_secret {
                    plan.env.push(EnvOp::from_secret(
                        identity_password_variable(at),
                        EnvAction::Set,
                        secret,
                    ));
                }
            }
            plan.env.push(EnvOp::from_secret(
                AUTHORITY_VARIABLE,
                EnvAction::Set,
                AUTHORITY,
            ));
            plan.generate.push(AUTHORITY.to_owned());
            trust = Some(dir);
        }
        plan.ready = Ready::line(READY_LINE);
        plan.publishes = published(&settings, trust.as_deref())?;
        Ok(plan)
    }
}

/// The folder the trust files are written to: the person's, or the brand's folder in the home of this computer.
fn trust_dir(
    settings: &ProxySettings,
    reach: &dyn HostReach,
) -> Result<std::path::PathBuf, ProviderError> {
    if let Some(dir) = &settings.trust_dir {
        return Ok(dir.into());
    }
    let home = reach
        .places()
        .ok()
        .and_then(|places| places.into_iter().find(|place| place.local))
        .and_then(|place| place.home);
    match home {
        Some(home) => Ok(std::path::Path::new(&home)
            .join(canoa::brand::HOME_DIR)
            .join(ID)),
        None => Err(canoa::status::bad_value(
            "[ext.proxy] identities need a folder for the files programs trust, and this computer's home is not known: set `trust_dir`",
        )),
    }
}

/// What is in force while the proxy is ready; `{port}` is the port it announced.
fn published(
    settings: &ProxySettings,
    trust: Option<&std::path::Path>,
) -> Result<Contribution, ProviderError> {
    let mut contribution = Contribution::new();
    if let Some(dir) = trust {
        // Programs that read a file in place of their own roots are given the system's roots with the authority; one that adds to
        // its roots is given the authority alone.
        let roots = dir
            .join(authority::ROOTS_FILE)
            .to_string_lossy()
            .into_owned();
        let only = dir
            .join(authority::ONLY_FILE)
            .to_string_lossy()
            .into_owned();
        for name in TRUST_FILE_VARIABLES {
            contribution
                .env
                .push(EnvOp::new(name, EnvAction::Set, Some(roots.clone())).scoped(&["all"]));
        }
        contribution
            .env
            .push(EnvOp::new("NODE_EXTRA_CA_CERTS", EnvAction::Set, Some(only)).scoped(&["all"]));
    }
    contribution.env.push(
        EnvOp::from_template(
            "HTTPS_PROXY",
            EnvAction::Set,
            format!(
                "http://{}:{{secret:{CREDENTIAL}}}@127.0.0.1:{{port}}",
                server::USER
            ),
        )
        .scoped(&["all"]),
    );
    let no_proxy = if settings.no_proxy.is_empty() {
        "127.0.0.1,localhost".to_owned()
    } else {
        settings.no_proxy.join(",")
    };
    contribution
        .env
        .push(EnvOp::new("NO_PROXY", EnvAction::SetDefault, Some(no_proxy)).scoped(&["all"]));
    let convert = |error: &dyn core::fmt::Display| canoa::status::bad_value(error.to_string());
    contribution.defaults = Defaults {
        network: Network {
            routes: BTreeMap::from([(
                ROUTE.to_owned(),
                Route {
                    provider: "manual".to_owned(),
                    settings: RouteSettings {
                        https_proxy: "127.0.0.1:{port}".to_owned(),
                        user: server::USER.to_owned(),
                        password_secret: CREDENTIAL.to_owned(),
                    },
                },
            )]),
        },
    }
    .to_value()
    .map_err(|error| convert(&error))?;
    contribution.shared = Shared {
        endpoint: "127.0.0.1:{port}".to_owned(),
        user: server::USER.to_owned(),
        credential: SecretRef {
            secret: CREDENTIAL.to_owned(),
        },
    }
    .to_value()
    .map_err(|error| convert(&error))?;
    Ok(contribution)
}

// What this crate offers as a library the host links: handed to `Registry::register_local`.
coqui_acp_api::guatiao::local_providers!(
    id = "canoa-proxy",
    version = env!("CARGO_PKG_VERSION"),
    providers = [
        ProxyExtension,
        ProxyDaemon,
        identities::ProxyService,
        identities::ProxySection
    ]
);
