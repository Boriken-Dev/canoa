//! The control methods of the `asks` namespace: how the person reads the asks and answers them. They are answered to a key holding the
//! host's `services.setup` grant, and they are the only place that writes an answer, a state or a delivery.
//!
//! Every change names the revision it read; one that moved on is refused with the revision it is at. Each answer is the ask as it is
//! now, which is what a client shows, and what the person writes is kept as written.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "the clock is std's"
)]

use canoa::session_service::{ControlCall, ControlReply, Refusal as Why};
use coqui_db::records::Filter;

use crate::model::{
    Ask, AskView, Author, Changed, Code, Followup, PersonAnswer, PersonAsk, PersonDismiss,
    PersonLater, PersonList, PersonListReply, PersonRead, PersonReopen, PersonReply,
    PersonSendAgain, Pick, Sending, State, Wanted,
};
use crate::store::{Asks, Fail, Refusal};
use crate::text::says;
use crate::tools::{at_revision, mentions};

/// What a control call did, for the push.
#[derive(Debug)]
pub struct Handled {
    /// The reply.
    pub reply: ControlReply,
    /// The ask that moved, if one did.
    pub moved: Option<Changed>,
}

fn answered<R: coqui_acp_api::guatiao::ToValue>(reply: &R, moved: Option<Changed>) -> Handled {
    Handled {
        reply: ControlReply::ok_with(reply),
        moved,
    }
}

fn refused(refusal: &Refusal) -> Handled {
    let why = match refusal.code {
        Code::Invalid | Code::HiddenCharacter => Why::BadParams,
        Code::NotFound => Why::NotFound,
        _ => Why::Refused,
    };
    Handled {
        reply: ControlReply::refused(why, refusal.message.clone()),
        moved: None,
    }
}

fn failed(fail: Fail) -> Handled {
    match fail {
        Fail::Refused(refusal) => refused(&refusal),
        Fail::Db(why) => Handled {
            reply: ControlReply::refused(
                Why::Refused,
                format!("the asks could not be kept: {why}"),
            ),
            moved: None,
        },
    }
}

fn bad(reply: ControlReply) -> Handled {
    Handled { reply, moved: None }
}

/// Whether `method` only reads: every other one writes the person's word or acts on it.
#[must_use]
pub fn reads(method: &str) -> bool {
    matches!(method, "list" | "read")
}

/// Answers the control method `call` (without its namespace).
pub fn run(asks: &Asks, call: &ControlCall, now_ms: i64) -> Handled {
    match call.method.as_str() {
        "list" => call
            .params::<PersonList>()
            .map_or_else(bad, |params| list(asks, &params)),
        "read" => call
            .params::<PersonRead>()
            .map_or_else(bad, |params| read(asks, &params.id)),
        "answer" => call
            .params::<PersonAnswer>()
            .map_or_else(bad, |params| answer(asks, &params, now_ms)),
        "reply" => call
            .params::<PersonReply>()
            .map_or_else(bad, |params| reply(asks, &params, now_ms)),
        "later" => call
            .params::<PersonLater>()
            .map_or_else(bad, |params| later(asks, &params, now_ms)),
        "dismiss" => call
            .params::<PersonDismiss>()
            .map_or_else(bad, |params| dismiss(asks, &params, now_ms)),
        "send_again" => call
            .params::<PersonSendAgain>()
            .map_or_else(bad, |params| send_again(asks, &params, now_ms)),
        "reopen" => call
            .params::<PersonReopen>()
            .map_or_else(bad, |params| reopen(asks, &params, now_ms)),
        _ => Handled {
            reply: ControlReply::refused(Why::NotFound, "this service has no such method"),
            moved: None,
        },
    }
}

fn list(asks: &Asks, params: &PersonList) -> Handled {
    let wanted = params.state.unwrap_or(Wanted::All);
    let now_ms = crate::now_ms();
    let mut filter = Filter::in_list(
        "state",
        State::ALL
            .into_iter()
            .filter(|state| wanted.takes(*state))
            .map(State::word),
    );
    if let Some(workspace) = params.workspace.as_deref() {
        filter = filter.and(Filter::eq("workspace", workspace));
    }
    if let Some(session) = params.session.as_deref() {
        filter = filter.and(Filter::eq("session", session));
    }
    if params.due == Some(true) {
        // An ask put off to a later time is not due until then.
        filter = filter
            .and(Filter::eq("state", State::Open.word()))
            .and(Filter::is_null("later_until_ms").or(Filter::le("later_until_ms", now_ms)));
    }
    let terms: Vec<String> = params
        .words
        .as_deref()
        .unwrap_or_default()
        .split_whitespace()
        .map(str::to_lowercase)
        .collect();
    let mentioned = |ask: &Ask| mentions(ask, &terms);
    let keep: Option<&dyn Fn(&Ask) -> bool> = if terms.is_empty() {
        None
    } else {
        Some(&mentioned)
    };
    let shown = params.limit.map_or(usize::MAX, |limit| {
        usize::try_from(limit).unwrap_or(usize::MAX)
    });
    let listed = match asks.listed(&filter, keep, shown) {
        Ok(listed) => listed,
        Err(why) => return failed(Fail::Db(why)),
    };
    answered(
        &PersonListReply {
            asks: listed
                .asks
                .iter()
                .map(|ask| {
                    // A thread is read when its ask is opened.
                    let mut view = AskView::from(ask);
                    view.thread = Vec::new();
                    view
                })
                .collect(),
            total: listed.total,
            counts: listed.counts,
        },
        None,
    )
}

fn read(asks: &Asks, id: &str) -> Handled {
    match asks.get(id) {
        Ok(Some(ask)) => answered(
            &PersonAsk {
                ask: AskView::from(&ask),
            },
            None,
        ),
        Ok(None) => refused(&Refusal::new(
            Code::NotFound,
            format!("there is no ask {id}"),
        )),
        Err(why) => failed(Fail::Db(why)),
    }
}

/// Changes the ask `id` the person read at `revision`: `apply` makes the new one, and the revision, the time and the push follow.
fn person_change(
    asks: &Asks,
    id: &str,
    revision: u64,
    now_ms: i64,
    mut apply: impl FnMut(&mut Ask, i64) -> Result<(), Refusal>,
) -> Handled {
    let made = asks.change(id, |ask| {
        at_revision(ask, revision)?;
        let mut next = ask.clone();
        next.revision += 1;
        next.updated_ms = now_ms;
        apply(&mut next, now_ms)?;
        if next.person_rev > ask.person_rev {
            // A new word of the person's is one to send, whatever became of the one before it.
            next.person_ms = now_ms;
            next.held = None;
            next.held_until_ms = None;
            if next.sending == Sending::NotConfirmed {
                next.sending = Sending::Idle;
            }
        }
        Ok(next)
    });
    match made {
        Ok(ask) => answered(
            &PersonAsk {
                ask: AskView::from(&ask),
            },
            Some(Changed {
                id: ask.id(),
                revision: ask.revision,
                state: ask.state,
                by: Author::Person,
            }),
        ),
        Err(fail) => failed(fail),
    }
}

fn settled(ask: &Ask, what: &str) -> Refusal {
    Refusal::new(
        Code::Settled,
        format!(
            "the ask {} is {:?} and cannot be {what}: reopen it first, or write a follow-up",
            ask.id(),
            ask.state
        ),
    )
    .showing(ask)
}

fn answer(asks: &Asks, params: &PersonAnswer, now_ms: i64) -> Handled {
    let picked = params.choices.clone().unwrap_or_default();
    let text = params.text.clone().filter(|text| says(text));
    if picked.is_empty() && text.is_none() {
        return refused(&Refusal::new(
            Code::Invalid,
            "pick a choice or write an answer",
        ));
    }
    person_change(asks, &params.id, params.revision, now_ms, |ask, now| {
        if !matches!(ask.state, State::Open | State::Answered) {
            return Err(settled(ask, "answered"));
        }
        let mut chosen: Vec<String> = Vec::new();
        for id in &picked {
            if !ask.choices.iter().any(|choice| &choice.id == id) {
                return Err(Refusal::new(
                    Code::Invalid,
                    format!("the ask {} offers no choice {id}", ask.id()),
                ));
            }
            if !chosen.contains(id) {
                chosen.push(id.clone());
            }
        }
        if !ask.multiple && chosen.len() > 1 {
            return Err(Refusal::new(
                Code::Invalid,
                "this ask takes one choice, not several",
            ));
        }
        ask.answer = Some(Pick {
            at_ms: now,
            choices: chosen,
            text: text.clone(),
        });
        ask.state = State::Answered;
        ask.later_until_ms = None;
        ask.person_rev = ask.revision;
        Ok(())
    })
}

fn reply(asks: &Asks, params: &PersonReply, now_ms: i64) -> Handled {
    if !says(&params.text) {
        return refused(&Refusal::new(Code::Invalid, "write what to ask the agent"));
    }
    person_change(asks, &params.id, params.revision, now_ms, |ask, now| {
        if !matches!(ask.state, State::Open | State::Answered | State::Delivered) {
            return Err(settled(ask, "followed up"));
        }
        ask.thread.push(Followup {
            at_ms: now,
            by: Author::Person,
            text: params.text.clone(),
        });
        if ask.state == State::Delivered {
            // A question for the agent about something it was answered: the ask is open again until the agent has said its part.
            ask.state = State::Open;
        }
        ask.person_rev = ask.revision;
        Ok(())
    })
}

fn later(asks: &Asks, params: &PersonLater, now_ms: i64) -> Handled {
    person_change(asks, &params.id, params.revision, now_ms, |ask, _| {
        if ask.state != State::Open {
            return Err(settled(ask, "put off"));
        }
        ask.later_until_ms = params.until_ms;
        Ok(())
    })
}

fn dismiss(asks: &Asks, params: &PersonDismiss, now_ms: i64) -> Handled {
    person_change(asks, &params.id, params.revision, now_ms, |ask, now| {
        if !matches!(ask.state, State::Open | State::Answered) {
            return Err(settled(ask, "dismissed"));
        }
        if let Some(text) = params.text.as_ref().filter(|text| says(text)) {
            ask.thread.push(Followup {
                at_ms: now,
                by: Author::Person,
                text: text.clone(),
            });
        }
        ask.state = State::Dismissed;
        ask.later_until_ms = None;
        ask.person_rev = ask.revision;
        Ok(())
    })
}

fn send_again(asks: &Asks, params: &PersonSendAgain, now_ms: i64) -> Handled {
    person_change(asks, &params.id, params.revision, now_ms, |ask, _| {
        if ask.sending != Sending::NotConfirmed {
            return Err(Refusal::new(
                Code::Settled,
                format!("the ask {} has nothing that was not confirmed", ask.id()),
            )
            .showing(ask));
        }
        ask.sending = Sending::Idle;
        ask.held = None;
        ask.held_until_ms = None;
        ask.person_ms = 0;
        Ok(())
    })
}

fn reopen(asks: &Asks, params: &PersonReopen, now_ms: i64) -> Handled {
    person_change(asks, &params.id, params.revision, now_ms, |ask, _| {
        if !matches!(
            ask.state,
            State::Answered | State::Dismissed | State::Withdrawn
        ) {
            return Err(Refusal::new(
                Code::Settled,
                format!(
                    "the ask {} is {:?}: only an answered, dismissed or withdrawn ask is reopened",
                    ask.id(),
                    ask.state
                ),
            )
            .showing(ask));
        }
        // What the person said and the agent was not yet told is taken back with it: the agent is not given a word that no longer stands.
        ask.told_rev = ask.person_rev;
        ask.answer = None;
        ask.reason = None;
        ask.later_until_ms = None;
        ask.state = State::Open;
        Ok(())
    })
}
