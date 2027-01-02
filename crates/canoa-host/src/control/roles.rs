//! Roles on the control channel: `roles/list`, `roles/resolve`, `roles/served`, `roles/bind`, `roles/unbind` and `roles/continue`. A role is a table of canoa.cfg (`[host.roles.NAME]`),
//! written through the configuration store (`config/change`) like any other, so there is no method that sets one. Reads need the grant
//! for accounts that a pool listing needs: a key without it sees no member's account.

use std::time::{Duration, Instant};

use coqui_acp_pool::{Ask, Carry, NoneLeft, Reason, Skipped, Started, Starter, Switchboard};

use super::roles_rows::{
    BindParams, BoundReply, ContinueParams, ContinuedReply, MemberRow, MoveEndpoint, MoveRow,
    NoneLeftRow, ResolveParams, ResolvedReply, RoleList, RoleRow, ServedParams, ServedReply,
    SkippedRow, UnbindParams, UnboundReply,
};
use super::{BAD_PARAMS, Control, NOT_FOUND, REFUSED, bad};
use crate::config::{Config, RoleConfig, RoleMember};
use crate::options::limits::Endpoints;
use crate::roles::switch::{Idle, Mover};
use crate::roles::{self, Gather, MEMORY, MemberInfo};

type Refused = (i32, String);

/// A member that could not serve, with the words that say why and when it may.
fn skipped_row(skipped: &Skipped) -> SkippedRow {
    SkippedRow {
        member: skipped.member.clone(),
        why: skipped.reason.text(),
        until: skipped.reason.until(),
        allowance: skipped.reason.is_allowance(),
        unavailable: matches!(skipped.reason, Reason::Unavailable(_)),
    }
}

fn none_row(none: &NoneLeft) -> NoneLeftRow {
    NoneLeftRow {
        message: none.message("member"),
        skipped: none.reasons.iter().map(skipped_row).collect(),
        soonest: none.soonest,
    }
}

fn required_text<'a>(value: Option<&'a str>, key: &str) -> Result<&'a str, Refused> {
    value.ok_or_else(|| bad(&format!("{key} is missing or not text")))
}

impl Control {
    /// A task of a role ran out on `member`, on `account` when its agent named it: the pool leaves it out for the next session or
    /// task. With the home's seats the limit is kept for the login and the member's model, where every process of the home reads
    /// it; else this process remembers it.
    pub(crate) fn note_role_limit(
        &self,
        member: &str,
        account: Option<&str>,
        hit: &coqui_acp_api::LimitHit,
    ) {
        let now = crate::usage_splice::unix_now();
        if let Some(book) = &self.seats
            && let Some(config) = self
                .accounts()
                .ok()
                .and_then(|accounts| accounts.config().ok())
            && let Some((login, model)) = roles::login_of_member(&config, member, account)
            && book.note_limit_hit(&login, model.as_deref(), hit)
        {
            return;
        }
        if let Some(hub) = &self.roles {
            hub.note_limit(member, crate::usage_splice::lapses_at(hit), now);
        }
    }

    /// A task given to `source` by its name ran out on `model`, on `account` when it named one: kept with the home's seats for
    /// that login, so no role is given it meanwhile. Without them nothing is kept: no member's id names such a task.
    pub(crate) fn note_source_limit(
        &self,
        (source, account): (&str, Option<&str>),
        model: Option<&str>,
        hit: &coqui_acp_api::LimitHit,
    ) {
        let Some(book) = &self.seats else { return };
        let Some(config) = self
            .accounts()
            .ok()
            .and_then(|accounts| accounts.config().ok())
        else {
            return;
        };
        let login = crate::run::seats::login_of(&config, source, account)
            .unwrap_or_else(|| crate::run::seats::agent_login(source));
        book.note_limit_hit(&login, model, hit);
    }

    /// A task ended well on `account` when its agent named it: given to `source` by its name on `model`, or by a role to `member`.
    /// The limit kept for that login and model is over.
    pub(crate) fn lift_task_limit(
        &self,
        member: Option<&str>,
        (source, account): (&str, Option<&str>),
        model: Option<&str>,
    ) {
        if let (Some(hub), Some(member)) = (&self.roles, member) {
            hub.forget_limit(member);
        }
        let Some(book) = &self.seats else { return };
        let Some(config) = self
            .accounts()
            .ok()
            .and_then(|accounts| accounts.config().ok())
        else {
            return;
        };
        let served = match member {
            Some(member) => roles::login_of_member(&config, member, account),
            None => Some((
                crate::run::seats::login_of(&config, source, account)
                    .unwrap_or_else(|| crate::run::seats::agent_login(source)),
                model.map(str::to_owned),
            )),
        };
        if let Some((login, model)) = served {
            book.lift_limit(&login, model.as_deref());
        }
    }

    fn watching(&self) -> Option<std::sync::Arc<crate::roles::Hub>> {
        self.roles.clone()
    }

    /// The spending limits of this host, which hold a role's member out while one is at its stop.
    fn spending_limits(&self) -> Option<std::sync::Arc<crate::limits::Limits>> {
        self.usage.as_ref().and_then(|log| log.rules())
    }

    fn role_of<'a>(
        config: &'a Config,
        name: Option<&str>,
    ) -> Result<(&'a str, &'a RoleConfig), Refused> {
        let name = required_text(name, "role")?;
        config
            .roles
            .get_key_value(name)
            .map(|(name, role)| (name.as_str(), role))
            .ok_or_else(|| (NOT_FOUND, format!("no role called {name}")))
    }

    /// What `role` would give a turn on `model`: the member, how it was chosen, and each member left out with the reason.
    pub(super) fn resolved(
        &self,
        config: &Config,
        (name, role): (&str, &RoleConfig),
        (model, current): (Option<&str>, Option<&str>),
        endpoints: &Endpoints,
    ) -> Result<Resolved, Refused> {
        self.resolved_each(config, &[(name, role)], (model, current), endpoints)?
            .into_iter()
            .next()
            .ok_or_else(|| (REFUSED, format!("role {name} could not be resolved")))
    }

    /// [`Self::resolved`] for each of `roles`, in order, every member of all of them read first, those of different logins at
    /// the same time.
    fn resolved_each(
        &self,
        config: &Config,
        roles: &[(&str, &RoleConfig)],
        (model, current): (Option<&str>, Option<&str>),
        endpoints: &Endpoints,
    ) -> Result<Vec<Resolved>, Refused> {
        let accounts = self.accounts()?;
        let store = crate::accounts::Accounts::open(config, accounts.home_dir())
            .map_err(|error| (REFUSED, error.to_string()))?;
        let pools: Vec<_> = roles
            .iter()
            .map(|(name, role)| roles::pool_of(config, name, role))
            .collect();
        let gathers: Vec<_> = roles
            .iter()
            .map(|(_, role)| {
                Gather::new(config, &store, endpoints, role)
                    .limited_by(self.spending_limits())
                    .watched_by(self.watching())
            })
            .collect();
        let now = crate::usage_splice::unix_now();
        let wanted: Vec<_> = gathers
            .iter()
            .zip(&pools)
            .flat_map(|(gather, pool)| pool.members.iter().map(move |member| (gather, member)))
            .collect();
        roles::read_at_once(&wanted, &asked(now, model, current));
        Ok(roles
            .iter()
            .zip(&pools)
            .zip(&gathers)
            .map(|(((_, role), pool), gather)| {
                let starter = Mover::new(&Idle, "", &[]);
                Switchboard::new(pool, &*MEMORY, gather, &starter)
                    .usage(gather)
                    .holds(gather)
                    .resolve(&asked(now, model, current).stick(role.stick))
                    .map(|chosen| {
                        let member = role.members[chosen.index].clone();
                        (chosen, member)
                    })
            })
            .collect())
    }

    /// `roles/list` `{}`: every role with its members in order and which member serves now, each member left out with its reason.
    pub(super) fn roles_list(&self, endpoints: &Endpoints) -> Result<RoleList, Refused> {
        let config = self.accounts()?.config()?;
        let mut rows = Vec::new();
        for (name, role) in &config.roles {
            let answer = self.resolved(&config, (name, role), (None, None), endpoints)?;
            let (serving, skipped) = match &answer {
                Ok((chosen, _)) => (Some(chosen.member.clone()), chosen.skipped.clone()),
                Err(none) => (None, none.reasons.clone()),
            };
            let members = role
                .members
                .iter()
                .map(|member| {
                    let id = member.id();
                    MemberRow {
                        member: MemberInfo::of(member),
                        serving: serving.as_deref() == Some(id.as_str()),
                        why_not: skipped
                            .iter()
                            .find(|each| each.member == id)
                            .map(skipped_row),
                    }
                })
                .collect();
            rows.push(RoleRow {
                name: name.clone(),
                title: role.title.clone(),
                strategy: role
                    .strategies
                    .as_slice()
                    .iter()
                    .map(|each| each.name())
                    .collect(),
                needs: role.needs.clone(),
                stick: role.stick,
                handover: match role.handover {
                    crate::config::Handover::Auto => "auto",
                    crate::config::Handover::Ask => "ask",
                },
                resume_prompt: role.resume_prompt.clone(),
                ends_with: role.ends_with.clone(),
                retry_task: role.retry_task,
                run_limits: role.run.changed(),
                serving,
                members,
                nothing_left: answer.as_ref().err().map(none_row),
            });
        }
        Ok(RoleList {
            roles: rows,
            limits: crate::config::RunLimits::bounds().into_iter().collect(),
        })
    }

    /// `roles/resolve` `{"role", "model"?, "current"?}`: the member a new session of the role would run on (`current` is the member a
    /// session runs on now, which stays while it can serve), with `why` (`start`, `kept`, `in_turn`, `exhausted`), whether its usage
    /// was reported, and each member left out. Nothing is started and no round-robin turn is taken. With no member left it is refused
    /// with the reason of each and when the soonest allowance refills.
    pub(super) fn roles_resolve(
        &self,
        asked: &ResolveParams,
        endpoints: &Endpoints,
    ) -> Result<ResolvedReply, Refused> {
        let config = self.accounts()?.config()?;
        let role = Self::role_of(&config, asked.role.as_deref())?;
        match self.resolved(
            &config,
            role,
            (asked.model.as_deref(), asked.current.as_deref()),
            endpoints,
        )? {
            Ok((chosen, member)) => Ok(ResolvedReply {
                role: role.0.to_owned(),
                member: MemberInfo::of(&member),
                moved: chosen.moved,
                why: chosen.why.name(),
                left: chosen.left,
                usage_known: chosen.usage_known,
                usage_pending: chosen.usage_pending,
                same_harness: chosen.same_group,
                skipped: chosen.skipped.iter().map(skipped_row).collect(),
            }),
            Err(none) => Err((REFUSED, none.message("member"))),
        }
    }

    /// `roles/served` `{"entry", "session"}`: the turns of a session that a role served, in order, each with the member, how it was
    /// chosen and, for a move, the member it left.
    pub(super) fn roles_served(&self, asked: &ServedParams) -> Result<ServedReply, Refused> {
        let moves = self
            .history
            .as_ref()
            .ok_or((REFUSED, crate::history::StoreError::Off.to_string()))?;
        let entry = asked
            .entry
            .as_deref()
            .ok_or_else(|| bad("entry is needed"))?;
        let session = asked
            .session
            .as_deref()
            .ok_or_else(|| bad("session is needed"))?;
        if entry.len() > 256 || session.len() > 256 {
            return Err((
                BAD_PARAMS,
                "entry and session are at most 256 bytes".to_owned(),
            ));
        }
        let turns = moves
            .store
            .served(entry, session)
            .map_err(|error| match error {
                crate::history::StoreError::Missing => (NOT_FOUND, error.to_string()),
                other => (REFUSED, other.to_string()),
            })?;
        let moves = self
            .roles
            .as_deref()
            .map(|hub| hub.moves_of(entry, session))
            .unwrap_or_default()
            .into_iter()
            .map(|moved| MoveRow {
                role: moved.role,
                from: MoveEndpoint {
                    member: moved.from,
                    entry: moved.from_session.0,
                    session: moved.from_session.1,
                },
                to: MoveEndpoint {
                    member: moved.to,
                    entry: moved.to_session.0,
                    session: moved.to_session.1,
                },
            })
            .collect();
        Ok(ServedReply { turns, moves })
    }
}

type RoleConfigMember = crate::config::RoleMember;

/// The member a role gives, or why it gives none.
type Resolved = Result<(coqui_acp_pool::Chosen, RoleConfigMember), NoneLeft>;

/// The turn a role is asked about: at `now`, on `model`, by a session the member `current` serves.
fn asked<'a>(now: i64, model: Option<&'a str>, current: Option<&'a str>) -> Ask<'a> {
    let mut ask = Ask::new(now);
    if let Some(model) = model {
        ask = ask.model(model);
    }
    if let Some(current) = current {
        ask = ask.current(current);
    }
    ask
}

/// How long `roles/continue` looks for the move it answers: the host hears a turn end about when the client does, so a yes that
/// comes first waits for the move to ask.
const MOVE_APPEARS: Duration = Duration::from_secs(3);

impl Control {
    fn hub(&self) -> Result<&crate::roles::Hub, Refused> {
        self.roles
            .as_deref()
            .ok_or((REFUSED, "this host moves no role sessions".to_owned()))
    }

    /// `roles/bind` `{"role", "member", "entry", "session", "cwd"}`: the session `session` of `entry`, which runs in `cwd`, is served by
    /// the member `member` (a member's `id` from `roles/list`) of `role`. From then on the host moves it to the next member by itself
    /// when a turn of it ends out of usage, and records the properties of each turn under the role.
    pub(super) fn roles_bind(&self, asked: &BindParams) -> Result<BoundReply, Refused> {
        let config = self.accounts()?.config()?;
        let (name, role) = Self::role_of(&config, asked.role.as_deref())?;
        let member = required_text(asked.member.as_deref(), "member")?;
        if !role.members.iter().any(|each| each.id() == member) {
            return Err((NOT_FOUND, format!("role {name} has no member {member}")));
        }
        let (entry, session, cwd) = (
            required_text(asked.entry.as_deref(), "entry")?,
            required_text(asked.session.as_deref(), "session")?,
            required_text(asked.cwd.as_deref(), "cwd")?,
        );
        if entry.len() > 256 || session.len() > 256 || cwd.chars().any(char::is_control) {
            return Err(bad("entry, session or cwd is not one"));
        }
        self.hub()?.bind(
            entry,
            session,
            crate::roles::hub::Binding {
                role: name.to_owned(),
                member: member.to_owned(),
                cwd: cwd.to_owned(),
                moved_from: None,
            },
        );
        Ok(BoundReply { bound: true })
    }

    /// `roles/continue` `{"session", "entry"?}`: the person's yes to the move of a session that waits for it (`handover = "ask"`, a move
    /// to a member of another harness). The move goes on from the export and `roles/moved` follows when it is made. Refused with
    /// not-found when no move of that session waits.
    pub(super) fn roles_continue(&self, asked: &ContinueParams) -> Result<ContinuedReply, Refused> {
        let session = required_text(asked.session.as_deref(), "session")?;
        let hub = self.hub()?;
        let until = Instant::now() + MOVE_APPEARS;
        loop {
            if hub.go(asked.entry.as_deref(), session) {
                return Ok(ContinuedReply { continued: true });
            }
            if Instant::now() >= until {
                return Err((NOT_FOUND, format!("no move of session {session} waits")));
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// `roles/unbind` `{"entry", "session"}`: the session is no role's from now on, as when the person picks a member by hand.
    pub(super) fn roles_unbind(&self, asked: &UnbindParams) -> Result<UnboundReply, Refused> {
        let entry = required_text(asked.entry.as_deref(), "entry")?;
        let session = required_text(asked.session.as_deref(), "session")?;
        Ok(UnboundReply {
            unbound: self.hub()?.unbind(entry, session),
        })
    }
}

/// The host's [`Starter`] for a task: the task's own thread opens the agent, so starting only takes the member's turn.
struct Lend;

impl Starter<RoleMember> for Lend {
    fn start(
        &self,
        _member: &coqui_acp_pool::Member<RoleMember>,
        _ask: &Ask<'_>,
    ) -> Result<Started, String> {
        Ok(Started::new("task"))
    }

    fn carry(
        &self,
        _session: &str,
        _from: &coqui_acp_pool::Member<RoleMember>,
        _to: &coqui_acp_pool::Member<RoleMember>,
        _report: Option<&coqui_acp_api::LimitHit>,
    ) -> Carry {
        Carry::Refused(
            "a delegated task starts again on the next member, it is not carried".to_owned(),
        )
    }

    fn resume(
        &self,
        _session: &str,
        _to: &coqui_acp_pool::Member<RoleMember>,
        _resume: &coqui_acp_pool::Resume,
    ) -> Result<(), String> {
        Err("a delegated task starts again on the next member, it is not carried".to_owned())
    }
}

/// What a connection may not use of a role: the reason a member is left out, `None` for one that stays.
pub(crate) type Barred<'a> = &'a dyn Fn(&RoleMember) -> Option<String>;

impl Control {
    /// The roles as delegation shows them to a connection: each with its members in order, the one that serves now, and the reason each
    /// of the others cannot (the members `barred` leave out, then what `roles/list` says). A host that manages no accounts has none.
    pub(crate) fn delegation_roles(&self, barred: Barred<'_>) -> Vec<crate::delegate::role::Offer> {
        use crate::delegate::role::{Offer, Seat};
        let Ok(config) = self.accounts().and_then(|accounts| accounts.config()) else {
            return Vec::new();
        };
        let endpoints = Endpoints::default();
        let mut offers = Vec::new();
        let listed: Vec<_> = config
            .roles
            .iter()
            .map(|(name, role)| {
                let mut usable = role.clone();
                usable.members.retain(|member| barred(member).is_none());
                (name, role, usable)
            })
            .collect();
        let wanted: Vec<_> = listed
            .iter()
            .filter(|(.., usable)| !usable.members.is_empty())
            .map(|(name, _, usable)| (name.as_str(), usable))
            .collect();
        let mut answers = self
            .resolved_each(&config, &wanted, (None, None), &endpoints)
            .unwrap_or_default()
            .into_iter();
        for &(name, role, ref usable) in &listed {
            let answer = if usable.members.is_empty() {
                None
            } else {
                answers.next()
            };
            let (serving, skipped, nothing_left) = match &answer {
                Some(Ok((chosen, _))) => {
                    (Some(chosen.member.clone()), chosen.skipped.clone(), None)
                }
                Some(Err(none)) => (None, none.reasons.clone(), Some(none.message("member"))),
                None => (
                    None,
                    Vec::new(),
                    Some("no member of the role may be used by this connection".to_owned()),
                ),
            };
            let members = role
                .members
                .iter()
                .map(|member| {
                    let why = barred(member).or_else(|| {
                        skipped
                            .iter()
                            .find(|skip| skip.member == member.id())
                            .map(|skip| skip.reason.text())
                    });
                    (Seat::of(member), why)
                })
                .collect();
            offers.push(Offer {
                name: name.clone(),
                title: role.title.clone(),
                retry_task: role.retry_task,
                serving,
                members,
                nothing_left,
            });
        }
        offers
    }

    /// The seat a task given to the agent `agent` by its name holds on the login it runs on, `account` when the task named one;
    /// `None` when the host keeps no seats or could not write one (logged).
    pub(crate) fn delegation_seat(
        &self,
        agent: &str,
        account: Option<&str>,
    ) -> Option<crate::run::seats::Ticket> {
        let config = self
            .accounts()
            .and_then(|accounts| accounts.config())
            .ok()?;
        let login = crate::run::seats::login_of(&config, agent, account)
            .unwrap_or_else(|| format!("agent:{agent}"));
        self.seats.as_ref()?.keep_over("task", login)
    }

    /// The roles with their members and nothing read of them: enough to say which of them a connection may name.
    pub(crate) fn delegation_seats(&self) -> Vec<crate::delegate::role::Offer> {
        use crate::delegate::role::{Offer, Seat};
        let Ok(config) = self.accounts().and_then(|accounts| accounts.config()) else {
            return Vec::new();
        };
        config
            .roles
            .iter()
            .map(|(name, role)| Offer {
                name: name.clone(),
                title: role.title.clone(),
                retry_task: role.retry_task,
                serving: None,
                members: role
                    .members
                    .iter()
                    .map(|member| (Seat::of(member), None))
                    .collect(),
                nothing_left: None,
            })
            .collect()
    }

    /// The member of the role `name` that takes a task now, the members `barred`, those in `tried` and those on an entry or account
    /// named in `left_out` left out, and its turn taken as a new session of the role would take it.
    ///
    /// # Errors
    ///
    /// The role is not there, or no member can serve, with each member's reason and when the soonest allowance refills.
    pub(crate) fn delegation_pick(
        &self,
        name: &str,
        barred: Barred<'_>,
        tried: &[String],
        left_out: &[String],
    ) -> Result<crate::delegate::role::Pick, crate::delegate::role::NoPick> {
        use crate::delegate::role::{NoPick, Pick, Seat};
        let accounts = self.accounts().map_err(|(_, why)| NoPick::Failed(why))?;
        let config = accounts.config().map_err(|(_, why)| NoPick::Failed(why))?;
        let role = config
            .roles
            .get(name)
            .ok_or_else(|| NoPick::Refused(format!("no role called {name}")))?;
        let mut usable = role.clone();
        usable
            .members
            .retain(|member| barred(member).is_none() && !tried.contains(&member.id()));
        let mut out = Vec::new();
        usable.members.retain(|member| {
            let left = left_out
                .iter()
                .any(|name| roles::runs_on(&config, member, name));
            if left {
                out.push(member.id().trim_end_matches('/').to_owned());
            }
            !left
        });
        // What a refusal adds, so that it says which members were never asked.
        let note = if out.is_empty() {
            String::new()
        } else {
            format!("; {}{}", roles::LEFT_OUT_NOTE, out.join(", "))
        };
        if usable.members.is_empty() {
            return Err(if !out.is_empty() {
                NoPick::NoRoom(format!(
                    "no member of role {name} is left to take the run{note}"
                ))
            } else if tried.is_empty() {
                NoPick::Refused("no member of the role may be used by this connection".to_owned())
            } else {
                NoPick::NoRoom("every member the connection may use has had the task".to_owned())
            });
        }
        let store = crate::accounts::Accounts::open(&config, accounts.home_dir())
            .map_err(|error| NoPick::Failed(error.to_string()))?;
        let endpoints = Endpoints::default();
        let pool = roles::pool_of(&config, name, &usable);
        let gather = Gather::new(&config, &store, &endpoints, &usable)
            .limited_by(self.spending_limits())
            .watched_by(self.watching());
        let board = || {
            Switchboard::new(&pool, &*MEMORY, &gather, &Lend)
                .usage(&gather)
                .holds(&gather)
        };
        // Usage is read a level at a time, best first, until a member read can serve: one that cannot be chosen is not read.
        gather.hold_unread();
        let mut levels = roles::levels(&pool).into_iter();
        let now = crate::usage_splice::unix_now();
        let ask = Ask::new(now).stick(role.stick);
        let pick = |chosen: &coqui_acp_pool::Chosen, ticket| {
            let member = &usable.members[chosen.index];
            Pick {
                role: name.to_owned(),
                seat: Seat::of(member),
                why: chosen.why.name().to_owned(),
                usage_known: chosen.usage_known,
                retry: role.retry_task,
                phrases: config.limit_phrases.clone(),
                ticket,
            }
        };
        let Some(book) = self.seats.clone() else {
            // No seats: the runs of this process are all a pick sees, as before they were shared.
            while board().resolve(&ask).is_err()
                && let Some(level) = levels.next()
            {
                gather.read_ahead(&pool, &level, &ask);
            }
            let assigned = board()
                .assign(&ask, coqui_acp_history::TurnRecord::new(now))
                .map_err(|none| none_left(&none.0, &note))?;
            return Ok(pick(&assigned.chosen, None));
        };
        let candidates: Vec<String> = usable
            .members
            .iter()
            .map(|member| {
                crate::run::seats::login_of(&config, &member.agent, member.account.as_deref())
                    .unwrap_or_else(|| format!("agent:{}", member.agent))
            })
            .collect();
        let ids: Vec<String> = usable.members.iter().map(|member| member.id()).collect();
        let run = format!("task-{}", crate::run::new_id());
        let mut decided = None;
        // Usage is read outside the write, which then only counts the seats and decides; members found at their cap there send
        // the pick back to read the next level.
        let taken = loop {
            let room = book.counts(&candidates).ok();
            let serves = match room.map(|room| room.with_member_ids(&ids)) {
                Some(room) => board().occupancy(&room).resolve(&ask).is_ok(),
                None => board().resolve(&ask).is_ok(),
            };
            let read = |level: Vec<usize>| {
                crate::run::readings::through(&book, || gather.read_ahead(&pool, &level, &ask));
            };
            if !serves && let Some(level) = levels.next() {
                read(level);
                continue;
            }
            let taken = book.take(&run, None, &candidates, |room| {
                let room = room.clone().with_member_ids(&ids);
                let chosen = board().occupancy(&room).resolve(&ask)?;
                let index = chosen.index;
                decided = Some(chosen);
                Ok(index)
            });
            if matches!(taken, Err(crate::run::seats::Refused::Choice(_)))
                && let Some(level) = levels.next()
            {
                read(level);
                continue;
            }
            break taken;
        };
        match taken {
            Ok(_) => {
                let chosen =
                    decided.ok_or_else(|| NoPick::Failed("the pick decided nothing".to_owned()))?;
                coqui_acp_pool::Keeper::keep(&*MEMORY, &mut |memory| {
                    memory.took(&pool.name, &chosen.member, now)
                });
                let ticket = crate::run::seats::Ticket::new(book, run);
                Ok(pick(&chosen, Some(std::sync::Arc::new(ticket))))
            }
            Err(crate::run::seats::Refused::Choice(none)) => Err(none_left(&none, &note)),
            Err(crate::run::seats::Refused::Failed(why)) => Err(NoPick::Failed(why)),
        }
    }
}

/// Why no member of a role has room, with usage told apart from the rest.
fn none_left(none: &NoneLeft, note: &str) -> crate::delegate::role::NoPick {
    use crate::delegate::role::NoPick;
    let why = no_room(none) + note;
    if none.reasons.iter().any(|each| each.reason.is_allowance()) {
        NoPick::UsedUp(why)
    } else {
        NoPick::NoRoom(why)
    }
}

/// A role with no member that can take a task, in words: each member and why, and when the soonest has room.
fn no_room(none: &NoneLeft) -> String {
    let reasons: Vec<String> = none
        .reasons
        .iter()
        .map(|skipped| {
            format!(
                "{}: {} ({})",
                skipped.member,
                crate::run::standing::kind_of(&skipped.reason),
                skipped.reason.text()
            )
        })
        .collect();
    let mut said = format!(
        "no member of role {} has room: {}",
        none.pool,
        reasons.join("; ")
    );
    let allowance = none
        .reasons
        .iter()
        .any(|skipped| skipped.reason.is_allowance());
    let full = none
        .reasons
        .iter()
        .any(|skipped| matches!(skipped.reason, Reason::AtCapacity { .. }));
    match (none.soonest, allowance) {
        (Some(at), _) => said.push_str(&format!(
            "; the soonest allowance refills at {}",
            crate::utc::rfc3339_unix(at)
        )),
        (None, true) => said.push_str("; nothing says when an allowance refills"),
        (None, false) => {}
    }
    if full {
        said.push_str("; a member at its cap has room as soon as one of its runs ends");
    }
    said
}
