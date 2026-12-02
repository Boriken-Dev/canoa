//! What the host holds for every connection that uses environments: the environments, the loopback server the tools of an
//! environment are reached through, the person's protected places, and the link `coqui-acp-env` makes of what a connection asks.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "the catalog is the host's"
)]

use std::collections::HashMap;
use std::sync::atomic::AtomicUsize;
use std::sync::{Arc, Mutex};

use canoa::store::protect::Protected;
use coqui_acp_api::jsonrpc::Carried;
use coqui_acp_api::mcp::ToolCall;
use coqui_acp_env::intercept::Forwarder;
use coqui_acp_env::link::{AgentTools, ToolHost, ToolOffer, ToolTransport};
use coqui_acp_env::mcp::{Access, server_name};
use coqui_acp_env::{Env, Link, Placement};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

use super::policy::Policy;
use super::{Environments, HERE, META, lock};
use crate::delegate::BridgeCommand;
use crate::loopback::{self, Answer, Caller, Listener, Service};

/// One bearer's tools: what `canoa::loopback` counts calls of.
struct Bearer(Arc<Access>);

impl Caller for Bearer {
    fn calls(&self) -> &AtomicUsize {
        self.0.calls()
    }
}

/// The bearers in force, by the digest of the token: the token itself is never kept.
#[derive(Default)]
struct Tokens(Mutex<HashMap<[u8; 32], Arc<Bearer>>>);

impl Tokens {
    fn find(&self, digest: &[u8; 32]) -> Option<Arc<Bearer>> {
        lock(&self.0).get(digest).cloned()
    }
}

/// A bearer's life: it is in force until this is dropped.
struct Lease {
    tokens: Arc<Tokens>,
    digest: [u8; 32],
}

impl Drop for Lease {
    fn drop(&mut self) {
        lock(&self.tokens.0).remove(&self.digest);
    }
}

struct ToolServer {
    /// `[host] max_message_bytes`: a call's arguments, a file's text among them, ride in one message.
    max_body: usize,
    tokens: Arc<Tokens>,
}

impl Service for ToolServer {
    type Caller = Bearer;
    const NAME: &'static str = canoa::brand::ENVIRONMENTS_SERVER;
    const MAX_PER_CALLER: usize = 8;

    fn caller(&self, token: &str) -> Option<Arc<Bearer>> {
        self.tokens.find(&loopback::digest(token))
    }

    fn body_limit(&self) -> usize {
        self.max_body
    }

    fn answer(self: &Arc<Self>, bearer: &Arc<Bearer>, message: &Value) -> Answer {
        let access = &bearer.0;
        loopback::rpc(
            &server_name(access.env().name()),
            message,
            || serde_json::to_value(access.list()).unwrap_or_default(),
            |name, arguments| {
                let arguments = serde_json::from_value::<Carried>(arguments.clone())
                    .map_err(|_| "the arguments are not a JSON object")?;
                serde_json::to_value(access.answer(&ToolCall::raw(name, arguments)))
                    .map_err(|_| "the answer cannot be written")
            },
        )
        .map_or(Answer::Accepted, Answer::Json)
    }
}

/// What the host holds for every connection: the environments, how a stdio agent reaches the server, the server itself, and the
/// person's protected places.
pub(crate) struct Hub {
    environments: Arc<Environments>,
    bridge: BridgeCommand,
    tokens: Arc<Tokens>,
    server: Mutex<Option<Listener>>,
    protected: Arc<Protected>,
}

impl Hub {
    /// The hub for `environments`; `bridge` runs the stdio bridge for an agent that takes no HTTP MCP server, and `protected` is
    /// `[permissions] protected` (unset: the recommended list).
    pub(crate) fn new(
        environments: Arc<Environments>,
        bridge: BridgeCommand,
        protected: Option<&[String]>,
    ) -> Arc<Self> {
        let protected = protected.map_or_else(
            || Protected::new(crate::config::RECOMMENDED_PROTECTED.lines()),
            Protected::new,
        );
        Arc::new(Self {
            environments,
            bridge,
            tokens: Arc::new(Tokens::default()),
            server: Mutex::new(None),
            protected: Arc::new(protected),
        })
    }

    /// The environments this host has.
    pub(crate) fn environments(&self) -> &Arc<Environments> {
        &self.environments
    }

    /// The host's own program and what goes before its subcommand.
    fn forwarder(&self) -> Forwarder {
        let before = self
            .bridge
            .args
            .strip_suffix(&["mcp-bridge".to_owned()])
            .unwrap_or(&self.bridge.args)
            .to_vec();
        Forwarder::new(self.bridge.program.clone()).before(before)
    }

    fn url(&self) -> Option<String> {
        let mut server = lock(&self.server);
        if server.is_none() {
            *server = Listener::start(&Arc::new(ToolServer {
                max_body: self.environments.message_bytes(),
                tokens: Arc::clone(&self.tokens),
            }))
            .ok();
        }
        server
            .as_ref()
            .map(|listener| format!("http://{}/mcp", listener.addr()))
    }

    /// The link of a connection that runs in `run`, and whose `placement` says what else it uses, or `None` when it uses nothing
    /// but where it runs and says nothing of it. `harness` is the agent's harness provider, when it has one.
    ///
    /// An agent that does its own file and shell work has its tools taken over when they are served from an environment that is
    /// not this computer, and is given that environment's tools; one whose crate says no way to take them over is refused, since
    /// its tools would act on this computer.
    ///
    /// # Errors
    ///
    /// In words for the client: an environment it names is not there, or its agent's tools cannot be made to act there.
    pub(crate) fn for_connection(
        self: &Arc<Self>,
        run: Option<Arc<Env>>,
        placement: &Placement,
        harness: Option<&str>,
    ) -> Result<Option<Arc<Envs>>, String> {
        if run.is_none() && placement.is_plain() {
            return Ok(None);
        }
        let policy = Arc::new(Policy::new(Arc::clone(&self.protected), harness));
        let mut builder = Link::builder()
            .policy(Arc::clone(&policy) as Arc<dyn coqui_acp_env::CallPolicy>)
            .tool_host(Arc::clone(self) as Arc<dyn ToolHost>)
            .own_work(|name| {
                crate::vendors::by_name(name)
                    .filter(|vendor| crate::bundled::does_own_tool_work(vendor.agent))
                    .map(|vendor| vendor.title.to_owned())
            });
        if let Some(run) = run {
            builder = builder.run(run);
        }
        if let Some(name) = &placement.serve {
            builder = builder.serve(self.environments.get(name)?);
        }
        for name in &placement.tools {
            builder = builder.tool(self.environments.get(name)?);
        }
        if let Some(harness) = harness.filter(|harness| crate::bundled::does_own_tool_work(harness))
        {
            builder = builder.agent(AgentTools::Own {
                harness: harness.to_owned(),
                vendor: crate::bundled::hook_vendor(harness),
                forwarder: Some(self.forwarder()),
            });
        }
        Ok(builder.build()?.map(|link| {
            Arc::new(Envs {
                link,
                policy,
                serves: placement.serve.is_some(),
            })
        }))
    }
}

impl ToolHost for Hub {
    fn offer(
        &self,
        name: &str,
        access: Arc<Access>,
        transport: ToolTransport,
    ) -> Result<ToolOffer, String> {
        let url = self.url().ok_or("the host's tool server did not start")?;
        let mut secret = [0_u8; 32];
        getrandom::fill(&mut secret).map_err(|error| error.to_string())?;
        let token: String = secret.iter().map(|byte| format!("{byte:02x}")).collect();
        let digest: [u8; 32] = Sha256::digest(token.as_bytes()).into();
        let entry = match transport {
            ToolTransport::Http => json!({
                "type": "http",
                "name": name,
                "url": url,
                "headers": [{"name": "Authorization", "value": format!("Bearer {token}")}],
            }),
            ToolTransport::Stdio { version } => {
                let mut entry = json!({
                    "name": name,
                    "command": self.bridge.program,
                    "args": self.bridge.args,
                    "env": [
                        {"name": crate::delegate::bridge::URL_VAR, "value": url},
                        {"name": crate::delegate::bridge::TOKEN_VAR, "value": token},
                    ],
                });
                if version >= 2 {
                    entry["type"] = json!("stdio");
                }
                entry
            }
            _ => return Err("the host serves its tools over HTTP and stdio only".to_owned()),
        };
        lock(&self.tokens.0).insert(digest, Arc::new(Bearer(access)));
        Ok(ToolOffer::new(
            entry,
            Box::new(Lease {
                tokens: Arc::clone(&self.tokens),
                digest,
            }),
        ))
    }
}

/// One connection's use of environments: the link `coqui-acp-env` makes of it, and what decides the calls it serves.
#[derive(Debug)]
pub(crate) struct Envs {
    /// The link that rewrites what the connection says and serves what its agent asks.
    pub(crate) link: Arc<Link>,
    /// What decides each call, and learns the sessions' modes from the traffic.
    pub(crate) policy: Arc<Policy>,
    /// The agent's file and terminal tools are served from an environment.
    pub(crate) serves: bool,
}

/// What a connection runs in and the link that gives its sessions the environments they use.
#[derive(Debug, Default)]
pub(crate) struct Attached {
    /// Where the agent runs, when that is not this computer.
    pub(crate) run: Option<Arc<Env>>,
    /// What its sessions use besides, or how they are told where the agent runs.
    pub(crate) envs: Option<Arc<Envs>>,
}

/// What the connection whose first message is `first` runs in and uses. `default_run` is the environment the entry runs its agent in;
/// the client's `_meta` may name another. `here` is no placement: the host runs the agent as it always has.
///
/// # Errors
///
/// In words for the client: `_meta` is not of the shape, or names an environment this host does not have.
pub(crate) fn attach(
    hub: &Arc<Hub>,
    default_run: Option<&str>,
    harness: Option<&str>,
    first: &[u8],
) -> Result<Attached, String> {
    let placement = Placement::in_message(first, META)?;
    let run = match placement.run.as_deref().or(default_run) {
        Some(name) if name != HERE => Some(hub.environments().get(name)?),
        _ => None,
    };
    let envs = hub.for_connection(run.clone(), &placement, harness)?;
    Ok(Attached { run, envs })
}
