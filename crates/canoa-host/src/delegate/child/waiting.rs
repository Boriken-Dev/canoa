//! A task does not end while its agent's program has background work open or a turn of its own to take: the driver waits,
//! keeps each turn the program begins as the task's next, and sends what a run's holder says meanwhile. Work that says
//! nothing for `background_ask_seconds` has the agent asked once whether it still waits, so work that never ends, such as
//! a server, does not hold the task for ever.

use std::sync::Arc;
use std::time::{Duration, Instant};

use coqui_acp_api::LimitHit;
use serde_json::Value;

use super::{
    Outcome, POLL, Said, Turn, Work, keep_progress, limit_meta, lock, named_limit, policy_of,
};
use crate::background::{Open, Seen, Watch};
use crate::local::LinkError;
use crate::run::runner::Heading;

/// How long after the last of the work ended its agent's program has to begin the turn that follows it.
const SETTLE: Duration = Duration::from_secs(5);
/// How long nothing comes before a turn the program ended is taken to have been heard whole.
const QUIET: Duration = Duration::from_millis(500);
/// The longest that is waited for such quiet, where something never stops talking.
const DRAIN: Duration = Duration::from_secs(3);
/// The longest the program is given to begin the turn of a message it answered with one of its own, unless the work it
/// waits for is asked about sooner.
const UNTAKEN: Duration = Duration::from_secs(30);
/// The word an agent begins its answer with to say it still waits.
const WAITING: &str = "waiting";
/// The most characters of the finished work's names a reply's heading keeps.
const NAMES_CHARS: usize = 80;

/// How the work goes by: its description and the program's kind and id of it.
pub(super) fn named(work: &Open) -> String {
    let kind = match work.kind.as_str() {
        "local_bash" => "command",
        "local_agent" => "agent",
        "" => "task",
        other => other,
    };
    match work.description.trim() {
        "" => format!("{kind} {}", work.id),
        said => format!("{said} ({kind} {})", work.id),
    }
}

/// The status of a task that waits for `open`.
pub(super) fn waits_line(open: &[Open]) -> String {
    let each: Vec<String> = open.iter().map(named).collect();
    format!("waiting for its background work: {}", each.join(", "))
}

/// What the host asks an agent whose open work has said nothing for `quiet`.
fn still_waiting(open: &[Open], quiet: Duration) -> String {
    let each: Vec<String> = open
        .iter()
        .map(|work| format!("- {}", named(work)))
        .collect();
    let seconds = quiet.as_secs();
    let time = if seconds >= 120 {
        format!("{} minutes", seconds / 60)
    } else {
        format!("{seconds} seconds")
    };
    format!(
        "This run waits for the background work you left open, and nothing has been heard of it for {time}:\n{}\nIs your task done, or what do you still wait for? If you still wait, begin your answer with WAITING and say what for: the run goes on. Any other answer is your final one: the run then ends, and what still runs is stopped.",
        each.join("\n")
    )
}

/// What the host asks an agent whose work `ended` with no turn of its own following.
fn has_ended(ended: &[Open]) -> String {
    let each: Vec<String> = ended
        .iter()
        .map(|work| format!("- {}", named(work)))
        .collect();
    format!(
        "The background work you left open has ended:\n{}\nIt started no turn for you, and this run ends with your answer: say what it came to, and finish your task.",
        each.join("\n")
    )
}

/// Whether the turn that said `said` says its agent still waits: it may begin its answer so, call a tool and say more.
fn still_waits(said: &Said) -> bool {
    [said.parts.first(), said.parts.last()]
        .into_iter()
        .flatten()
        .any(|part| says_waiting(&part.text))
}

/// Whether `reply` says its agent still waits.
fn says_waiting(reply: &str) -> bool {
    reply
        .trim_start_matches(|c: char| !c.is_alphanumeric())
        .get(..WAITING.len())
        .is_some_and(|word| word.eq_ignore_ascii_case(WAITING))
}

/// The heading of a turn the program began by itself after `finished` ended.
fn after_work(finished: &[Open]) -> Heading {
    let names: Vec<&str> = finished
        .iter()
        .map(|work| work.description.trim())
        .filter(|description| !description.is_empty())
        .collect();
    let mut names = names.join(", ").replace(['\r', '\n'], " ");
    if names.chars().count() > NAMES_CHARS {
        names = names.chars().take(NAMES_CHARS - 1).collect();
        names.push('\u{2026}');
    }
    Heading {
        after: Some(names),
        ..Heading::default()
    }
}

/// Where a task's agent stood when a prompt was sent.
pub(super) struct Mark {
    ended: usize,
    finished: usize,
}

/// What is left to follow a prompt's answer.
pub(super) struct After {
    /// The program's turns already accounted for.
    taken: usize,
    finished: usize,
    /// The turn that answered the prompt was one the program began by itself, so the prompt's own is still to come.
    owed: bool,
    /// Only words written to the turn are left to follow: once they are settled, nothing is waited for.
    only_steer: bool,
}

impl Mark {
    pub(super) fn of(watch: Option<&Watch>) -> Self {
        let seen = watch.map(Watch::seen);
        Self {
            ended: seen.as_ref().map_or(0, |seen| seen.ended.len()),
            finished: seen.map_or(0, |seen| seen.finished.len()),
        }
    }

    /// How many of `seen`'s turns the answer of a prompt sent here accounts for, and whether that answer was another turn's.
    /// A program that says which messages a turn answers has the prompt end with its own turn, after any the program began by
    /// itself; with one that does not, the first turn to end is the answer and what ended since is still to be heard.
    fn answered(&self, seen: &Seen) -> (usize, bool) {
        let since = seen.ended.get(self.ended..).unwrap_or_default();
        if seen.delivery
            && let Some(answer) = since.iter().position(|ended| !ended.own)
        {
            return (self.ended + answer + 1, false);
        }
        match since.first() {
            Some(first) => (self.ended + 1, first.own),
            None => (self.ended, false),
        }
    }

    /// What follows the answer of a prompt sent here, when anything does; `steering` when words were written to its turn and
    /// what came of them is still to be heard.
    pub(super) fn after(&self, watch: Option<&Watch>, steering: bool) -> Option<After> {
        let seen = watch?.seen();
        let (taken, owed) = self.answered(&seen);
        let more = owed
            || !seen.open.is_empty()
            || seen.running
            || seen.ended.len() > taken
            || seen.finished.len() > self.finished;
        (more || steering).then_some(After {
            taken,
            finished: self.finished,
            owed,
            only_steer: !more,
        })
    }
}

/// How the wait ended: the last turn's stop and the limit it reported, and what its reply is headed by. Its words are the
/// driver's.
pub(super) struct Over {
    pub(super) stop: String,
    pub(super) limit: Option<Box<LimitHit>>,
    pub(super) heading: Heading,
}

/// A turn that ended and is not kept yet, since another may follow it.
struct Held {
    said: Said,
    over: Over,
}

impl Work<'_> {
    /// Waits for the background work of the session, from the turn that just ended with `stop` and `limit`.
    pub(super) fn wait_for_work(
        &mut self,
        session: &str,
        ended: (String, Option<Box<LimitHit>>),
        heading: Heading,
        after: After,
    ) -> Result<Over, Outcome> {
        let over = self.wait(session, ended, heading, after);
        if over.is_err() {
            lock(&self.child.waiting).clear();
        }
        over
    }

    fn wait(
        &mut self,
        session: &str,
        (stop, limit): (String, Option<Box<LimitHit>>),
        heading: Heading,
        after: After,
    ) -> Result<Over, Outcome> {
        let Some(watch) = self.watch.as_ref().map(Arc::clone) else {
            return Ok(Over {
                stop,
                limit,
                heading,
            });
        };
        let ask_after = Duration::from_secs(self.engine.config.background_ask_seconds);
        let patience = ask_after.clamp(SETTLE, UNTAKEN);
        let mut owed = after.owed.then(|| heading.clone());
        let mut held = Held {
            said: core::mem::take(&mut self.said),
            over: Over {
                stop,
                limit,
                heading: if after.owed {
                    after_work(&watch.seen().finished[after.finished..])
                } else {
                    heading
                },
            },
        };
        let mut taken = after.taken;
        let mut headed = after.finished;
        // The work the agent was already asked about.
        let mut asked: Vec<String> = Vec::new();
        // Whether the turn owed is one that took words written to an earlier turn.
        let mut steered = false;
        self.heard = Instant::now();
        self.show(&held);
        loop {
            if self.child.cancelled() {
                return Err(Outcome::Cancelled);
            }
            self.hear(POLL)?;
            self.later_owed(&mut owed, &mut steered);
            let seen = watch.seen();
            let showing: &[Open] = if seen.running { &[] } else { &seen.open };
            if showing != self.child.waits_for() {
                self.child.wait_on(&self.session.store, showing);
            }
            // A turn of the program's ended: its words follow what is held.
            if let Some(ended) = seen.ended.get(taken) {
                taken += 1;
                self.drain()?;
                self.later_owed(&mut owed, &mut steered);
                // A policy stop is not a limit, and it does not move the run on. Only the error says so: a reply may speak of a policy.
                if let Some(failure) = ended.error.as_deref().and_then(policy_of) {
                    return Err(Outcome::TurnFailed {
                        failure: Box::new(failure),
                        reported: None,
                    });
                }
                // The words of a limit are the error's, and a turn may end on one before it said or did anything.
                let limit = ended.error.as_deref().and_then(|words| {
                    named_limit(words, self.phrases)
                        .or_else(|| named_limit(self.said.last(), self.phrases))
                });
                if limit.is_some() || !self.said.silent() {
                    let owed_heading = if ended.own { None } else { owed.take() };
                    let heading =
                        owed_heading.unwrap_or_else(|| after_work(&seen.finished[headed..]));
                    headed = seen.finished.len();
                    let limited = limit.is_some();
                    let next = Held {
                        said: core::mem::take(&mut self.said),
                        over: Over {
                            stop: if limited { "refusal" } else { "end_turn" }.to_owned(),
                            limit,
                            heading,
                        },
                    };
                    self.follow(&mut held, next);
                    if limited {
                        break;
                    }
                } else if steered && !ended.own {
                    owed = None;
                }
                self.said = Said::default();
                continue;
            }
            // A turn that runs ends itself, however long it says nothing, as the task's first turn does.
            if seen.running {
                self.steer_waiting();
                continue;
            }
            let quiet = seen.news.max(self.heard).elapsed();
            // Words written to a turn that ended are settled before anything else is sent. A program that says nothing of its
            // turns is heard out: what it said since is the reply to them.
            if self.steer.is_some() || (steered && owed.is_some()) {
                if quiet < patience {
                    continue;
                }
                self.take_back(None);
                if steered
                    && let Some(heading) = owed.take()
                    && !self.said.silent()
                {
                    let next = Held {
                        said: core::mem::take(&mut self.said),
                        over: Over {
                            stop: "end_turn".to_owned(),
                            limit: None,
                            heading,
                        },
                    };
                    self.follow(&mut held, next);
                }
            }
            // No turn runs, so what was sent to the task meanwhile is its agent's prompt now.
            self.child.take_sent(self.session);
            if let Some(words) = self.child.waiting_prompt() {
                let (next, unanswered) =
                    self.turn_on(&watch, session, &words.prompt, words.heading, &mut taken)?;
                owed = unanswered;
                steered = false;
                let refused = next.over.stop == "refusal";
                self.follow(&mut held, next);
                if refused {
                    break;
                }
                continue;
            }
            if after.only_steer && owed.is_none() && seen.open.is_empty() && !seen.unheard {
                break;
            }
            if seen.open.is_empty() {
                // A message answered by a turn of the program's own has its turn still to come, and without it no turn
                // acted on the message.
                let untaken = owed.as_ref().is_some_and(|heading| !heading.asked);
                if quiet >= if untaken { patience } else { SETTLE } {
                    if untaken {
                        let (reply, _, all) = held.said.take();
                        let wrote = all.unwrap_or(reply);
                        keep_progress(&self.session.store, &self.child.task, wrote);
                        return Err(Outcome::Silent);
                    }
                    if !seen.unheard {
                        break;
                    }
                    let ended = seen.finished.get(headed..).unwrap_or_default();
                    let question = has_ended(ended);
                    headed = seen.finished.len();
                    let (next, unanswered) =
                        self.put_to_agent(&watch, session, &question, &mut taken)?;
                    owed = unanswered;
                    steered = false;
                    let refused = next.over.stop == "refusal";
                    // An answer of nothing takes nothing from what was said before it.
                    if refused || !next.said.silent() {
                        self.follow(&mut held, next);
                    }
                    if refused {
                        break;
                    }
                    self.heard = Instant::now();
                }
            } else if quiet >= ask_after && seen.open.iter().any(|work| !asked.contains(&work.id)) {
                asked = seen.open.iter().map(|work| work.id.clone()).collect();
                let question = still_waiting(&seen.open, quiet);
                let (next, unanswered) =
                    self.put_to_agent(&watch, session, &question, &mut taken)?;
                owed = unanswered;
                steered = false;
                let waits = still_waits(&next.said);
                let refused = next.over.stop == "refusal";
                self.follow(&mut held, next);
                if refused || (!waits && owed.is_none()) {
                    break;
                }
                self.heard = Instant::now();
            }
        }
        self.child.wait_on(&self.session.store, &[]);
        self.child
            .leave_running(watch.seen().open.iter().map(named).collect());
        self.said = held.said;
        Ok(held.over)
    }

    /// Keeps the turn held, unless it said nothing, and holds `next`.
    fn follow(&mut self, held: &mut Held, next: Held) {
        let last = core::mem::replace(held, next);
        if !last.said.silent() {
            self.said = last.said;
            self.keep_earlier(&last.over.stop, last.over.heading);
        }
        lock(&self.child.last_heading).clone_from(&held.over.heading);
        self.show(held);
    }

    /// Puts the turn held among the task's replies, so it is read while the task waits; it is kept for good once another
    /// follows it or the task ends.
    fn show(&mut self, held: &Held) {
        let (reply, cut, all) = held.said.clone().take();
        if reply.is_empty() || held.over.stop != "end_turn" {
            return;
        }
        let limit = self.engine.config.history_bytes;
        let turn = Turn {
            reply,
            all,
            heading: held.over.heading.clone(),
            cut,
            lost: false,
            stopped: None,
        };
        self.child.keep_turn(turn, limit);
        // A task that will not take it now says so when it ends.
        let _ = self.child.write_replies(&self.session.store, limit);
        lock(&self.child.turns).pop();
    }

    /// [`Self::turn_on`] for a question of the host's own, which a start on another member never asks in place of the task's
    /// words.
    fn put_to_agent(
        &mut self,
        watch: &Watch,
        session: &str,
        question: &str,
        taken: &mut usize,
    ) -> Result<(Held, Option<Heading>), Outcome> {
        let heading = Heading {
            asked: true,
            ..Heading::default()
        };
        let last = lock(&self.child.last_prompt).clone();
        let answered = self.turn_on(watch, session, question, heading, taken)?;
        *lock(&self.child.last_prompt) = last;
        Ok(answered)
    }

    /// The turn that answers `text`, sent while no other runs; and `heading` again when the program answered with a turn it
    /// had begun by itself, so that the answer is still to come.
    fn turn_on(
        &mut self,
        watch: &Watch,
        session: &str,
        text: &str,
        heading: Heading,
        taken: &mut usize,
    ) -> Result<(Held, Option<Heading>), Outcome> {
        let mark = Mark::of(Some(watch));
        self.said = Said::default();
        self.child.wait_on(&self.session.store, &[]);
        let turn = self.prompt(session, text, None)?;
        let stop = turn
            .get("stopReason")
            .and_then(Value::as_str)
            .unwrap_or("end_turn")
            .to_owned();
        if stop == "cancelled" {
            return Err(Outcome::Failed("the agent cancelled its turn".to_owned()));
        }
        let seen = watch.seen();
        let (answered, owed) = mark.answered(&seen);
        // Every turn that ended before the prompt's answer was taken above.
        *taken = answered.max(*taken);
        let owed = owed.then(|| heading.clone());
        let heading = if owed.is_some() {
            after_work(&[])
        } else {
            heading
        };
        let next = Held {
            said: core::mem::take(&mut self.said),
            over: Over {
                stop,
                limit: limit_meta(&turn),
                heading,
            },
        };
        Ok((next, owed))
    }

    /// Takes what the agent sent within `wait`. Whether anything came.
    fn hear(&mut self, wait: Duration) -> Result<bool, Outcome> {
        match self.link.receive(Some(wait)) {
            Ok(Some(bytes)) => {
                // typed-boundary: free-form an ACP message of the task's agent, which `incoming` takes whole
                if let Ok(message) = serde_json::from_slice::<Value>(&bytes) {
                    if message.get("method").is_some() {
                        self.incoming(&message);
                    } else {
                        self.steer_answered(&message);
                    }
                }
                Ok(true)
            }
            Ok(None) | Err(LinkError::Ended | LinkError::TooLong { .. }) => Err(self.lost()),
            Err(LinkError::Timeout) => Ok(false),
        }
    }

    /// Takes what is still on its way of the turn that just ended.
    fn drain(&mut self) -> Result<(), Outcome> {
        let since = Instant::now();
        while self.hear(QUIET)? && since.elapsed() < DRAIN && !self.child.cancelled() {}
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::{Mark, says_waiting};
    use crate::background::{Ended, Seen};

    /// What [`Mark::answered`] says of a prompt sent after one turn, when the turns that end since are `own` or the message's
    /// and the program says which messages they answer, or does not.
    fn answered(delivery: bool, own: &[bool]) -> (usize, bool) {
        let seen = Seen {
            open: Vec::new(),
            ended: [&[false], own]
                .concat()
                .into_iter()
                .map(|own| Ended { own, error: None })
                .collect(),
            running: false,
            delivery,
            finished: Vec::new(),
            unheard: false,
            news: Instant::now(),
        };
        Mark {
            ended: 1,
            finished: 0,
        }
        .answered(&seen)
    }

    #[test]
    fn a_turn_of_the_programs_own_before_the_messages_leaves_no_answer_owed() {
        assert_eq!(answered(true, &[true, false]), (3, false));
        assert_eq!(answered(true, &[true, true, false, true]), (4, false));
        assert_eq!(answered(true, &[false, true]), (2, false));
    }

    #[test]
    fn an_answer_is_owed_while_only_turns_of_the_programs_own_have_ended() {
        for delivery in [true, false] {
            assert_eq!(answered(delivery, &[true]), (2, true));
            assert_eq!(answered(delivery, &[true, true]), (2, true));
            assert_eq!(answered(delivery, &[]), (1, false));
        }
    }

    #[test]
    fn the_first_turn_to_end_is_the_answer_of_a_program_that_names_no_messages() {
        assert_eq!(answered(false, &[true, false]), (2, true));
        assert_eq!(answered(false, &[false, true]), (2, false));
    }

    #[test]
    fn an_answer_that_begins_with_waiting_still_waits() {
        for reply in [
            "WAITING for the build",
            "**Waiting**: the tests run",
            "  waiting",
        ] {
            assert!(says_waiting(reply), "{reply}");
        }
        for reply in ["Done. Nothing is left.", "I am waiting", "", "wait"] {
            assert!(!says_waiting(reply), "{reply}");
        }
    }
}
