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

use std::sync::{Arc, Mutex, PoisonError};

use agentic_host::environment::State;
use agentic_host::{EnvironmentInfo, unavailable};
use canoa::environment::files::{self, word};
use canoa::environment::model::{ExecStart, FileStat, OpenModel, TerminalOpen, TimeModel};
use canoa::environment::{File, Process, Terminal};
use canoa::network::Network;
use canoa::reach::{
    self as kind, ConfigHeld, HostReach, HttpReply, HttpRequest, Listing, PlaceInfo, ReachExchange,
    ReachScope, ServiceOffer, WriteModel,
};
use coqui_acp_api::guatiao::Bytes;
use coqui_acp_api::guatiao::library::{Object, ProviderError};
use coqui_acp_env::Env;

use crate::config::ReachConfig;
use crate::environments::Environments;

mod exchange;
mod fileops;
mod http;
mod lend;
mod scope;
mod track;

#[cfg(test)]
mod tests;

#[cfg(test)]
pub(crate) mod seen;

#[cfg(test)]
mod lent_tests;

pub(crate) use lend::{account, host, install, session};
pub(crate) use scope::Resolver;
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
        }
    }

    /// The network of the route this reach's requests leave by, opened now when it is not yet.
    fn network(&self) -> Result<Arc<Network>, ProviderError> {
        let mut held = self.network.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(network) = held.as_ref() {
            return Ok(Arc::clone(network));
        }
        let network = (self.resolver)().map_err(|why| kind::failure(kind::word::ROUTE, &why))?;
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

/// Gives a program a script starts in `placed` the variables the loaded extensions contribute for it (scopes `all` and `reach`, in a
/// place their `places` name), below the ones the call set. A list a contribution would put paths in is left alone in a place that is
/// not this computer: its own value is not known here.
fn put_contributions(placed: &Placed, start: &mut ExecStart) {
    if start.clear_env {
        return;
    }
    let local = placed.info.local;
    let mut groups = crate::contributions::current().env_groups();
    if !local {
        for (_, ops) in &mut groups {
            ops.retain(|op| {
                !matches!(
                    op.action,
                    canoa::contribution::EnvAction::Prepend
                        | canoa::contribution::EnvAction::Append
                )
            });
        }
    }
    if groups.iter().all(|(_, ops)| ops.is_empty()) {
        return;
    }
    let windows = placed.info.paths == "windows";
    let applied = canoa::contribution::apply_env(
        &groups,
        canoa::contribution::Surface::Reach {
            place: &placed.name,
        },
        windows,
        &|name| {
            if local {
                std::env::var(name).ok()
            } else {
                None
            }
        },
    );
    let same = |a: &str, b: &str| {
        if windows {
            a.eq_ignore_ascii_case(b)
        } else {
            a == b
        }
    };
    let mut last: Vec<(String, Option<String>)> = Vec::new();
    for each in applied {
        match last.iter_mut().find(|(name, _)| same(name, &each.name)) {
            Some(held) => *held = (each.name, each.value),
            None => last.push((each.name, each.value)),
        }
    }
    let first: Vec<_> = last
        .into_iter()
        .filter(|(name, _)| !start.env.iter().any(|set| same(&set.name, name)))
        .map(|(name, value)| match value {
            Some(value) => agentic_host::model::EnvVar::set(name, value),
            None => agentic_host::model::EnvVar::remove(name),
        })
        .collect();
    start.env.splice(0..0, first);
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
        put_contributions(&placed, &mut start);
        let slot = self.shared.acquire()?;
        let process = placed.env.provider().start(start)?;
        Ok(track::process(&self.shared, process, slot))
    }

    fn open_terminal(
        &self,
        place: &str,
        request: TerminalOpen,
    ) -> Result<Object<dyn Terminal>, ProviderError> {
        let placed = self.place(place)?;
        Self::part(&placed, Part::Terminal)?;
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
            request.max_reply_bytes.unwrap_or(kind::MAX_REPLY_BYTES),
            self.limits.max_buffered_bytes,
        );
        let network = self.network()?;
        http::fetch(&network, request, limit)
    }

    fn begin(&self, request: HttpRequest) -> Result<Object<dyn ReachExchange>, ProviderError> {
        self.shared.live()?;
        let slot = self.shared.acquire()?;
        let network = self.network()?;
        exchange::begin(&self.shared, network, request, slot)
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
