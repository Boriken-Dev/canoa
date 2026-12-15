//! A local proxy for Canoa, and the worked example of an extension that has the host run a process.
//!
//! [`library`] is what a Canoa host loads. It offers two providers. [`ProxyExtension`] (an `extension_contribution`, id `proxy`)
//! declares one daemon, `proxy`, and what keeps it from starting. [`ProxyDaemon`] (a `host_daemon`, id `proxy`) plans it: the program
//! the person's `[ext.proxy]` names, started with a credential the host made once and keeps in its secret store, announcing the port
//! it listens on. While it is ready the host puts in force what its plan publishes: `HTTPS_PROXY` and `NO_PROXY` for every program
//! the host starts, the endpoint under `[ext.proxy]` for providers and scripts, and the route `localproxy` for the host's own
//! traffic. When it is not ready none of that is in force, so nothing is told to use a proxy that is down.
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
use canoa::host_daemon::{DaemonPlan, DaemonRequest, HostDaemon, Ready};
use canoa::reach::HostReach;
use canoa::setup::Need;
use coqui_acp_api::guatiao::library::ProviderError;
use coqui_acp_api::guatiao::{FromValue, Provider, Schema, ToValue, Value};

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
    pub upstream: Option<String>,
    /// The user the upstream proxy is logged in as.
    pub upstream_user: Option<String>,
    /// The id of the secret of the host's store that holds the upstream proxy's password. The proxy stays stopped until the store
    /// holds it.
    pub upstream_password_secret: Option<String>,
    /// Whether the host waits for the proxy to be ready before it serves.
    #[map(default)]
    pub required: bool,
    /// Hosts that go direct, in `NO_PROXY` form, when the person's own environment names none.
    #[map(default)]
    pub no_proxy: Vec<String>,
}

impl ProxySettings {
    fn read(settings: &Value) -> Result<Self, ProviderError> {
        Self::from_value(settings).map_err(|error| canoa::status::bad_value(error.to_string()))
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
        _reach: &dyn HostReach,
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
        plan.ready = Ready::line(READY_LINE);
        plan.publishes = published(&settings)?;
        Ok(plan)
    }
}

/// What is in force while the proxy is ready; `{port}` is the port it announced.
fn published(settings: &ProxySettings) -> Result<Contribution, ProviderError> {
    let mut contribution = Contribution::new();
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
    providers = [ProxyExtension, ProxyDaemon]
);
