//! A task asked for by role: the role names what the work is (`planner`, `reviewer`), and the host picks the member with usage left,
//! as a new session of the role is. The member's agent, account, model, effort and profile become the task's own choices, checked and
//! recorded like any a task names; a task that ends out of usage starts again on the next member when the role says so.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "the roles are listed from threads"
)]

use coqui_a2a::error::{A2aError, ErrorKind};
use coqui_a2a::model::AgentSkill;
use serde_json::{Map, Value, json};

use super::agent::DelegationAgent;
use super::{Engine, Host, Principal, Session};
use crate::config::RoleMember;

/// What a skill's id starts with when it names a role, and a request's `tenant` starts with to ask for one.
pub(crate) const SKILL_PREFIX: &str = "role:";

/// A member of a role, as a task is told it: the choices it runs as, and nothing that is a credential.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Seat {
    /// The role's name for the member.
    pub(crate) id: String,
    /// The entry that runs it.
    pub(crate) agent: String,
    pub(crate) account: Option<String>,
    pub(crate) model: Option<String>,
    pub(crate) effort: Option<String>,
    pub(crate) profile: Option<String>,
}

impl Seat {
    pub(crate) fn of(member: &RoleMember) -> Self {
        Self {
            id: member.id(),
            agent: member.agent.clone(),
            account: member.account.clone(),
            model: member.model.clone(),
            effort: member.effort.clone(),
            profile: member.profile.clone(),
        }
    }

    /// The seat as the task's metadata and `delegate_targets` say it.
    pub(crate) fn json(&self) -> Value {
        let mut seat = Map::new();
        seat.insert("member".to_owned(), json!(self.id));
        seat.insert("agent".to_owned(), json!(self.agent));
        for (key, value) in [
            ("account", &self.account),
            ("model", &self.model),
            ("effort", &self.effort),
            ("profile", &self.profile),
        ] {
            if let Some(value) = value {
                seat.insert(key.to_owned(), json!(value));
            }
        }
        Value::Object(seat)
    }
}

/// A role as `delegate_targets` shows it to a connection.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Offer {
    pub(crate) name: String,
    pub(crate) title: Option<String>,
    pub(crate) retry_task: bool,
    /// The member a task would run on now.
    pub(crate) serving: Option<String>,
    /// Every member in order with the reason it cannot serve now, when it cannot.
    pub(crate) members: Vec<(Seat, Option<String>)>,
    /// Why no member can serve, when none can.
    pub(crate) nothing_left: Option<String>,
}

/// The member a role gives a task.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Pick {
    pub(crate) role: String,
    pub(crate) seat: Seat,
    /// How it was chosen, as `roles/resolve` says (`start`, `in_turn`).
    pub(crate) why: String,
    /// Whether its usage was reported.
    pub(crate) usage_known: bool,
    /// Whether the task starts again on the next member when it ends out of usage.
    pub(crate) retry: bool,
    /// The words that name a limit when the person set them; the library's own when `None`.
    pub(crate) phrases: Option<Vec<String>>,
    /// The seat the task holds on the member's login from the pick to its end; given back when the last copy is dropped.
    pub(crate) ticket: Option<std::sync::Arc<crate::run::seats::Ticket>>,
}

/// What a task that a role gave its agent carries through its attempts.
#[derive(Clone, Debug)]
pub(crate) struct Run {
    pub(crate) role: String,
    pub(crate) seat: Seat,
    /// The members that have had the task, this one last, so no member has it twice.
    pub(crate) tried: Vec<String>,
    pub(crate) retry: bool,
    pub(crate) phrases: Option<Vec<String>>,
    pub(crate) attempt: u32,
    /// The seat of the current attempt.
    pub(crate) ticket: Option<std::sync::Arc<crate::run::seats::Ticket>>,
    /// Where the task came from, when the member that has it is not the one that began it.
    pub(crate) moved: Option<Moved>,
    /// Every member the task was moved from, oldest first.
    earlier: Vec<String>,
    /// The last session a member opened, and the seat that opened it. A member that fails before it opens one leaves this for the member after it.
    pub(crate) opened: Option<(Seat, String)>,
}

/// A task's move from one member to another.
#[derive(Clone, Debug)]
pub(crate) struct Moved {
    /// The member it left.
    pub(crate) from: String,
    /// Why the agent's session could not go along, so the next one started from the task; `None` when it did.
    pub(crate) lost: Option<String>,
    /// What a session that went along went without.
    pub(crate) without: Vec<String>,
}

impl Run {
    pub(crate) fn new(pick: Pick) -> Self {
        Self {
            role: pick.role,
            tried: vec![pick.seat.id.clone()],
            seat: pick.seat,
            retry: pick.retry,
            phrases: pick.phrases,
            attempt: 1,
            ticket: pick.ticket,
            moved: None,
            earlier: Vec::new(),
            opened: None,
        }
    }

    /// Records the move to another member.
    pub(crate) fn moved_on(&mut self, moved: Moved) {
        self.earlier.push(moved.from.clone());
        self.moved = Some(moved);
    }

    /// The task's `served` record: where it runs and which attempt it is.
    pub(crate) fn served(&self) -> Value {
        let mut served = self.seat.json();
        served["role"] = json!(self.role);
        served["attempt"] = json!(self.attempt);
        if let Some(moved) = &self.moved {
            // typed-boundary: free-form A2A task metadata is an open map
            served["from"] = json!(moved.from);
            served["earlier"] = Value::from(self.earlier.clone());
            let history = if moved.lost.is_some() {
                "started over".to_owned()
            } else if moved.without.is_empty() {
                "carried".to_owned()
            } else {
                format!("carried, without: {}", moved.without.join(", "))
            };
            // typed-boundary: free-form A2A task metadata is an open map
            served["history"] = json!(history);
            if let Some(why) = &moved.lost {
                // typed-boundary: free-form A2A task metadata is an open map
                served["historyLost"] = json!(why);
            }
        }
        served
    }
}

/// The session a later member is given, and the seat that opened it.
///
/// `opened_now` is the session the member that just ran opened. When it opened none, the last session a member did open is given, as that member.
pub(crate) fn conversation_for(
    just_ran: &Seat,
    opened_now: Option<&str>,
    last: Option<&(Seat, String)>,
) -> Option<(Seat, String)> {
    if let Some(session) = opened_now {
        return Some((just_ran.clone(), session.to_owned()));
    }
    last.cloned()
}

fn invalid(what: impl Into<String>) -> A2aError {
    A2aError::new(ErrorKind::InvalidParams, what)
}

/// The `ErrorInfo` metadata key a refused pick names its reason under, so a caller tells a role with no room from one it may not use.
pub(crate) const NO_PICK: &str = "noPick";

/// Why no member of a role takes a task.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum NoPick {
    /// The role is not one the caller may use, or none of its members is.
    Refused(String),
    /// Every member the caller may use is out of room, or has had the task.
    NoRoom(String),
    /// Out of room, with usage among the reasons.
    UsedUp(String),
    /// The choice could not be made (the accounts could not be read, the host is stopping).
    Failed(String),
}

impl NoPick {
    /// The reason, in words.
    pub(crate) fn why(&self) -> &str {
        match self {
            Self::Refused(why) | Self::NoRoom(why) | Self::UsedUp(why) | Self::Failed(why) => why,
        }
    }

    /// The name [`NO_PICK`] carries.
    pub(crate) const fn name(&self) -> &'static str {
        match self {
            Self::Refused(_) => "refused",
            Self::NoRoom(_) => "no_room",
            Self::UsedUp(_) => "used_up",
            Self::Failed(_) => "failed",
        }
    }

    /// The error a `SendMessage` answers with: invalid parameters for a refusal or no room, an internal error for a choice that
    /// failed, the reason's name in its metadata.
    pub(crate) fn error(&self) -> A2aError {
        let kind = match self {
            Self::Refused(_) | Self::NoRoom(_) | Self::UsedUp(_) => ErrorKind::InvalidParams,
            Self::Failed(_) => ErrorKind::Internal,
        };
        A2aError::new(kind, self.why()).with_metadata(NO_PICK, self.name())
    }
}

/// The names a run's session leaves out of its roles; none for any other session.
fn left_out(session: &Session) -> &[String] {
    session.run().map_or(&[], |rule| &rule.left_out)
}

/// The principal of `session`'s connection.
fn principal(session: &Session) -> Result<Principal, A2aError> {
    session
        .conn()
        .map(|conn| conn.principal().clone())
        .ok_or_else(|| A2aError::new(ErrorKind::Unauthenticated, "the session is not open yet"))
}

/// The roles `session` may name: a role is offered when every one of its members' agents is a source the session may name, or when
/// `[host.delegate] roles` lists it. A task from another machine names none. Which member serves now is not read: see [`listing`].
pub(super) fn allowed(engine: &Engine, session: &Session) -> Vec<Offer> {
    offered(engine, session, |host, who| host.role_seats(who))
}

/// [`allowed`] over the roles as `read` gives them.
fn offered(
    engine: &Engine,
    session: &Session,
    read: impl FnOnce(&dyn Host, &Principal) -> Vec<Offer>,
) -> Vec<Offer> {
    let (Some(host), Ok(who)) = (engine.host(), principal(session)) else {
        return Vec::new();
    };
    if session.is_remote() {
        return Vec::new();
    }
    let sources: Vec<String> = DelegationAgent::allowed(engine, session)
        .into_iter()
        .map(|source| source.name)
        .collect();
    read(&**host, &who)
        .into_iter()
        .filter(|offer| match &engine.config.roles {
            Some(listed) => listed.contains(&offer.name),
            None => {
                !offer.members.is_empty()
                    && offer
                        .members
                        .iter()
                        .all(|(seat, _)| sources.contains(&seat.agent))
            }
        })
        .collect()
}

/// The roles as the card lists them: one skill each, with id `role:NAME`.
pub(super) fn skills(engine: &Engine, session: &Session) -> Vec<AgentSkill> {
    allowed(engine, session)
        .into_iter()
        .map(|offer| AgentSkill {
            name: offer.title.clone().unwrap_or_else(|| offer.name.clone()),
            description: format!(
                "Whichever of {} agents of the role {} has usage left",
                offer.members.len(),
                offer.name
            ),
            id: format!("{SKILL_PREFIX}{}", offer.name),
            ..AgentSkill::default()
        })
        .collect()
}

/// The roles as `delegate_targets` answers them: each member with whether it serves now and why not, never a credential.
pub(super) fn listing(engine: &Engine, session: &Session) -> Value {
    Value::Array(
        offered(engine, session, |host, who| host.roles(who))
            .into_iter()
            .map(|offer| {
                let members: Vec<Value> = offer
                    .members
                    .iter()
                    .map(|(seat, why_not)| {
                        let mut member = seat.json();
                        member["serving"] = json!(offer.serving.as_deref() == Some(&seat.id));
                        if let Some(why) = why_not {
                            member["why_not"] = json!(why);
                        }
                        member
                    })
                    .collect();
                let mut role = json!({
                    "role": offer.name,
                    "title": offer.title.as_ref().unwrap_or(&offer.name),
                    "retry_task": offer.retry_task,
                    "serving": offer.serving,
                    "members": members,
                });
                if let Some(none) = &offer.nothing_left {
                    role["nothing_left"] = json!(none);
                }
                role
            })
            .collect(),
    )
}

/// The role a request asks for: `role:NAME` as its tenant, or `role` in its metadata, and never both with a source named.
///
/// # Errors
///
/// A tenant and a role that differ, or a role named beside a source.
pub(super) fn asked(tenant: Option<&str>, role: Option<&str>) -> Result<Option<String>, A2aError> {
    let tenant = tenant.filter(|tenant| !tenant.is_empty());
    let from_tenant = tenant.and_then(|tenant| tenant.strip_prefix(SKILL_PREFIX));
    match (tenant, from_tenant, role) {
        (_, Some(name), Some(role)) if name != role => Err(invalid(format!(
            "the request names the role {name:?} as its tenant and {role:?} as its role: name one"
        ))),
        (_, Some(name), _) => Ok(Some(name.to_owned())),
        (Some(source), None, Some(_)) => Err(invalid(format!(
            "a task names a source or a role, not both: {source:?} is a source"
        ))),
        (_, None, role) => Ok(role.map(str::to_owned)),
    }
}

/// Refuses what a role chooses for the task, by name.
///
/// # Errors
///
/// The first of model, effort, account and profile that the request also names.
pub(super) fn refuse_what_the_role_chooses(choice: &super::choice::Choice) -> Result<(), A2aError> {
    for (key, value) in [
        ("model", &choice.model),
        ("effort", &choice.effort),
        ("account", &choice.account),
        ("profile", &choice.profile),
    ] {
        if value.is_some() {
            return Err(invalid(format!(
                "a task for a role names no {key}: the role chooses it"
            )));
        }
    }
    Ok(())
}

/// Picks the member of `role` that takes the task, and says what the person may not name beside it.
///
/// # Errors
///
/// The role is not one the session may name, or no member can serve, with each member's reason.
pub(super) fn pick(
    engine: &Engine,
    session: &Session,
    role: &str,
    tried: &[String],
) -> Result<Pick, A2aError> {
    let offered = allowed(engine, session);
    if !offered.iter().any(|offer| offer.name == role) {
        let names: Vec<&str> = offered.iter().map(|offer| offer.name.as_str()).collect();
        return Err(NoPick::Refused(format!(
            "role {role:?} is not one this session may use{}",
            if names.is_empty() {
                String::new()
            } else {
                format!(" (it may use: {})", names.join(", "))
            }
        ))
        .error());
    }
    let (host, who) = (
        engine
            .host()
            .ok_or_else(|| NoPick::Failed("the host is stopping".to_owned()).error())?,
        principal(session)?,
    );
    host.pick_role(role, &who, tried, left_out(session))
        .map_err(|none| none.error())
}

/// The member of `role` with the id `member`, as the role has it now; one the role no longer has is known by its id alone.
pub(super) fn seat_of(engine: &Engine, session: &Session, role: &str, member: &str) -> Seat {
    allowed(engine, session)
        .into_iter()
        .filter(|offer| offer.name == role)
        .flat_map(|offer| offer.members)
        .map(|(seat, _)| seat)
        .find(|seat| seat.id == member)
        .unwrap_or_else(|| Seat {
            id: member.to_owned(),
            ..Seat::default()
        })
}

/// The members of `role` but `member`, by id: what a follow-up leaves out, so only the member that ran its session takes it.
pub(super) fn others(engine: &Engine, session: &Session, role: &str, member: &str) -> Vec<String> {
    allowed(engine, session)
        .into_iter()
        .filter(|offer| offer.name == role)
        .flat_map(|offer| offer.members)
        .map(|(seat, _)| seat.id)
        .filter(|id| id != member)
        .collect()
}

/// The same for a task that goes on: the next member after those that had it.
///
/// # Errors
///
/// Why no member is left.
pub(super) fn next(engine: &Engine, session: &Session, run: &Run) -> Result<Pick, String> {
    let (Some(host), Ok(who)) = (engine.host(), principal(session)) else {
        return Err("the delegating connection has ended".to_owned());
    };
    host.pick_role(&run.role, &who, &run.tried, left_out(session))
        .map_err(|none| none.why().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_role_is_asked_for_by_tenant_or_by_metadata_and_never_beside_a_source() {
        assert_eq!(
            asked(Some("role:planner"), None).expect("ok").as_deref(),
            Some("planner")
        );
        assert_eq!(
            asked(None, Some("planner")).expect("ok").as_deref(),
            Some("planner")
        );
        assert_eq!(
            asked(Some("role:planner"), Some("planner"))
                .expect("ok")
                .as_deref(),
            Some("planner")
        );
        assert_eq!(asked(Some("agent"), None).expect("a source"), None);
        assert_eq!(asked(None, None).expect("neither"), None);
        let both = asked(Some("agent"), Some("planner")).expect_err("a source and a role");
        assert!(both.message.contains("not both"), "{}", both.message);
        let two = asked(Some("role:a"), Some("b")).expect_err("two roles");
        assert!(two.message.contains("name one"), "{}", two.message);
    }

    #[test]
    fn what_a_role_chooses_is_refused_by_name() {
        for (key, choice) in [
            (
                "model",
                super::super::choice::Choice {
                    model: Some("m".to_owned()),
                    ..Default::default()
                },
            ),
            (
                "effort",
                super::super::choice::Choice {
                    effort: Some("e".to_owned()),
                    ..Default::default()
                },
            ),
            (
                "account",
                super::super::choice::Choice {
                    account: Some("a".to_owned()),
                    ..Default::default()
                },
            ),
            (
                "profile",
                super::super::choice::Choice {
                    profile: Some("p".to_owned()),
                    ..Default::default()
                },
            ),
        ] {
            let refused = refuse_what_the_role_chooses(&choice).expect_err(key);
            assert!(
                refused.message.contains(&format!("no {key}")),
                "{}",
                refused.message
            );
        }
        assert!(refuse_what_the_role_chooses(&super::super::choice::Choice::default()).is_ok());
    }

    #[test]
    fn a_run_says_where_the_task_runs_and_which_attempt_it_is() {
        let seat = Seat {
            id: "a//m//".to_owned(),
            agent: "a".to_owned(),
            model: Some("m".to_owned()),
            ..Seat::default()
        };
        let run = Run::new(Pick {
            role: "planner".to_owned(),
            seat,
            retry: true,
            ..Pick::default()
        });
        let served = run.served();
        assert_eq!(served["role"], "planner");
        assert_eq!(served["attempt"], 1);
        assert_eq!(served["model"], "m");
        assert!(served.get("account").is_none());
        assert_eq!(run.tried, ["a//m//"]);
    }

    #[test]
    fn a_member_that_opened_nothing_still_hands_on_the_last_conversation() {
        let opened = Seat {
            id: "a".to_owned(),
            agent: "claude".to_owned(),
            account: Some("work".to_owned()),
            ..Seat::default()
        };
        let failed = Seat {
            id: "b".to_owned(),
            agent: "codex".to_owned(),
            ..Seat::default()
        };
        let last = (opened.clone(), "sess-a".to_owned());
        assert_eq!(
            conversation_for(&failed, None, Some(&last)),
            Some(last.clone())
        );
        assert_eq!(
            conversation_for(&failed, Some("sess-b"), Some(&last))
                .expect("the session just opened")
                .1,
            "sess-b"
        );
        assert!(conversation_for(&failed, None, None).is_none());
    }
}
