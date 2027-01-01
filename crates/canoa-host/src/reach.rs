//! The host's end of the `host_reach` kind (`canoa::reach`): what a provider is lent to reach, for one call. It answers places over the
//! host's [`Environments`] (`here`, and each of `[host.environments]`) and HTTP over the [`Network`] of the scope's route, and
//! it ends with the call: what it handed out answers `unavailable` afterwards and a program still running is killed with its tree.
//!
//! The scope says which route requests leave by and which place a call that names none is made in: the host's own (`host`), an
//! account's (`account:ID`, the route that account names, else the host's) or a session's (`session:ID`, the network the session's
//! own requests use and the environment it runs in). The route is opened at the first request, never before, and one that does
//! not open is `route: ...` and nothing is sent: it never falls back to a direct request.
//!
//! The host adds no limit on what the person's account reaches in a place. The `[host.reach]` limits only keep a runaway or crashed
//! provider from taking the host with it: how many handles one call may hold, the most a whole-file read or a buffered reply holds,
//! and the longest page of a listing.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "threads, channels and clocks are std's"
)]

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use agentic_host::environment::State;
use agentic_host::{EnvironmentInfo, unavailable};
use batey_net::client::{self, Gate};
use batey_net::exchange::OwnGate;
use batey_net::http::{self, HttpReply, HttpRequest, ReachExchange};
use batey_net::network::Network;
use canoa::environment::files::{self, word};
use canoa::environment::model::{ExecStart, FileStat, OpenModel, TerminalOpen, TimeModel};
use canoa::environment::{File, Process, Terminal};
use canoa::reach::{
    ConfigHeld, HostReach, Listing, PlaceInfo, ReachScope, ServiceOffer, WriteModel,
};
use coqui_acp_api::guatiao::library::{Object, ProviderError};
use coqui_acp_api::guatiao::{Bytes, Secret};
use coqui_acp_env::Env;

use crate::config::ReachConfig;
use crate::environments::Environments;

mod egress;
mod exchange;
mod fileops;
mod lend;
mod scope;
mod secret;
mod track;

#[cfg(test)]
mod tests;

#[cfg(test)]
pub(crate) mod seen;

#[cfg(test)]
mod lent_tests;

pub(crate) use lend::{account, account_sign_in, host, install, session};
pub(crate) use scope::Resolver;
pub(crate) use secret::install as install_secret_access;
#[cfg(test)]
pub(crate) use secret::{Access as SecretAccess, naming as naming_secret_access};
use track::Shared;

/// What a call may reach, for one scope.
pub(crate) struct Reach {
    scope: ReachScope,
    environments: Arc<Environments>,
    limits: ReachConfig,
    /// Opens the route's network at the first request.
    resolver: Resolver,
    network: Mutex<Option<Arc<Network>>>,
    shared: Arc<Shared>,
    /// The name of the route the scope's requests leave by, when the host knows it: the egress a call may always ask for.
    route_id: Option<String>,
    launchers: Option<PathBuf>,
    /// The declared HTTP origins of an account-provider call.
    gate: Option<OwnGate>,
}

impl core::fmt::Debug for Reach {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Reach")
            .field("scope", &self.scope)
            .finish_non_exhaustive()
    }
}

impl Drop for Reach {
    /// The call is over: what it handed out answers `unavailable` from now on, and a program it started ends with its tree.
    fn drop(&mut self) {
        self.shared.end();
    }
}

/// An environment, as a call found it.
struct Placed {
    name: String,
    env: Arc<Env>,
    info: EnvironmentInfo,
}

impl Reach {
    fn made(
        scope: ReachScope,
        environments: Arc<Environments>,
        limits: ReachConfig,
        resolver: Resolver,
    ) -> Self {
        Self {
            scope,
            environments,
            shared: Arc::new(Shared::new(limits.max_handles)),
            limits,
            resolver,
            network: Mutex::new(None),
            route_id: None,
            launchers: None,
            gate: None,
        }
    }

    pub(crate) fn with_launchers(mut self, launchers: Option<PathBuf>) -> Self {
        self.launchers = launchers;
        self
    }

    /// This reach, for a scope whose requests leave by the route `id`.
    fn named(mut self, id: String) -> Self {
        self.route_id = Some(id);
        self
    }

    /// Lends the HTTP capability of an account provider for the declared destinations of this call.
    pub(crate) fn for_account_provider(
        mut self,
        account: String,
        origins: Vec<url::Origin>,
    ) -> Self {
        self.scope.account_http_version = Some(canoa::acp::ACCOUNT_HTTP_VERSION);
        self.gate = Some(Arc::new(move |url| {
            let origin = url.origin();
            if origins.contains(&origin) {
                return Ok(());
            }
            Err(files::failure(
                word::DENIED,
                &format!(
                    "account {account} does not declare origin {}",
                    origin.ascii_serialization()
                ),
            ))
        }));
        self
    }

    /// The network of the route this reach's requests leave by, opened now when it is not yet.
    fn network(&self) -> Result<Arc<Network>, ProviderError> {
        let mut held = self.network.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(network) = held.as_ref() {
            return Ok(Arc::clone(network));
        }
        let network = (self.resolver)().map_err(|why| http::failure(http::word::ROUTE, &why))?;
        *held = Some(Arc::clone(&network));
        Ok(network)
    }

    /// The environment a call names, as it stands: `""` is the scope's own place.
    fn place(&self, place: &str) -> Result<Placed, ProviderError> {
        self.shared.live()?;
        let name = if place.is_empty() {
            self.scope.place.as_str()
        } else {
            place
        };
        if !self.environments.names().iter().any(|each| each == name) {
            return Err(files::failure(
                word::NOT_FOUND,
                &format!("this host has no environment {name}"),
            ));
        }
        let env = self
            .environments
            .get(name)
            .map_err(|why| unavailable(&why))?;
        let info = env.info();
        match info.state {
            State::Ready => {}
            State::Waiting => {
                return Err(unavailable(&format!(
                    "environment {name} is waiting to be approved{}",
                    detail(&info)
                )));
            }
            _ => {
                return Err(unavailable(&format!(
                    "environment {name} is down{}",
                    detail(&info)
                )));
            }
        }
        Ok(Placed {
            name: name.to_owned(),
            env,
            info,
        })
    }

    /// What `place` does about `part`: refused for one it does not declare, or one that cannot be used now.
    fn part(placed: &Placed, part: Part) -> Result<(), ProviderError> {
        let (declared, what) = match part {
            Part::Exec => (
                placed.info.exec.clone().or_else(|| {
                    placed
                        .info
                        .spawner
                        .as_ref()
                        .map(|_| agentic_host::model::SourceInfo::new("spawner", &[], &[]))
                }),
                "programs",
            ),
            Part::Files => (placed.info.files.clone(), "files"),
            Part::Terminal => (placed.info.terminal.clone(), "terminals"),
        };
        match declared {
            None => Err(files::failure(
                word::UNSUPPORTED,
                &format!("environment {} has no {what}", placed.name),
            )),
            Some(source) if !source.available => Err(unavailable(&format!(
                "environment {}'s {what} cannot be used now{}",
                placed.name,
                source
                    .reason
                    .map(|reason| format!(": {reason}"))
                    .unwrap_or_default()
            ))),
            Some(_) => Ok(()),
        }
    }
}

/// The variables the loaded extensions contribute for a start in `placed` (scopes `all` and `reach`, in a place their `places`
/// name), and the person's `[host.env]` over them.
fn contributed(placed: &Placed) -> Vec<(String, Option<String>)> {
    use crate::environments::contribute::{Place, Start, current_variables};
    current_variables(
        Place {
            name: &placed.name,
            local: placed.info.local,
            windows: placed.info.paths == "windows",
        },
        Start::Reach,
    )
}

fn names_alike(placed: &Placed, a: &str, b: &str) -> bool {
    if placed.info.paths == "windows" {
        a.eq_ignore_ascii_case(b)
    } else {
        a == b
    }
}

/// Gives a program a script starts in `placed` the variables the extensions contribute for it, below the ones the call set.
fn put_contributions(placed: &Placed, start: &mut ExecStart) {
    if start.clear_env {
        return;
    }
    let first = contribution_vars(placed, &start.env);
    start.env.splice(0..0, first);
}

/// A cmd launcher forwards its arguments as quoted words. Cmd expands percent and exclamation marks and reads embedded
/// quotes and line breaks as syntax, so those cannot be passed literally through a batch launcher.
fn windows_launcher_line(launcher: &str, args: &[String]) -> Result<String, ProviderError> {
    let words = core::iter::once(launcher).chain(args.iter().map(String::as_str));
    let mut command = String::from("\"");
    for word in words {
        if word.contains(['"', '%', '!', '\r', '\n', '\0']) {
            return Err(unavailable(
                "a Windows overlay launcher cannot pass quotes, percent signs, exclamation marks or line breaks literally",
            ));
        }
        if command.len() > 1 {
            command.push(' ');
        }
        command.push('"');
        command.push_str(word);
        // The program's argument parser treats a backslash before a closing quote as an escape.
        let trailing_backslashes = word.len() - word.trim_end_matches('\\').len();
        command.extend(core::iter::repeat_n('\\', trailing_backslashes));
        command.push('"');
    }
    command.push('"');
    Ok(command)
}

/// Gives a terminal a script opens in `placed` the same, below the variables the request set.
fn put_terminal_contributions(placed: &Placed, request: &mut TerminalOpen) {
    if request.clear_env {
        return;
    }
    let first = contribution_vars(placed, &request.env);
    request.env.splice(0..0, first);
}

fn contribution_vars(
    placed: &Placed,
    set: &[agentic_host::model::EnvVar],
) -> Vec<agentic_host::model::EnvVar> {
    contributed(placed)
        .into_iter()
        .filter(|(name, _)| !set.iter().any(|each| names_alike(placed, &each.name, name)))
        .map(|(name, value)| match value {
            Some(value) => agentic_host::model::EnvVar::set(name, value),
            None => agentic_host::model::EnvVar::remove(name),
        })
        .collect()
}

/// A part of an environment a call needs.
#[derive(Clone, Copy)]
enum Part {
    Exec,
    Files,
    Terminal,
}

fn detail(info: &EnvironmentInfo) -> String {
    info.detail
        .as_ref()
        .map(|why| format!(": {why}"))
        .unwrap_or_default()
}

fn describe(name: &str, env: &Env) -> PlaceInfo {
    let info = env.info();
    let state = match info.state {
        State::Ready => "ready",
        State::Waiting => "waiting",
        _ => "down",
    };
    let mut place = PlaceInfo::new(name, info.title.clone());
    place.os.clone_from(&info.os);
    place.arch.clone_from(&info.arch);
    place.paths.clone_from(&info.paths);
    place.local = info.local;
    state.clone_into(&mut place.state);
    place.detail.clone_from(&info.detail);
    place.exec = info.exec.is_some() || info.spawner.is_some();
    place.files = info.files.is_some();
    place.terminal = info.terminal.is_some();
    place.home.clone_from(&info.home);
    place.cwd.clone_from(&info.cwd);
    place
}

impl HostReach for Reach {
    fn scope(&self) -> Result<ReachScope, ProviderError> {
        self.shared.live()?;
        Ok(self.scope.clone())
    }

    fn places(&self) -> Result<Vec<PlaceInfo>, ProviderError> {
        self.shared.live()?;
        Ok(self
            .environments
            .names()
            .into_iter()
            .map(|name| match self.environments.get(&name) {
                Ok(env) => describe(&name, &env),
                Err(why) => {
                    let mut down = PlaceInfo::new(name.clone(), name);
                    "down".clone_into(&mut down.state);
                    down.detail = Some(why);
                    down
                }
            })
            .collect())
    }

    fn spawn(
        &self,
        place: &str,
        mut start: ExecStart,
    ) -> Result<Object<dyn Process>, ProviderError> {
        let placed = self.place(place)?;
        Self::part(&placed, Part::Exec)?;
        if let Some(dir) = &self.launchers {
            let program = start
                .argv
                .first()
                .filter(|name| {
                    !name.is_empty()
                        && name.as_bytes()[0].is_ascii_alphanumeric()
                        && name.bytes().all(|byte| {
                            byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.')
                        })
                        && start.script.is_none()
                        && start.shell.is_none()
                        && placed.name == crate::environments::HERE
                })
                .ok_or_else(|| {
                    unavailable("an overlay command names a launcher on this computer")
                })?;
            let launcher = dir.join(if cfg!(windows) {
                format!("{program}.cmd")
            } else {
                program.clone()
            });
            if !launcher.is_file() {
                return Err(unavailable(&format!(
                    "the overlay exposes no command {program}"
                )));
            }
            let launcher = launcher.to_string_lossy();
            if cfg!(windows) {
                start.script = Some(windows_launcher_line(&launcher, &start.argv[1..])?);
                start.shell = Some("cmd".to_owned());
                start.argv.clear();
            } else {
                start.argv[0] = launcher.into_owned();
            }
        }
        put_contributions(&placed, &mut start);
        let slot = self.shared.acquire()?;
        let process = placed.env.provider().start(start)?;
        Ok(track::process(&self.shared, process, slot))
    }

    fn open_terminal(
        &self,
        place: &str,
        mut request: TerminalOpen,
    ) -> Result<Object<dyn Terminal>, ProviderError> {
        let placed = self.place(place)?;
        Self::part(&placed, Part::Terminal)?;
        put_terminal_contributions(&placed, &mut request);
        let slot = self.shared.acquire()?;
        let terminal = placed.env.provider().open_terminal(request)?;
        Ok(track::terminal(&self.shared, terminal, slot))
    }

    fn stat(&self, place: &str, path: &str, follow: bool) -> Result<FileStat, ProviderError> {
        let placed = self.place(place)?;
        Self::part(&placed, Part::Files)?;
        fileops::stat(&placed, path, follow)
    }

    fn list(
        &self,
        place: &str,
        path: &str,
        after: &str,
        max: u32,
    ) -> Result<Listing, ProviderError> {
        let placed = self.place(place)?;
        Self::part(&placed, Part::Files)?;
        fileops::list(&placed, path, after, max, self.limits.max_listing)
    }

    fn read_file(&self, place: &str, path: &str, max_bytes: u64) -> Result<Bytes, ProviderError> {
        let placed = self.place(place)?;
        Self::part(&placed, Part::Files)?;
        let limit = smallest(max_bytes, self.limits.max_buffered_bytes);
        fileops::read(&placed, path, limit).map(Bytes)
    }

    fn write_file(
        &self,
        place: &str,
        path: &str,
        data: &[u8],
        options: WriteModel,
    ) -> Result<(), ProviderError> {
        let placed = self.place(place)?;
        Self::part(&placed, Part::Files)?;
        fileops::write(&placed, path, data, &options)
    }

    fn open_file(
        &self,
        place: &str,
        path: &str,
        options: OpenModel,
    ) -> Result<Object<dyn File>, ProviderError> {
        let placed = self.place(place)?;
        Self::part(&placed, Part::Files)?;
        let slot = self.shared.acquire()?;
        let file = fileops::open(&placed, path, options)?;
        Ok(track::file(&self.shared, file, slot))
    }

    fn create_dir(
        &self,
        place: &str,
        path: &str,
        parents: bool,
        mode: Option<u32>,
    ) -> Result<(), ProviderError> {
        let placed = self.place(place)?;
        Self::part(&placed, Part::Files)?;
        fileops::create_dir(&placed, path, parents, mode)
    }

    fn remove(&self, place: &str, path: &str, recursive: bool) -> Result<(), ProviderError> {
        let placed = self.place(place)?;
        Self::part(&placed, Part::Files)?;
        fileops::remove(&placed, path, recursive)
    }

    fn rename(
        &self,
        place: &str,
        from_path: &str,
        to_path: &str,
        overwrite: bool,
    ) -> Result<(), ProviderError> {
        let placed = self.place(place)?;
        Self::part(&placed, Part::Files)?;
        fileops::rename(&placed, from_path, to_path, overwrite)
    }

    fn read_link(&self, place: &str, path: &str) -> Result<String, ProviderError> {
        let placed = self.place(place)?;
        Self::part(&placed, Part::Files)?;
        fileops::read_link(&placed, path)
    }

    fn symlink(
        &self,
        place: &str,
        target: &str,
        link: &str,
        to_directory: bool,
    ) -> Result<(), ProviderError> {
        let placed = self.place(place)?;
        Self::part(&placed, Part::Files)?;
        fileops::symlink(&placed, target, link, to_directory)
    }

    fn set_times(
        &self,
        place: &str,
        path: &str,
        accessed: Option<TimeModel>,
        modified: Option<TimeModel>,
    ) -> Result<(), ProviderError> {
        let placed = self.place(place)?;
        Self::part(&placed, Part::Files)?;
        fileops::set_times(&placed, path, accessed, modified)
    }

    fn set_mode(&self, place: &str, path: &str, mode: u32) -> Result<(), ProviderError> {
        let placed = self.place(place)?;
        Self::part(&placed, Part::Files)?;
        fileops::set_mode(&placed, path, mode)
    }

    fn fetch(&self, request: HttpRequest) -> Result<HttpReply, ProviderError> {
        self.shared.live()?;
        let limit = smallest(
            request.max_reply_bytes.unwrap_or(http::MAX_REPLY_BYTES),
            self.limits.max_buffered_bytes,
        );
        let network = self.network()?;
        fetch(&network, request, limit, self.gate.as_ref())
    }

    fn begin(&self, request: HttpRequest) -> Result<Object<dyn ReachExchange>, ProviderError> {
        self.shared.live()?;
        let slot = self.shared.acquire()?;
        let network = self.network()?;
        exchange::begin(&self.shared, network, request, slot, self.gate.clone())
    }

    fn egress(&self, id: &str) -> Result<Object<dyn batey_net::egress::Egress>, ProviderError> {
        self.egress_for(id)
    }

    fn secret(&self, id: &str) -> Result<Secret<String>, ProviderError> {
        self.secret_for(id)
    }

    fn services(&self) -> Result<Vec<ServiceOffer>, ProviderError> {
        self.shared.live()?;
        Ok(crate::contributions::current().services())
    }

    fn service(&self, name: &str) -> Result<ServiceOffer, ProviderError> {
        self.shared.live()?;
        crate::contributions::current()
            .service_offer(name)
            .ok_or_else(|| files::failure(word::NOT_FOUND, &format!("no service {name}")))
    }

    fn config(&self, path: &str) -> Result<ConfigHeld, ProviderError> {
        self.shared.live()?;
        crate::contributions::config_at(path).map_err(|why| files::failure(word::INVALID, &why))
    }
}

/// The smaller of two limits, where `0` is no limit.
fn smallest(asked: u64, host: u64) -> u64 {
    match (asked, host) {
        (0, other) | (other, 0) => other,
        (left, right) => left.min(right),
    }
}

/// Sends a buffered request with the account's destination policy, when it has one.
fn fetch(
    network: &Network,
    request: HttpRequest,
    limit: u64,
    gate: Option<&OwnGate>,
) -> Result<HttpReply, ProviderError> {
    check_account_request(&request, gate.is_some())?;
    client::fetch(
        network,
        request,
        limit,
        gate.map(|gate| gate.as_ref() as Gate<'_>),
    )
}

fn check_account_request(request: &HttpRequest, account: bool) -> Result<(), ProviderError> {
    if account {
        let refusal = if request.method.eq_ignore_ascii_case("CONNECT") {
            Some("account HTTP cannot open a CONNECT tunnel")
        } else if request
            .headers
            .iter()
            .any(|header| header.name.eq_ignore_ascii_case("host"))
        {
            Some("account HTTP takes the Host header from the URL")
        } else {
            None
        };
        if let Some(refusal) = refusal {
            return Err(http::failure(http::word::INVALID, refusal));
        }
    }
    Ok(())
}
