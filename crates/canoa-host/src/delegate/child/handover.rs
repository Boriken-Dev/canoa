//! Words on their way to a run's agent: in a tool's result (the answer of an `ask`, or what waited beside a `report` or an
//! `attach`), or written to its running turn, which the agent answers for itself. In a result, the agent has them once the
//! result is written and, for an `ask` whose call its program reports, once that call ends well. A call that fails, a result
//! nobody reads or a turn that ends first hands them over as a prompt instead.

use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::Duration;

use coqui_a2a::model::TaskState;
use coqui_a2a::tasks::TaskStore;
use serde_json::Value;

use super::{AskedKind, Child, Queued, lock};

/// The most tool calls of the agent's followed as ones that may be an `ask`.
const MAX_CALLS: usize = 32;

/// Where words given to the agent have got to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fate {
    /// In a result the agent has not been seen to take.
    OnItsWay,
    /// The agent has them.
    Had,
    /// It went on without them: they are a prompt.
    WentOn,
}

/// What whoever gave words watches until the agent has them.
#[derive(Debug)]
pub(crate) struct Arrival {
    fate: Mutex<Fate>,
    settled: Condvar,
}

impl Arrival {
    pub(crate) fn new() -> Arc<Self> {
        Arc::new(Self {
            fate: Mutex::new(Fate::OnItsWay),
            settled: Condvar::new(),
        })
    }

    /// Says where the words ended up; the first that says it decides.
    pub(crate) fn settle(&self, fate: Fate) {
        let mut held = lock(&self.fate);
        if *held == Fate::OnItsWay {
            *held = fate;
            self.settled.notify_all();
        }
    }

    /// Where the words are, once that is known or `limit` passed.
    pub(crate) fn wait(&self, limit: Duration) -> Fate {
        let held = lock(&self.fate);
        *self
            .settled
            .wait_timeout_while(held, limit, |fate| *fate == Fate::OnItsWay)
            .unwrap_or_else(PoisonError::into_inner)
            .0
    }
}

impl PartialEq for Arrival {
    fn eq(&self, other: &Self) -> bool {
        core::ptr::eq(self, other)
    }
}

impl Eq for Arrival {}

/// A tool call of the agent's program whose input reads as an `ask`.
struct ToolUse {
    id: String,
    /// The input's `question`, as a call of `ask` gives it.
    question: Option<String>,
    /// The input's `command`, as a shell tool gives it, when it runs `task ask`.
    command: Option<String>,
}

impl ToolUse {
    fn of(id: &str, input: &Value) -> Option<Self> {
        // A tool call's input is the agent's program's own: the question is looked for where programs put it.
        let question = ["/question", "/arguments/question", "/input/question"]
            .iter()
            .find_map(|at| input.pointer(at)?.as_str())
            .map(str::to_owned);
        let command = match input.get("command") {
            Some(Value::String(line)) => Some(line.clone()),
            Some(Value::Array(words)) => Some(
                words
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(" "),
            ),
            _ => None,
        }
        .filter(|line| line.contains("task ask"));
        (question.is_some() || command.is_some()).then(|| Self {
            id: id.to_owned(),
            question,
            command,
        })
    }

    fn asks(&self, text: &str) -> bool {
        self.question.as_deref() == Some(text)
            || self
                .command
                .as_deref()
                .is_some_and(|line| line.contains(text))
    }
}

/// One result of a tool of the task's, followed until it is known where its words ended up.
struct Handover {
    /// The `ask` it is, by its question's id and words; none for what a `report` or an `attach` carries.
    ask: Option<(String, String)>,
    /// The tool call of the agent's program that is that `ask`, once the program said so.
    call: Option<String>,
    /// That call ended, or the turn did.
    over: bool,
    /// The prompts that give the words if the result does not arrive; none while a question waits.
    words: Vec<Queued>,
    arrival: Arc<Arrival>,
}

impl Handover {
    fn is(&self, id: &str) -> bool {
        self.ask.as_ref().is_some_and(|(known, _)| known == id)
    }
}

#[derive(Default)]
pub(super) struct Handovers {
    calls: Vec<ToolUse>,
    pending: Vec<Handover>,
}

impl Handovers {
    fn claimed(&self, call: &str) -> bool {
        self.pending
            .iter()
            .any(|one| one.call.as_deref() == Some(call))
    }

    fn take(&mut self, at: impl Fn(&Handover) -> bool) -> Option<Handover> {
        let at = self.pending.iter().position(at)?;
        Some(self.pending.remove(at))
    }
}

impl Child {
    /// Follows the `ask` `id` of the words `question`, to learn whether the agent has its answer.
    pub(crate) fn asking(&self, id: &str, question: &str, arrival: Arc<Arrival>) {
        let mut handovers = lock(&self.handovers);
        let call = handovers
            .calls
            .iter()
            .rev()
            .find(|call| call.asks(question) && !handovers.claimed(&call.id))
            .map(|call| call.id.clone());
        handovers.pending.push(Handover {
            ask: Some((id.to_owned(), question.to_owned())),
            call,
            over: false,
            words: Vec::new(),
            arrival,
        });
    }

    /// Whether the agent is done with the call of the `ask` `id`, so nothing waits for its answer.
    pub(crate) fn ask_over(&self, id: &str) -> bool {
        lock(&self.handovers)
            .pending
            .iter()
            .any(|one| one.is(id) && one.over)
    }

    /// The `ask` `id` ended with no answer: there is nothing to follow.
    pub(crate) fn asked_nothing(&self, id: &str) {
        let mut handovers = lock(&self.handovers);
        if let Some(gone) = handovers.take(|one| one.is(id) && one.words.is_empty())
            && let Some(call) = gone.call
        {
            handovers.calls.retain(|known| known.id != call);
        }
    }

    /// An answer was taken for the `ask` `id`: `words` give it as a prompt, should its result not arrive.
    pub(super) fn answer_given(&self, id: &str, words: Queued, arrival: &Arc<Arrival>) {
        let mut handovers = lock(&self.handovers);
        let mut one = handovers
            .take(|one| one.is(id))
            .unwrap_or_else(|| Handover {
                ask: Some((id.to_owned(), String::new())),
                call: None,
                over: false,
                words: Vec::new(),
                arrival: Arc::clone(arrival),
            });
        one.words.push(words);
        if one.over {
            self.hand_back(one);
        } else {
            handovers.pending.push(one);
        }
    }

    /// What the agent's program said of its tool call `id`: its input, and once it ended whether it `failed`.
    pub(super) fn call_seen(&self, id: &str, input: Option<&Value>, failed: Option<bool>) {
        let mut handovers = lock(&self.handovers);
        let Some(failed) = failed else {
            if handovers.calls.iter().any(|call| call.id == id) || handovers.claimed(id) {
                return;
            }
            let Some(call) = input.and_then(|input| ToolUse::of(id, input)) else {
                return;
            };
            if let Some(one) = handovers.pending.iter_mut().find(|one| {
                one.call.is_none()
                    && !one.over
                    && one.ask.as_ref().is_some_and(|(_, text)| call.asks(text))
            }) {
                one.call = Some(id.to_owned());
            }
            if handovers.calls.len() >= MAX_CALLS {
                handovers.calls.remove(0);
            }
            handovers.calls.push(call);
            return;
        };
        handovers.calls.retain(|call| call.id != id);
        let Some(at) = handovers
            .pending
            .iter()
            .position(|one| one.call.as_deref() == Some(id))
        else {
            return;
        };
        handovers.pending[at].over = true;
        // With no answer yet, the `ask` sees its call is over and gives up.
        if handovers.pending[at].words.is_empty() {
            return;
        }
        let one = handovers.pending.remove(at);
        if failed {
            self.hand_back(one);
        } else {
            one.arrival.settle(Fate::Had);
        }
    }

    /// Whether the result that carries `arrival`'s words was read by the agent's client.
    pub(crate) fn written(&self, arrival: &Arc<Arrival>, read: bool) {
        let mut handovers = lock(&self.handovers);
        let ours = |one: &Handover| Arc::ptr_eq(&one.arrival, arrival);
        let Some(at) = handovers.pending.iter().position(ours) else {
            return;
        };
        let one = &handovers.pending[at];
        // A call the program reports says itself whether the agent took the result.
        if read && one.ask.is_some() && one.call.is_some() {
            return;
        }
        let one = handovers.pending.remove(at);
        if read {
            one.arrival.settle(Fate::Had);
        } else {
            self.hand_back(one);
        }
    }

    /// Takes every message that waits, for a tool's answer or the running turn, with what follows it there; none is a prompt
    /// afterwards unless it does not arrive.
    pub(crate) fn carry(&self) -> (Vec<String>, Option<Arc<Arrival>>) {
        let mut handovers = lock(&self.handovers);
        let words: Vec<Queued> = lock(&self.inbox).prompts.drain(..).collect();
        if words.is_empty() {
            return (Vec::new(), None);
        }
        let told: Vec<String> = words.iter().map(|queued| queued.prompt.clone()).collect();
        lock(&self.given).extend(told.iter().cloned());
        let arrival = Arrival::new();
        handovers.pending.push(Handover {
            ask: None,
            call: None,
            over: false,
            words,
            arrival: Arc::clone(&arrival),
        });
        (told, Some(arrival))
    }

    /// The agent's turn is over and nothing of its runs: a question still waiting is one it went on without, and words in
    /// results it was not seen to take are its next prompt.
    pub(super) fn turn_over(&self, store: &TaskStore) {
        {
            let mut question = lock(&self.question);
            if question
                .as_ref()
                .is_some_and(|asked| matches!(asked.kind, AskedKind::Ask { .. }))
                && let Some(asked) = question.take()
            {
                self.went_on_without(asked);
                let _ = store.update_status(&self.task, TaskState::Working, None);
                self.freed.notify_all();
            }
        }
        let mut handovers = lock(&self.handovers);
        handovers.calls.clear();
        for mut one in core::mem::take(&mut handovers.pending) {
            if one.words.is_empty() {
                one.over = true;
                handovers.pending.push(one);
            } else {
                self.hand_back(one);
            }
        }
    }

    /// Queues the words of a result that did not arrive: an answer behind what waits, what a result carried ahead of it, as it
    /// stood before. Called with `handovers` locked, so a turn that ends meanwhile finds them in one place or the other.
    fn hand_back(&self, one: Handover) {
        one.arrival.settle(Fate::WentOn);
        let mut inbox = lock(&self.inbox);
        if inbox.closed {
            tracing::warn!(
                task = self.task,
                "words taken as the task's work ended did not reach its agent"
            );
            return;
        }
        if one.ask.is_some() {
            inbox.prompts.extend(one.words);
        } else {
            lock(&self.given).retain(|given| one.words.iter().all(|word| word.prompt != *given));
            for word in one.words.into_iter().rev() {
                inbox.prompts.push_front(word);
            }
        }
    }
}
