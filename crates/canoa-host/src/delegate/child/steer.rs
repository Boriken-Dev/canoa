//! Words given to the agent's running turn (`coqui_acp::steer`): what waits for the agent is written to it, and the agent says
//! whether that turn took it, a later one did, or none, which makes it the host's again and so the next prompt.

use std::sync::Arc;
use std::time::{Duration, Instant};

use coqui_acp::steer::METHOD;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::handover::Arrival;
use super::{Heading, TextBlock, Work, lock};

/// How long after an agent refused words, as it does before it counts its turn as begun, they are written again.
const AGAIN: Duration = Duration::from_secs(1);

/// JSON-RPC's code for a request that is understood and cannot be answered as things stand, such as words for no running turn.
const INVALID_PARAMS: i64 = -32602;

/// Words written to the running turn whose fate the agent has not said.
pub(super) struct InFlight {
    /// The JSON-RPC id of the request that wrote them.
    request: u64,
    /// The id the agent answers for them by.
    id: String,
    arrival: Arc<Arrival>,
    /// What heads the reply of a later turn that takes them.
    heading: Heading,
}

#[derive(Serialize)]
struct Call<'a> {
    jsonrpc: &'static str,
    id: u64,
    method: &'static str,
    params: Params<'a>,
}

#[derive(Serialize)]
struct Params<'a> {
    #[serde(rename = "sessionId")]
    session: &'a str,
    id: &'a str,
    prompt: [TextBlock<'a>; 1],
}

/// The answer of a request that wrote words.
#[derive(Deserialize)]
struct Answer {
    id: u64,
    error: Option<Refusal>,
}

#[derive(Deserialize)]
struct Refusal {
    code: i64,
}

#[derive(Deserialize)]
struct Steered {
    id: String,
    outcome: Fate,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum Fate {
    Now,
    AfterTurn,
    NotTaken,
}

impl Work<'_> {
    /// Whether words were written to a turn and what came of them is still to be heard.
    pub(super) fn steering(&self) -> bool {
        self.steer.is_some() || self.later.is_some()
    }

    /// Writes what waits for the agent to its running turn, when the agent takes words there and has answered for the last.
    pub(super) fn steer_waiting(&mut self) {
        let may = self.steer_from.is_some_and(|from| Instant::now() >= from);
        if !self.steers || !may || self.steering() || self.child.cancelled() {
            return;
        }
        self.child.take_sent(self.session);
        let Some(heading) = lock(&self.child.inbox)
            .prompts
            .front()
            .map(|queued| queued.heading.clone())
        else {
            return;
        };
        let Some(session) = lock(&self.child.session).clone() else {
            return;
        };
        let (told, Some(arrival)) = self.child.carry() else {
            return;
        };
        self.next += 1;
        let request = self.next;
        let id = format!("steer-{request}");
        let call = Call {
            jsonrpc: "2.0",
            id: request,
            method: METHOD,
            params: Params {
                session: &session,
                id: &id,
                prompt: [TextBlock {
                    kind: "text",
                    text: &told.join("\n\n"),
                }],
            },
        };
        let sent = serde_json::to_vec(&call).is_ok_and(|call| self.link.send(&call).is_ok());
        self.steer = Some(InFlight {
            request,
            id,
            arrival,
            heading,
        });
        if !sent {
            self.take_back(None);
        }
    }

    /// Hears what came of the words. Each fate is for one write, so one for other words is not ours.
    pub(super) fn steered(&mut self, params: &Value) {
        let Ok(said) = Steered::deserialize(params) else {
            return;
        };
        let Some(words) = self.steer.take_if(|words| words.id == said.id) else {
            return;
        };
        self.heard = Instant::now();
        match said.outcome {
            Fate::Now => self.child.written(&words.arrival, true),
            Fate::AfterTurn => {
                self.child.written(&words.arrival, true);
                self.later = Some(words.heading);
            }
            Fate::NotTaken => {
                self.steer = Some(words);
                self.take_back(None);
            }
        }
    }

    /// Hears the answer of the request that wrote the words: an error says they were never written, and no fate follows it.
    pub(super) fn steer_answered(&mut self, message: &Value) {
        let Ok(answer) = Answer::deserialize(message) else {
            return;
        };
        let ours = self
            .steer
            .as_ref()
            .is_some_and(|words| words.request == answer.id);
        if let Some(refusal) = answer.error.filter(|_| ours) {
            let again = (refusal.code == INVALID_PARAMS).then(|| Instant::now() + AGAIN);
            self.take_back(again);
        }
    }

    /// Puts the words back in front of what waits: written again to this turn from `again`, or the agent's next prompt.
    pub(super) fn take_back(&mut self, again: Option<Instant>) {
        if let Some(words) = self.steer.take() {
            self.child.written(&words.arrival, false);
            self.steer_from = again;
        }
    }

    /// A later turn that took the words is owed as the reply to them, once nothing else is.
    pub(super) fn later_owed(&mut self, owed: &mut Option<Heading>, steered: &mut bool) {
        if owed.is_none()
            && let Some(heading) = self.later.take()
        {
            *owed = Some(heading);
            *steered = true;
        }
    }
}
