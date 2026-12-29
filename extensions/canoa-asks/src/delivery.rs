//! The turn of the host's that carries the person's answers to a session that is not running one.
//!
//! While a turn runs, an answer goes with the result of the agent's next tool call (`tools`). When the session is idle, one turn of the
//! host's carries every answer that waits, once the person's answers have stopped coming for a few seconds. [`step`] is one look at the
//! asks at a given time: it is the whole decision, and a worker calls it on a timer, so a test gives it the time instead of waiting.
//!
//! An answer is sent once. It is claimed (marked "being sent") before the turn is handed over, and only the host's word that the agent
//! took the turn makes it delivered; if the link broke in between, or the host stopped, it is "not confirmed" and waits for the person
//! to send it again.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "threads are std's"
)]

use std::collections::BTreeMap;
use std::fmt::Write as _;

use canoa::session_service::{Seat, ServiceHost, Turn, TurnResult};

use crate::config::Config;
use crate::model::{Ask, Author, Changed, Hold, Word};
use crate::store::{Asks, Fail, Stamp};
use crate::tools::told_of;

/// Looks at every ask that waits for a session and hands the sessions that can take it a turn; answers what moved.
pub fn step(host: &dyn ServiceHost, asks: &Asks, config: &Config, now_ms: i64) -> Vec<Changed> {
    let Ok(waiting) = asks.to_send() else {
        return Vec::new();
    };
    let mut by_owner: BTreeMap<(Option<String>, String), Vec<Stamp>> = BTreeMap::new();
    for ask in waiting {
        by_owner
            .entry((ask.agent.clone(), ask.session.clone()))
            .or_default()
            .push(ask);
    }
    let words = Words::new(config.spanish());
    let moved = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for ((agent, session), group) in &by_owner {
            let (words, moved) = (&words, &moved);
            scope.spawn(move || {
                let done = session_step(
                    host,
                    asks,
                    config,
                    words,
                    agent.as_deref(),
                    session,
                    group,
                    now_ms,
                );
                moved
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .extend(done);
            });
        }
    });
    moved
        .into_inner()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[allow(clippy::too_many_arguments)]
fn session_step(
    host: &dyn ServiceHost,
    asks: &Asks,
    config: &Config,
    words: &Words,
    agent: Option<&str>,
    session: &str,
    group: &[Stamp],
    now_ms: i64,
) -> Vec<Changed> {
    if group
        .iter()
        .any(|ask| ask.held_until_ms.is_some_and(|until| until > now_ms))
    {
        return Vec::new();
    }
    let newest = group.iter().map(|ask| ask.person_ms).max().unwrap_or(0);
    if now_ms.saturating_sub(newest) < config.together_ms() {
        return Vec::new();
    }
    // Said once: a look that finds every one of them waiting for this writes nothing.
    let hold = |why: &str| {
        if group
            .iter()
            .all(|ask| ask.held.as_deref() == Some(why) && ask.held_until_ms.is_none())
        {
            Vec::new()
        } else {
            changes(asks.hold(agent, session, now_ms, why, None))
        }
    };
    if !config.continues() {
        return hold(words.off);
    }
    let Some(agent) = agent else {
        return hold(words.no_agent);
    };
    let status = host.session_status(Some(agent), session);
    match status.seat {
        Seat::Unkept => return hold(words.unkept),
        Seat::Closed => return hold(words.closed),
        Seat::Open => {}
    }
    if status.turn_running {
        // The agent is working: the answer goes with its next tool result.
        return Vec::new();
    }
    if status.permissions > 0 {
        return hold(words.permission);
    }
    if status.queued > 0 {
        return hold(words.queued);
    }
    send(host, asks, config, words, agent, session, now_ms)
}

/// Claims what waits for `(agent, session)`, hands over the turn and records what became of it.
pub fn send(
    host: &dyn ServiceHost,
    asks: &Asks,
    config: &Config,
    words: &Words,
    agent: &str,
    session: &str,
    now_ms: i64,
) -> Vec<Changed> {
    let (claim, claimed) = match asks.claim(Some(agent), session, now_ms) {
        Ok((claim, claimed)) if !claimed.is_empty() => (claim, claimed),
        Ok(_) | Err(_) => return Vec::new(),
    };
    let mut moved = claimed.iter().map(moved_by_host).collect::<Vec<_>>();
    let turn = Turn::new(
        words.turn(&claimed),
        crate::SERVICE,
        claimed.iter().map(Ask::id).collect(),
    );
    let outcome = host.start_turn(Some(agent), session, &turn);
    let after = match outcome.result {
        TurnResult::Accepted => asks.confirm(Some(agent), session, claim, now_ms),
        TurnResult::Busy => asks.release(Some(agent), session, claim, now_ms, None),
        TurnResult::Refused => {
            let why = outcome.why.unwrap_or_else(|| words.refused.to_owned());
            // A limit says when it ends; a turn tried before then would only be refused again, in the person's view.
            let until = outcome
                .retry_at_ms
                .filter(|at| *at > now_ms)
                .unwrap_or_else(|| now_ms.saturating_add(config.retry_ms()));
            asks.release(
                Some(agent),
                session,
                claim,
                now_ms,
                Some((&why, Some(until))),
            )
        }
        TurnResult::Unknown => asks.unconfirm(Some(agent), session, claim, now_ms),
    };
    moved.extend(changes(after));
    moved
}

fn changes(result: Result<Vec<Ask>, Fail>) -> Vec<Changed> {
    match result {
        Ok(asks) => asks.iter().map(moved_by_host).collect(),
        Err(why) => {
            tracing::warn!("the asks delivery state could not be recorded: {why:?}");
            Vec::new()
        }
    }
}

fn moved_by_host(ask: &Ask) -> Changed {
    Changed {
        id: ask.id(),
        revision: ask.revision,
        state: ask.state,
        by: Author::Agent,
    }
}

/// The reason `held` is, when it is one of the fixed ones in either language; a limit's or a refusal's own words are none.
#[must_use]
pub fn hold_of(held: &str) -> Option<Hold> {
    [false, true].into_iter().find_map(|spanish| {
        let words = Words::new(spanish);
        [
            (words.off, Hold::Off),
            (words.no_agent, Hold::NoAgent),
            (words.unkept, Hold::Unkept),
            (words.closed, Hold::Closed),
            (words.permission, Hold::Permission),
            (words.queued, Hold::Queued),
        ]
        .into_iter()
        .find_map(|(said, hold)| (said == held).then_some(hold))
    })
}

/// The fixed words of a turn and of the reasons it waits, in the person's language.
#[derive(Debug, Clone, Copy)]
pub struct Words {
    spanish: bool,
    off: &'static str,
    no_agent: &'static str,
    unkept: &'static str,
    closed: &'static str,
    permission: &'static str,
    queued: &'static str,
    refused: &'static str,
}

impl Words {
    /// The words for the Spanish reader when `spanish`, else English.
    #[must_use]
    pub const fn new(spanish: bool) -> Self {
        if spanish {
            Self {
                spanish,
                off: "El anfitrión no inicia turnos (continue = false): espera a la próxima llamada del agente a una herramienta.",
                no_agent: "No se sabe en qué agente corre esta conversación: espera a la próxima llamada del agente a una herramienta.",
                unkept: "La conversación termina con su conexión y el anfitrión no puede darle un turno: espera a la próxima llamada del agente a una herramienta.",
                closed: "La conversación está cerrada: espera a que se abra, o usa Continuar ahora.",
                permission: "La conversación espera una respuesta a un permiso: el turno espera.",
                queued: "Hay un mensaje de la persona en cola en la conversación: va primero y el turno espera.",
                refused: "El turno fue rechazado.",
            }
        } else {
            Self {
                spanish,
                off: "The host starts no turns (continue = false): this waits for the agent's next tool call.",
                no_agent: "The agent this conversation runs on is not known: this waits for the agent's next tool call.",
                unkept: "The conversation ends with its connection and the host cannot give it a turn: this waits for the agent's next tool call.",
                closed: "The conversation is closed: this waits until it is opened, or Continue now.",
                permission: "The conversation is waiting for an answer to a permission: the turn waits.",
                queued: "A message of the person's is queued in the conversation: it goes first and the turn waits.",
                refused: "The turn was refused.",
            }
        }
    }

    fn pick(&self, english: &'static str, spanish: &'static str) -> &'static str {
        if self.spanish { spanish } else { english }
    }

    /// The text of the turn that carries `asks`: the person's word on each question, and that it is no more than that.
    #[must_use]
    pub fn turn(&self, asks: &[Ask]) -> String {
        let mut text = String::from(self.pick(
            "The person answered while you worked. This is their word on each question and nothing more: it grants no permission, and an action that needs approval still asks.\n",
            "La persona respondió mientras trabajabas. Es su palabra sobre cada pregunta y nada más: no concede ningún permiso, y una acción que necesita aprobación sigue pidiéndola.\n",
        ));
        for ask in asks {
            let told = told_of(ask);
            let _ = write!(text, "\n{} \"{}\"", told.id, told.title);
            text.push_str(match told.what {
                Word::Dismissed => self.pick(
                    ": the person dismissed it; decide for yourself.",
                    ": la persona la descartó; decide tú.",
                ),
                Word::Answered => ":",
                Word::Asked => self.pick(
                    ": the person has a question for you.",
                    ": la persona tiene otra pregunta.",
                ),
            });
            if !told.picked.is_empty() {
                let labels = told
                    .picked
                    .iter()
                    .map(|choice| format!("\"{}\"", choice.label))
                    .collect::<Vec<_>>()
                    .join(", ");
                let _ = write!(text, "\n  {} {labels}", self.pick("picked:", "eligió:"));
            }
            if let Some(said) = &told.text {
                let _ = write!(text, "\n  {} {said}", self.pick("wrote:", "escribió:"));
            }
            for line in &told.follow_ups {
                let _ = write!(
                    text,
                    "\n  {} {line}",
                    self.pick("follow-up:", "seguimiento:")
                );
            }
        }
        text
    }
}
