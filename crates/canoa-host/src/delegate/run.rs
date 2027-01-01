//! A run's place in the delegation: one session of the person's own with no client, whose one task is started, watched and
//! stopped through A2A by the runner that holds it. The task is made and checked by the same agent as any other, so a run
//! takes no path of its own to an agent; what a parent session would settle for its tasks a run settles itself: the mode a
//! task runs in comes from the access of the profile its member names, and a question its agent asks waits as
//! `INPUT_REQUIRED` for whoever holds the run, as a key's from another machine does.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "paths and locks are std's"
)]

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use coqui_a2a::error::A2aError;
use coqui_a2a::model::{
    AgentCard, CancelTaskRequest, GetTaskRequest, ListTasksRequest, ListTasksResponse,
    SendMessageRequest, SendMessageResponse, SubscribeToTaskRequest, Task,
};
use coqui_a2a::{Agent, Caller, Events};
use coqui_acp_harness::Approvals;
use serde_json::Value;

use super::agent::DelegationAgent;
use super::privilege;
use super::{Conn, ConnInfo, Engine, Principal, Session, lock};

/// The key of a task's metadata that says why it failed for lack of usage.
pub(crate) const RAN_OUT: &str = "ranOut";
/// The key of a task's metadata that says why its agent said the turn failed: a `TurnFailure`.
pub(crate) const FAILURE: &str = "failure";
/// The key of a run's task's metadata that names the members it left out, which its follow-ups leave out too.
pub(crate) const LEFT_OUT: &str = "leftOut";
/// The key of a run's task's metadata that names the word its last message ends with, which its follow-ups must too.
pub(crate) const ENDS_WITH: &str = "endsWith";
/// The key of a run's task's metadata that names the file its reply is written to, which its follow-ups write too.
pub(crate) const OUT_FILE: &str = "out";
/// The key of a task's metadata that is there when it failed with no agent ever sent it.
pub(crate) const NOT_STARTED: &str = "notStarted";
/// Metadata of a task whose last turn ended with no message after its last tool call.
pub(crate) const STOPPED_SHORT: &str = "stoppedHalfWay";
pub(crate) use super::child::{PROGRESS, RanOut};

/// The key of a message's metadata that names the question it answers (the id of the status message that asked it).
pub(crate) const ANSWERS: &str = "answers";
/// The metadata key of the task answered to a queued message: the agent has the tools whose answers carry it.
pub(crate) const WITH_REPORT: &str = "withReport";
/// The metadata key of the task answered to a queued message when the same words already waited.
pub(crate) const ALREADY: &str = "alreadyWaiting";
/// The metadata key of the task answering a message that says the answer came after its agent went on: it is a prompt.
pub(crate) const LATE: &str = "late";
/// The metadata key of a task whose answer was taken and has not been seen to reach its agent.
pub(crate) const ON_ITS_WAY: &str = "onItsWay";
/// The metadata key of a task that lists the questions its agent went on without an answer to.
pub(crate) const UNANSWERED: &str = "unanswered";
pub(crate) use super::child::Unanswered;

/// The key of a run's request metadata that makes it a follow-up of an earlier run ([`GoesOn`]).
pub(crate) const FOLLOW: &str = "follow";

/// What a follow-up goes on with: the earlier run's agent session, its context, and the member of its role that ran it, whose
/// login the follow-up runs on or not at all.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct GoesOn {
    /// The agent's session id.
    pub(crate) session: String,
    /// The A2A context the earlier task was in, which the follow-up's is.
    #[serde(rename = "contextId", skip_serializing_if = "Option::is_none")]
    pub(crate) context: Option<String>,
    /// The role's member that ran it, by its id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) member: Option<String>,
    /// What the earlier run last wrote, for a member that cannot be given its session.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) said: Option<String>,
    /// The limit that ended it, as its agent reported it, so that a member given its session is not given the limit's words.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) limit: Option<Box<coqui_acp_api::LimitHit>>,
}

impl GoesOn {
    /// What the request's metadata says a follow-up goes on with; `None` for a run that is none.
    ///
    /// # Errors
    ///
    /// The metadata names a follow-up in another shape.
    pub(crate) fn of(
        metadata: Option<&serde_json::Map<String, serde_json::Value>>,
    ) -> Result<Option<Self>, A2aError> {
        metadata
            .and_then(|metadata| metadata.get(FOLLOW))
            .map(|named| {
                serde_json::from_value::<Self>(named.clone()).map_err(|error| {
                    A2aError::new(
                        coqui_a2a::error::ErrorKind::InvalidParams,
                        format!("{FOLLOW}: {error}"),
                    )
                })
            })
            .transpose()
    }
}

/// The mode ids that ask before edits only, as agents name them.
const EDITS: [&str; 3] = ["acceptEdits", "accept_edits", "accept-edits"];

/// What a run settles for its tasks that a parent session would: the mode each runs in, from the access of the profile it names.
#[derive(Clone, Debug, Default)]
pub(crate) struct RunRule {
    /// What each `[host.profiles]` profile asks first, by name; a profile not here, or none, asks everything.
    approvals: BTreeMap<String, Approvals>,
    /// What the run's agent may do through its task tools.
    pub(crate) limits: crate::config::RunLimits,
    /// How deep in runs the run is: 1 for one a person started, one more for each run's agent it was started from.
    pub(crate) depth: u32,
    /// The names of the agent entries and accounts whose members the run's role does not give it.
    pub(crate) left_out: Vec<String>,
    /// The word the run's last message ends with for the run to be finished.
    pub(crate) ends_with: Option<String>,
    /// The folder whose inbox holds the words sent to the run, which its agent's last turn takes and closes.
    pub(crate) inbox: Option<PathBuf>,
}

impl RunRule {
    /// The rule for profiles whose access asks what `approvals` says, by profile name.
    pub(crate) fn new(approvals: BTreeMap<String, Approvals>) -> Self {
        Self {
            approvals,
            limits: crate::config::RunLimits::default(),
            depth: 1,
            left_out: Vec::new(),
            ends_with: None,
            inbox: None,
        }
    }

    /// The rule for a run whose words wait in the inbox under `folder`.
    #[must_use]
    pub(crate) fn with_inbox(mut self, folder: PathBuf) -> Self {
        self.inbox = Some(folder);
        self
    }

    /// The rule with the task tools' limits of the run's role.
    #[must_use]
    pub(crate) fn with_limits(mut self, limits: crate::config::RunLimits) -> Self {
        self.limits = limits;
        self
    }

    /// The rule of a run that leaves the members of `left_out` out of its role.
    #[must_use]
    pub(crate) fn with_left_out(mut self, left_out: Vec<String>) -> Self {
        self.left_out = left_out;
        self
    }

    /// The rule of a run that is finished when its last message ends with `word`.
    #[must_use]
    pub(crate) fn with_ends_with(mut self, word: Option<String>) -> Self {
        self.ends_with = word;
        self
    }

    /// The rule of a run `depth` deep in runs.
    #[must_use]
    pub(crate) fn with_depth(mut self, depth: u32) -> Self {
        self.depth = depth;
        self
    }

    /// Whether a task run with `profile` has nobody to ask: the profile's access says `never`.
    pub(crate) fn asks_nobody(&self, profile: Option<&str>) -> bool {
        profile.and_then(|name| self.approvals.get(name)) == Some(&Approvals::Never)
    }

    /// The mode a task run with `profile` is set to among the modes its agent lists: one that asks for nothing when the profile's
    /// access says `never`, one that asks before edits for `edits`, else the nearest that asks for everything. `guarded` is a
    /// profile that allows a pre-tool hook: `never` then uses the mode that asks, and the guard answers for the person.
    /// `None` when the session keeps the mode it opened in: the agent lists no mode at all (a harness started it in its profile's),
    /// or lists none that fits and was started with those approvals (`at_start`, the profile report's; `ask` when a guard is listening).
    ///
    /// # Errors
    ///
    /// Why the agent lists none that fits.
    pub(crate) fn mode(
        &self,
        profile: Option<&str>,
        available: &[String],
        at_start: Option<&str>,
        guarded: bool,
    ) -> Result<Option<String>, String> {
        if available.is_empty() {
            return Ok(None);
        }
        let approvals = profile
            .and_then(|name| self.approvals.get(name))
            .copied()
            .unwrap_or(Approvals::Ask);
        let found = |wanted: &dyn Fn(&str) -> bool| {
            available.iter().find(|mode| wanted(mode.as_str())).cloned()
        };
        let named = profile.unwrap_or("none");
        // A guard needs the agent to ask, so it can run. The program was started in that mode (`ask`).
        let keep = if guarded && approvals == Approvals::Never {
            Approvals::Ask.id()
        } else {
            approvals.id()
        };
        let fitting = match approvals {
            Approvals::Never if guarded => privilege::choose_mode(None, available),
            Approvals::Never => found(&canoa::connection_layer::is_bypass).ok_or_else(|| {
                format!(
                    "the profile {named} asks nothing first, and the agent lists no mode that asks nothing (it lists: {})",
                    available.join(", ")
                )
            }),
            Approvals::Edits => found(&|mode| EDITS.contains(&mode)).ok_or_else(|| {
                format!(
                    "the profile {named} asks before edits only, and the agent lists no such mode (it lists: {})",
                    available.join(", ")
                )
            }),
            _ => privilege::choose_mode(None, available),
        };
        match fitting {
            Ok(mode) => Ok(Some(mode)),
            Err(_) if at_start == Some(keep) => Ok(None),
            Err(why) => Err(why),
        }
    }
}

/// A run's own session in the delegation, and the agent that answers for it: every caller that reaches it is the run's holder,
/// which the link it came over proved (the home's own key) before it got here.
pub(crate) struct RunSeat {
    engine: Arc<Engine>,
    /// The connection the session hangs from; it has no client, so it is told nothing.
    _conn: Arc<Conn>,
    session: Arc<Session>,
    /// The session's A2A caller, which owns its tasks.
    peer: String,
    agent: DelegationAgent,
}

impl Engine {
    /// A run's session: the person's own, working in `folder` (its only root), at `depth` below the person, its tasks' mode
    /// settled by `rule`.
    pub(crate) fn run_seat(
        self: &Arc<Self>,
        id: &str,
        folder: PathBuf,
        depth: usize,
        rule: RunRule,
    ) -> Arc<RunSeat> {
        let conn = self.connect(ConnInfo {
            principal: Principal::Owner,
            entry: String::new(),
            roots: vec![folder.clone()],
            depth,
            child: false,
        });
        let session = self.make_session(&conn, folder, [0; 32], None);
        let _ = session.run.set(rule);
        *lock(&session.id) = Some(format!("run-{id}"));
        let peer = session.peer().unwrap_or_else(|| format!("local:run-{id}"));
        lock(&self.state)
            .sessions
            .insert(peer.clone(), Arc::clone(&session));
        Arc::new(RunSeat {
            engine: Arc::clone(self),
            _conn: conn,
            session,
            peer,
            agent: DelegationAgent::new(Arc::downgrade(self)),
        })
    }
}

impl RunSeat {
    /// The caller its tasks are owned by.
    pub(crate) fn peer(&self) -> &str {
        &self.peer
    }

    /// The task `id` as it stands, with its artifacts, whoever asks: the runner's own view.
    pub(crate) fn snapshot(&self, id: &str) -> Option<Task> {
        let mut task = self.session.store.snapshot(id)?;
        if let Some(rule) = self.session.run()
            && !rule.left_out.is_empty()
        {
            let metadata = task.metadata.get_or_insert_with(Default::default);
            metadata.insert(LEFT_OUT.to_owned(), rule.left_out.clone().into());
        }
        if let Some(word) = self.session.run().and_then(|rule| rule.ends_with.clone()) {
            let metadata = task.metadata.get_or_insert_with(Default::default);
            metadata.insert(ENDS_WITH.to_owned(), word.into());
        }
        // The member that has the task now, which going on with another one changes, and why it ran out.
        if let Some(child) = self.session.child_of(id) {
            let metadata = task.metadata.get_or_insert_with(Default::default);
            let turns = child.spending();
            if !turns.is_empty()
                && let Ok(turns) = serde_json::to_value(turns)
            {
                metadata.insert(crate::run::spending::TURNS.to_owned(), turns);
            }
            if child.never_started() {
                metadata.insert(NOT_STARTED.to_owned(), true.into());
            }
            if child.stopped_short() {
                metadata.insert(STOPPED_SHORT.to_owned(), true.into());
            }
            if let Some(served) = child.served() {
                metadata.insert("source".to_owned(), Value::String(child.source()));
                metadata.insert("served".to_owned(), served);
            }
            if let Some(ran_out) = child
                .why_ran_out()
                .and_then(|ran_out| serde_json::to_value(ran_out).ok())
            {
                metadata.insert(RAN_OUT.to_owned(), ran_out);
            }
            if let Some(failure) = child
                .turn_failure()
                .and_then(|failure| serde_json::to_value(failure).ok())
            {
                metadata.insert(FAILURE.to_owned(), failure);
            }
        }
        Some(task)
    }

    /// The kind of the last update the agent of task `id` sent and when (Unix milliseconds, the run's clock), while the task runs or
    /// soon after it ended.
    pub(crate) fn activity(&self, id: &str) -> Option<(String, i64)> {
        self.session.child_of(id)?.activity()
    }

    /// The agent's own session of task `id`, once its agent opened it: what a follow-up goes on with.
    pub(crate) fn agent_session(&self, id: &str) -> Option<String> {
        self.session.child_of(id)?.agent_session()
    }

    /// Whether the agent of task `id` has the task tools, whose answers carry the words that wait for it.
    pub(crate) fn tooled(&self, id: &str) -> bool {
        self.session
            .child_of(id)
            .is_some_and(|child| child.tooled())
    }

    /// What of its profile the session of task `id` started without, each with why.
    pub(crate) fn left_out(&self, id: &str) -> Vec<String> {
        self.session
            .child_of(id)
            .map(|child| child.left_out())
            .unwrap_or_default()
    }

    /// The tool calls of task `id` refused with nobody asked.
    pub(crate) fn refused(&self, id: &str) -> Vec<String> {
        self.session
            .child_of(id)
            .map(|child| child.refused())
            .unwrap_or_default()
    }

    /// What still ran for a member task `id` moved on from.
    pub(crate) fn stopped_on_move(&self, id: &str) -> Vec<String> {
        self.session
            .child_of(id)
            .map(|child| child.stopped_on_move())
            .unwrap_or_default()
    }

    /// The questions the agent of task `id` went on without an answer to.
    pub(crate) fn unanswered(&self, id: &str) -> Vec<Unanswered> {
        self.session
            .child_of(id)
            .map(|child| child.unanswered())
            .unwrap_or_default()
    }

    /// The background work task `id` waits for, each piece in words; empty when it waits for none.
    pub(crate) fn waiting(&self, id: &str) -> Vec<String> {
        self.session
            .child_of(id)
            .map(|child| child.waiting())
            .unwrap_or_default()
    }

    /// What was still running when the agent of task `id` was left.
    pub(crate) fn left_running(&self, id: &str) -> Vec<String> {
        self.session
            .child_of(id)
            .map(|child| child.left_running())
            .unwrap_or_default()
    }

    /// Ends every task of the run now, with no grace.
    pub(crate) fn stop_now(&self) {
        self.session.stop_children();
    }

    /// The session's own caller, for one call of `caller`'s, so the call ends when `caller`'s does.
    fn call<T>(&self, caller: &Caller<'_>, work: impl FnOnce(&Caller<'_>) -> T) -> T {
        let watch = caller.watch();
        let own = Caller::local(&self.peer, caller.claims, caller.service_parameters, &watch);
        work(&own)
    }
}

impl Drop for RunSeat {
    fn drop(&mut self) {
        self.engine.revoke(&self.session);
        self.session.stop_children();
    }
}

impl Agent for RunSeat {
    fn agent_card(&self, caller: &Caller<'_>) -> AgentCard {
        self.call(caller, |own| self.agent.agent_card(own))
    }

    fn send_message(
        &self,
        caller: &Caller<'_>,
        request: SendMessageRequest,
    ) -> Result<SendMessageResponse, A2aError> {
        self.call(caller, |own| self.agent.send_message(own, request))
    }

    fn send_streaming_message(
        &self,
        caller: &Caller<'_>,
        request: SendMessageRequest,
    ) -> Result<Events, A2aError> {
        self.call(caller, |own| {
            self.agent.send_streaming_message(own, request)
        })
    }

    fn get_task(&self, caller: &Caller<'_>, request: GetTaskRequest) -> Result<Task, A2aError> {
        self.call(caller, |own| self.agent.get_task(own, request))
    }

    fn list_tasks(
        &self,
        caller: &Caller<'_>,
        request: ListTasksRequest,
    ) -> Result<ListTasksResponse, A2aError> {
        self.call(caller, |own| self.agent.list_tasks(own, request))
    }

    fn cancel_task(
        &self,
        caller: &Caller<'_>,
        request: CancelTaskRequest,
    ) -> Result<Task, A2aError> {
        self.call(caller, |own| self.agent.cancel_task(own, request))
    }

    fn subscribe_to_task(
        &self,
        caller: &Caller<'_>,
        request: SubscribeToTaskRequest,
    ) -> Result<Events, A2aError> {
        self.call(caller, |own| self.agent.subscribe_to_task(own, request))
    }
}

/// A seat as the server on a runner's pipe holds it, beside the runner's own calls.
pub(crate) struct Shared(pub(crate) Arc<RunSeat>);

impl Agent for Shared {
    fn agent_card(&self, caller: &Caller<'_>) -> AgentCard {
        self.0.agent_card(caller)
    }

    fn send_message(
        &self,
        caller: &Caller<'_>,
        request: SendMessageRequest,
    ) -> Result<SendMessageResponse, A2aError> {
        self.0.send_message(caller, request)
    }

    fn send_streaming_message(
        &self,
        caller: &Caller<'_>,
        request: SendMessageRequest,
    ) -> Result<Events, A2aError> {
        self.0.send_streaming_message(caller, request)
    }

    fn get_task(&self, caller: &Caller<'_>, request: GetTaskRequest) -> Result<Task, A2aError> {
        self.0.get_task(caller, request)
    }

    fn list_tasks(
        &self,
        caller: &Caller<'_>,
        request: ListTasksRequest,
    ) -> Result<ListTasksResponse, A2aError> {
        self.0.list_tasks(caller, request)
    }

    fn cancel_task(
        &self,
        caller: &Caller<'_>,
        request: CancelTaskRequest,
    ) -> Result<Task, A2aError> {
        self.0.cancel_task(caller, request)
    }

    fn subscribe_to_task(
        &self,
        caller: &Caller<'_>,
        request: SubscribeToTaskRequest,
    ) -> Result<Events, A2aError> {
        self.0.subscribe_to_task(caller, request)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn modes(list: &[&str]) -> Vec<String> {
        list.iter().map(|mode| (*mode).to_owned()).collect()
    }

    #[test]
    fn a_run_takes_the_mode_its_profiles_access_gives_and_no_parents() {
        let rule = RunRule::new(BTreeMap::from([
            ("full-access".to_owned(), Approvals::Never),
            ("edits".to_owned(), Approvals::Edits),
            ("careful".to_owned(), Approvals::Ask),
        ]));
        let claude = modes(&["default", "acceptEdits", "plan", "bypassPermissions"]);
        assert_eq!(
            rule.mode(Some("full-access"), &claude, None, false),
            Ok(Some("bypassPermissions".to_owned()))
        );
        assert_eq!(
            rule.mode(Some("edits"), &claude, None, false),
            Ok(Some("acceptEdits".to_owned()))
        );
        assert_eq!(
            rule.mode(Some("careful"), &claude, None, false),
            Ok(Some("default".to_owned()))
        );
        // No profile, or one the rule does not know, asks everything.
        assert_eq!(
            rule.mode(None, &claude, None, false),
            Ok(Some("default".to_owned()))
        );
        assert_eq!(
            rule.mode(Some("other"), &claude, None, false),
            Ok(Some("default".to_owned()))
        );
        // An agent with no mode that asks nothing is refused in words, naming what it lists.
        let refused = rule
            .mode(
                Some("full-access"),
                &modes(&["manual", "plan"]),
                None,
                false,
            )
            .expect_err("no such mode");
        assert!(refused.contains("manual, plan"), "{refused}");
        // An agent that lists no mode keeps the one it opened in.
        assert_eq!(rule.mode(Some("full-access"), &[], None, false), Ok(None));
        // A guard is listening: the profile asks nothing, and the run still takes the mode that asks.
        assert_eq!(
            rule.mode(Some("full-access"), &claude, None, true),
            Ok(Some("default".to_owned()))
        );
        assert_eq!(
            rule.mode(
                Some("full-access"),
                &modes(&["build", "plan"]),
                Some("ask"),
                true
            ),
            Ok(None)
        );
    }

    #[test]
    fn an_agent_started_with_the_access_keeps_the_mode_it_opened_in() {
        let rule = RunRule::new(BTreeMap::from([
            ("full-access".to_owned(), Approvals::Never),
            ("edits".to_owned(), Approvals::Edits),
        ]));
        let listed = modes(&["default", "accept-edits", "auto", "plan"]);
        assert_eq!(
            rule.mode(Some("full-access"), &listed, Some("never"), false),
            Ok(None)
        );
        let none_fits = modes(&["build", "plan"]);
        assert_eq!(
            rule.mode(Some("edits"), &none_fits, Some("edits"), false),
            Ok(None)
        );
        assert_eq!(rule.mode(None, &none_fits, Some("ask"), false), Ok(None));
        // A mode that fits is still the one set.
        assert_eq!(
            rule.mode(Some("edits"), &listed, Some("edits"), false),
            Ok(Some("accept-edits".to_owned()))
        );
        // Started with other approvals than the profile's is started with none of its own.
        assert!(
            rule.mode(Some("full-access"), &none_fits, Some("ask"), false)
                .is_err()
        );
    }
}
