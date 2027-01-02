//! Roles: a pool named by the work (`planner`, `executor`, any the person writes) whose members are agents with an account, a model, an
//! effort and a profile, in order. A role names no agent, account, standard or capability of its own: every value is what the host
//! discovers, and which member serves is `coqui-acp-pool`'s decision over what [`Gather`] says of each.
//!
//! [`Gather`] is the host's side of the pool's seams: whether a member's agent is offered and installed, whether its account is held,
//! lists the model and has the capabilities the role needs, and what its provider reports of its allowances. The same standing answers
//! [`coqui_acp_pool::Availability`] and [`coqui_acp_pool::UsageSource`], so the two never disagree.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "the memory shared between threads and the lookups are std's"
)]

use std::cell::{Cell, RefCell};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, LazyLock, mpsc};
use std::time::{Duration, Instant};

use coqui_acp_api::LOCAL_ACCOUNT;
use coqui_acp_pool::{
    Ask, Availability, Basics, Fit, Hold, Holds, Member, Pool, SharedMemory, Standing, Strategy,
    UsageSource, fits,
};
use serde::Serialize;

use crate::accounts::Accounts;
use crate::config::{Config, EntryKind, RoleConfig, RoleMember};
use crate::limits::Limits;
use crate::makers::Makers;
use crate::options::limits::Endpoints;
use crate::options::{self, harness_of, offering};
use crate::pools::{gather, policy};

pub(crate) mod drive;
pub(crate) mod hub;
pub(crate) mod switch;

pub(crate) use hub::Hub;

#[cfg(test)]
mod tests;

/// The turns of every role of this process share one memory, so a `round_robin` role goes on from the member after the last that took
/// a turn and `headroom` knows who was used last.
pub(crate) static MEMORY: LazyLock<SharedMemory> = LazyLock::new(SharedMemory::new);

/// What an agent entry is: the kind of program that runs it, equal for entries that run the same harness, so a session that moves
/// prefers a member of the same one. An entry the host does not know is its own group.
pub(crate) fn group_of(config: &Config, agent: &str) -> String {
    match config.entry(agent).map(|entry| &entry.kind) {
        Some(EntryKind::Harness { harness, .. }) => format!("harness:{harness}"),
        Some(EntryKind::Agent { program, .. }) => format!("program:{}", program.to_string_lossy()),
        _ => format!("entry:{agent}"),
    }
}

/// The role `name` as the shared pool code sees it, with the settings `[host.usage]` gives.
pub(crate) fn pool_of(config: &Config, name: &str, role: &RoleConfig) -> Pool<RoleMember> {
    let settings =
        coqui_acp_pool::Settings::default().unknown_permille(config.usage.unknown_permille);
    role.pool(name, &|agent| group_of(config, agent), settings)
}

/// How the refusal of a pick names the members it was told to leave out.
pub(crate) const LEFT_OUT_NOTE: &str = "left out of this run: ";

/// Whether `member` runs on the agent entry or the account called `name`: its entry, its account (its entry's default when it
/// names none), or one of the accounts of a pool that is its account.
pub(crate) fn runs_on(config: &Config, member: &RoleMember, name: &str) -> bool {
    if member.agent == name {
        return true;
    }
    let entry = config
        .entries
        .iter()
        .find(|entry| entry.name == member.agent);
    let account = member.account.as_deref().or_else(|| match &entry?.kind {
        EntryKind::Harness { accounts, .. } => {
            Some(accounts.first().map_or(LOCAL_ACCOUNT, String::as_str))
        }
        _ => None,
    });
    account.is_some_and(|account| {
        account == name
            || config
                .pools
                .get(account)
                .is_some_and(|pool| pool.accounts.iter().any(|each| each == name))
    })
}

/// The login a turn of the role member called `member` ran on, as seats and readings name it, and the model canoa.cfg gives the
/// member: `account`'s login, else that of the account the member names.
pub(crate) fn login_of_member(
    config: &Config,
    member: &str,
    account: Option<&str>,
) -> Option<(String, Option<String>)> {
    let seat = config
        .roles
        .values()
        .flat_map(|role| &role.members)
        .find(|each| each.id() == member)?;
    let login =
        crate::run::seats::login_of(config, &seat.agent, account.or(seat.account.as_deref()))
            .unwrap_or_else(|| crate::run::seats::agent_login(&seat.agent));
    Some((login, seat.model.clone()))
}

/// The name of the account whose usage is recorded under `id`; none when canoa.cfg has none, as for an entry recorded under its
/// own name.
fn account_recorded_as<'a>(config: &'a Config, id: &str) -> Option<&'a str> {
    let own = id
        .strip_prefix(LOCAL_ACCOUNT)
        .is_some_and(|rest| rest.starts_with(':'));
    if own {
        return Some(LOCAL_ACCOUNT);
    }
    config
        .accounts
        .iter()
        .find(|(_, account)| account.usage_id() == id)
        .map(|(name, _)| name.as_str())
}

/// Whether canoa.cfg has an agent entry, an account or a pool of accounts called `name`; `local`, every agent's own login, is
/// one.
pub(crate) fn is_named(config: &Config, name: &str) -> bool {
    name == LOCAL_ACCOUNT
        || config.entries.iter().any(|entry| entry.name == name)
        || config.accounts.contains_key(name)
        || config.pools.contains_key(name)
}

/// The members of `pool` whose usage is read together, best first: those of one priority while priority decides first, since a
/// lower one is not chosen while a higher one can serve, else all of them.
pub(crate) fn levels(pool: &Pool<RoleMember>) -> Vec<Vec<usize>> {
    if !matches!(pool.strategies.first(), None | Some(Strategy::Priority)) {
        return vec![(0..pool.members.len()).collect()];
    }
    let mut levels: BTreeMap<Reverse<i32>, Vec<usize>> = BTreeMap::new();
    for (at, member) in pool.members.iter().enumerate() {
        levels.entry(Reverse(member.priority)).or_default().push(at);
    }
    levels.into_values().collect()
}

/// Reads each of `wanted`, a decision's gather and one of its members, and keeps the answer in that gather, the members of
/// different logins at the same time: a provider may take seconds to say what a login has left. One login's members are read
/// one after another, so that it is asked once.
pub(crate) fn read_at_once(wanted: &[(&Gather<'_>, &Member<RoleMember>)], ask: &Ask<'_>) {
    let mut logins: BTreeMap<String, Vec<(usize, &Member<RoleMember>)>> = BTreeMap::new();
    for (at, (gather, member)) in wanted.iter().enumerate() {
        if !gather.kept.borrow().contains_key(&key_of(member, ask)) {
            let login = gather.login(&member.payload);
            logins.entry(login).or_default().push((at, *member));
        }
    }
    if logins.len() < 2 {
        for (at, member) in logins.into_values().flatten() {
            wanted[at].0.fetch(member, ask);
        }
        return;
    }
    // The threads read through the same home's readings as this one.
    let book = crate::run::readings::current();
    let read: Vec<(usize, BTreeMap<String, Standing>)> = std::thread::scope(|scope| {
        let threads: Vec<_> = logins
            .into_values()
            .map(|members| {
                let members: Vec<_> = members
                    .into_iter()
                    .map(|(at, member)| (at, wanted[at].0.another(), member))
                    .collect();
                let book = book.clone();
                scope.spawn(move || {
                    let read = move || {
                        members
                            .into_iter()
                            .map(|(at, gather, member)| {
                                gather.fetch(member, ask);
                                (at, gather.kept.into_inner())
                            })
                            .collect::<Vec<_>>()
                    };
                    crate::run::readings::through_any(book.as_ref(), read)
                })
            })
            .collect();
        threads
            .into_iter()
            .flat_map(|thread| {
                thread
                    .join()
                    .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
            })
            .collect()
    });
    for (at, kept) in read {
        wanted[at].0.kept.borrow_mut().extend(kept);
    }
}

/// What is said of a member whose login did not answer within the time a listing waits.
pub(crate) const NOT_READ: &str =
    "not read in time: its provider had not answered the usage request";

/// [`read_at_once`] for a listing, which waits `limit` and no longer: each login is read on a thread of its own, and a member
/// whose login has not answered by then stands as its last reading says, or is held out as [`NOT_READ`] when it has none. A reading
/// that comes later is still kept for the home.
pub(crate) fn read_within(
    wanted: &[(&Gather<'_>, &Member<RoleMember>)],
    now: i64,
    limit: Duration,
) {
    let Some((first, _)) = wanted.first() else {
        return;
    };
    // The threads outlive this call, so each takes what it reads with it.
    let config = Arc::new(first.config.clone());
    let mut logins: BTreeMap<String, Vec<(usize, RoleConfig, Member<RoleMember>)>> =
        BTreeMap::new();
    for (at, (gather, member)) in wanted.iter().enumerate() {
        logins
            .entry(gather.login(&member.payload))
            .or_default()
            .push((at, gather.role.clone(), (*member).clone()));
    }
    let book = crate::run::readings::current();
    let (sender, receiver) = mpsc::channel();
    for members in logins.into_values() {
        let (config, store) = (Arc::clone(&config), Arc::clone(first.store));
        let (book, sender) = (book.clone(), sender.clone());
        std::thread::spawn(move || {
            let endpoints = Endpoints::default();
            crate::run::readings::through_any(book.as_ref(), || {
                for (at, role, member) in members {
                    let gather = Gather::new(&config, &store, &endpoints, &role);
                    gather.fetch(&member, &Ask::new(now));
                    // Nobody listens once the listing has stopped waiting.
                    let _ = sender.send((at, gather.kept.into_inner()));
                }
            });
        });
    }
    drop(sender);
    let until = Instant::now() + limit;
    let mut unread: BTreeSet<usize> = (0..wanted.len()).collect();
    while !unread.is_empty() {
        let left = until.saturating_duration_since(Instant::now());
        let Ok((at, kept)) = receiver.recv_timeout(left) else {
            break;
        };
        unread.remove(&at);
        wanted[at].0.kept.borrow_mut().extend(kept);
    }
    for at in unread {
        let (gather, member) = wanted[at];
        gather.go_by_last_reading(member, now);
    }
}

/// What a gather keeps the standing of `member` under.
fn key_of(member: &Member<RoleMember>, ask: &Ask<'_>) -> String {
    format!("{}\0{:?}", member.id, ask.model)
}

/// What the host knows of each member of a role, asked once for each and kept for the length of one decision.
pub(crate) struct Gather<'a> {
    pub(crate) config: &'a Config,
    pub(crate) store: &'a Arc<Accounts>,
    pub(crate) endpoints: &'a Endpoints,
    pub(crate) role: &'a RoleConfig,
    /// The spending limits that hold a member out while one of them is at its stop.
    limits: Option<Arc<Limits>>,
    /// The sessions and tasks of roles, which know which members just ran out.
    hub: Option<Arc<Hub>>,
    kept: RefCell<BTreeMap<String, Standing>>,
    /// Set once a member not read is held out instead of read.
    frozen: Cell<bool>,
}

impl<'a> Gather<'a> {
    pub(crate) fn new(
        config: &'a Config,
        store: &'a Arc<Accounts>,
        endpoints: &'a Endpoints,
        role: &'a RoleConfig,
    ) -> Self {
        Self {
            config,
            store,
            endpoints,
            role,
            limits: None,
            hub: None,
            kept: RefCell::new(BTreeMap::new()),
            frozen: Cell::new(false),
        }
    }

    /// A gather of the same things that has read nothing, for another thread.
    fn another(&self) -> Self {
        Self::new(self.config, self.store, self.endpoints, self.role)
            .limited_by(self.limits.clone())
            .watched_by(self.hub.clone())
    }

    /// From now on a member is read only by [`Self::read_ahead`], and until then is held out: a decision made inside a write
    /// reads nothing, and neither does one for a member it has no need to choose.
    pub(crate) fn hold_unread(&self) {
        self.frozen.set(true);
    }

    /// Reads the members of `pool` at `at` that are not read yet, those of different logins at the same time.
    pub(crate) fn read_ahead(&self, pool: &Pool<RoleMember>, at: &[usize], ask: &Ask<'_>) {
        let wanted: Vec<_> = at
            .iter()
            .filter_map(|&at| pool.members.get(at))
            .map(|member| (self, member))
            .collect();
        read_at_once(&wanted, ask);
    }

    /// The login `seat` runs on, as seats and readings name it.
    fn login(&self, seat: &RoleMember) -> String {
        crate::run::seats::login_of(self.config, &seat.agent, seat.account.as_deref())
            .unwrap_or_else(|| crate::run::seats::agent_login(&seat.agent))
    }

    /// Holds a member out while `hub` remembers that it ran out, in a turn the pool did not see end (a delegated task, a session that
    /// just moved away).
    #[must_use]
    pub(crate) fn watched_by(mut self, hub: Option<Arc<Hub>>) -> Self {
        self.hub = hub;
        self
    }

    /// Holds a member out while a spending limit that stops turns covers its account, profile or model.
    #[must_use]
    pub(crate) fn limited_by(mut self, limits: Option<Arc<Limits>>) -> Self {
        self.limits = limits;
        self
    }

    /// What is known of `member` for the turn `ask` describes.
    pub(crate) fn standing(&self, member: &Member<RoleMember>, ask: &Ask<'_>) -> Standing {
        if let Some(held) = self.kept.borrow().get(&key_of(member, ask)) {
            return held.clone();
        }
        if self.frozen.get() {
            return Standing::new().unavailable("its usage was not read");
        }
        self.fetch(member, ask)
    }

    /// Reads `member` and keeps what was read.
    fn fetch(&self, member: &Member<RoleMember>, ask: &Ask<'_>) -> Standing {
        // The home's readings are read and made here whoever asks, or a limit kept there would outlast the room that lifts it.
        let book = crate::run::readings::current()
            .or_else(|| self.hub.as_ref().and_then(|hub| hub.book()));
        let mut standing =
            crate::run::readings::through_any(book.as_ref(), || self.read(member, ask));
        // What only this process heard, with no home to keep it in, holds whatever the member's agent is, until a reading made
        // since shows room.
        let model = member.payload.model.as_deref().or(ask.model);
        if let Some(hit) = self
            .hub
            .as_ref()
            .and_then(|hub| hub.hit(&member.id, ask.now))
            && !matches!(&standing.usage, coqui_acp_pool::Usage::Known(report)
                if report.observed_at > hit.noted_at
                    && crate::run::readings::shows_room(report, model, ask.now))
        {
            let until = standing
                .limited_until
                .map_or(hit.until, |had| had.max(hit.until));
            standing = standing.limited_until(until);
        }
        self.kept
            .borrow_mut()
            .insert(key_of(member, ask), standing.clone());
        standing
    }

    /// Keeps `member` as its last reading says, or held out as [`NOT_READ`]: its login did not answer in time.
    fn go_by_last_reading(&self, member: &Member<RoleMember>, now: i64) {
        let standing = self
            .last_read(member, now)
            .unwrap_or_else(|| Standing::new().unavailable(NOT_READ));
        self.kept
            .borrow_mut()
            .insert(key_of(member, &Ask::new(now)), standing);
    }

    /// How `member` stood by the last reading the home kept of its login, of any age, with the limits kept since: a run waits for
    /// the new reading, so a slow provider is no reason to tell of another member. `None` when its login was never read.
    fn last_read(&self, member: &Member<RoleMember>, now: i64) -> Option<Standing> {
        let seat = &member.payload;
        let report = crate::run::readings::current()?
            .reading(&self.login(seat))?
            .report?;
        Some(self.kept_out(
            Standing::new().usage(coqui_acp_pool::Usage::Known(report)),
            (seat, seat.account.as_deref()),
            seat.model.as_deref(),
            now,
        ))
    }

    /// `standing` with the limit any process of the home kept for the login of `account` and `model`, which holds that login alone:
    /// of a pool, its other accounts go on serving.
    fn kept_out(
        &self,
        standing: Standing,
        (seat, account): (&RoleMember, Option<&str>),
        model: Option<&str>,
        now: i64,
    ) -> Standing {
        let login = crate::run::seats::login_of(self.config, &seat.agent, account)
            .unwrap_or_else(|| crate::run::seats::agent_login(&seat.agent));
        match crate::run::readings::current()
            .and_then(|book| book.limited_until(&login, model, now))
        {
            Some(until) => standing.limited_until(until),
            None => standing,
        }
    }

    fn read(&self, member: &Member<RoleMember>, ask: &Ask<'_>) -> Standing {
        let seat = &member.payload;
        let model = seat.model.as_deref().or(ask.model);
        let Some(entry) = self.config.entry(&seat.agent) else {
            return Standing::new().unavailable(format!("no agent called {}", seat.agent));
        };
        let built = match harness_of(entry, Makers::of(self.config), &self.config.extensions) {
            Ok(built) => built,
            // An agent that is no harness has no account, model list or history to move: it serves a new session, with its usage
            // as the host infers it.
            Err(_) => {
                return self.kept_out(
                    Standing::new().carries(false),
                    (seat, seat.account.as_deref()),
                    model,
                    ask.now,
                );
            }
        };
        let built = match offering(self.config, entry, built, self.store, true) {
            Ok(built) => built,
            Err(why) => return Standing::new().unavailable(why),
        };
        let pool = match &seat.account {
            Some(name) => built.pool_named(name, true),
            None => built.default_pool(true),
        };
        let names: Vec<String> = match (pool, &seat.account) {
            (Some(pool), _) => pool.usable(true).map(|each| each.name.clone()).collect(),
            (None, Some(name)) => vec![name.clone()],
            (None, None) => vec![
                built
                    .offered()
                    .first()
                    .map_or_else(|| LOCAL_ACCOUNT.to_owned(), |(name, ..)| name.clone()),
            ],
        };
        let current = (ask.current == Some(member.id.as_str())).then(|| names.first().cloned());
        let standings = gather::candidates(
            self.config,
            &built,
            &names,
            (model, current.flatten().as_deref()),
            (&[], self.endpoints),
            true,
        );
        let now = ask.now;
        let harness = member
            .group
            .strip_prefix("harness:")
            .unwrap_or(&member.group);
        let standings: Vec<Standing> = standings
            .into_iter()
            .zip(&names)
            .map(|(standing, name)| {
                let mut standing = self.kept_out(standing, (seat, Some(name)), model, now);
                if let Some((why, until)) = self.stopped(name, harness, seat, model) {
                    let hold = Hold::new(why);
                    standing = standing.hold(match until {
                        Some(until) => hold.until(until),
                        None => hold,
                    });
                }
                standing
            })
            .collect();
        // Of a pool of accounts, the first that can serve stands for the member; when none can, the first says why.
        let mut standing = standings
            .iter()
            .find(|each| each.unavailable.is_none() && policy::blocker(each, model, now).is_none())
            .or_else(|| standings.first())
            .cloned()
            .unwrap_or_default();
        if standing.unavailable.is_none()
            && let (Some(model), false) = (model, self.role.needs.is_empty())
            && let Some(name) = names.first()
        {
            let listed = options::as_account(self.config, &built, name, true);
            if let Some(info) = listed.models.iter().find(|info| info.id == model)
                && let Fit::No(missing) = fits(&self.role.needs, &info.capabilities)
            {
                standing = standing.unavailable(format!(
                    "model {model} lacks {}, which the role needs",
                    missing.join(", ")
                ));
            }
        }
        standing
    }

    /// The spending limit that stops turns on `account` for this member, as its words and when its window ends.
    fn stopped(
        &self,
        account: &str,
        harness: &str,
        seat: &RoleMember,
        model: Option<&str>,
    ) -> Option<(String, Option<i64>)> {
        let limits = self.limits.as_ref()?;
        let account = if account == LOCAL_ACCOUNT {
            format!("local:{harness}")
        } else {
            account.to_owned()
        };
        limits.stopped((
            Some(&account),
            Some(seat.profile.as_deref().unwrap_or("default")),
            model,
        ))
    }
}

impl Availability<RoleMember> for Gather<'_> {
    fn availability(&self, member: &Member<RoleMember>, ask: &Ask<'_>) -> Basics {
        let standing = self.standing(member, ask);
        let mut basics = Basics::new();
        if let Some(why) = standing.unavailable {
            basics = basics.unavailable(why);
        }
        if let Some(until) = standing.limited_until {
            basics = basics.limited_until(until);
        }
        if !standing.carries {
            basics = basics.cannot_carry();
        }
        basics
    }
}

impl Holds<RoleMember> for Gather<'_> {
    fn holds(&self, member: &Member<RoleMember>, _now: i64) -> Vec<Hold> {
        self.kept
            .borrow()
            .iter()
            .find(|(key, _)| key.split('\0').next() == Some(member.id.as_str()))
            .map_or_else(Vec::new, |(_, standing)| standing.holds.clone())
    }
}

impl UsageSource<RoleMember> for Gather<'_> {
    fn report(&self, member: &Member<RoleMember>) -> coqui_acp_pool::Usage {
        self.kept
            .borrow()
            .iter()
            .find(|(key, _)| key.split('\0').next() == Some(member.id.as_str()))
            .map_or(coqui_acp_pool::Usage::Unknown, |(_, standing)| {
                standing.usage.clone()
            })
    }
}

/// A member as the control channel says it, with nothing a credential or a path.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct MemberInfo {
    pub id: String,
    pub agent: String,
    pub account: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub profile: Option<String>,
    pub priority: i32,
    pub max_concurrent: Option<u32>,
    pub stop_permille: Option<u16>,
}

impl MemberInfo {
    pub(crate) fn of(member: &RoleMember) -> Self {
        Self {
            id: member.id(),
            agent: member.agent.clone(),
            account: member.account.clone(),
            model: member.model.clone(),
            effort: member.effort.clone(),
            profile: member.profile.clone(),
            priority: member.priority,
            max_concurrent: member.max_concurrent,
            stop_permille: member.stop_permille,
        }
    }
}
