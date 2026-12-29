//! A turn the host hands an open shared session for a service (`ServiceHost::start_turn`), and what the services ask of the sessions the
//! host holds: where one is, one that is closed opened.
//!
//! The turn is a `session/prompt` sent through the session's hub as the host's own key, as a watch's is: every client attached is shown
//! it as the person's words with the key's stamp, it is in the hub's log (so in the kept log and in what a client that attaches later
//! is replayed), and it goes to the agent through the same flow as any prompt (the account's limits, the usage log, keep-awake,
//! notices, the history). The hub keeps order: a turn is only handed when nothing runs, nothing a client wrote waits and no
//! permission question is open, and a client's message that comes after it queues behind it, never lost, refused or merged.
//!
//! What came of it is read from what the agent says next: any update or request of the agent's while this turn runs means the agent
//! took it; an error answer, or the host's own refusal for a limit, means it did not; the agent's end means it is not known.

use alloc::collections::BTreeMap;
use alloc::sync::Arc;
use core::time::Duration;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};

use canoa::session_service::{Seat, SessionStatus, Turn, TurnOutcome};
use coqui_acp_hub::{Client, HubError, Output};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{Hosted, Phase, Session, State};
use crate::host_turns::{self, TURN_META};
use crate::local::Link;
use crate::serve::Local;
use crate::services::SessionPort;

/// What the ids of the prompts the host hands for services start with.
const TURN_ID: &str = "canoa-turn-";
/// How long an agent may say nothing before the host stops waiting to learn what became of a turn.
pub(super) const CONFIRM_WITHIN: Duration = Duration::from_secs(120);
/// How long a session being opened for a service may take.
const OPEN_WITHIN: Duration = Duration::from_secs(60);

/// A request the host writes, its parameters a type of their own.
#[derive(Serialize)]
struct Request<'a, P> {
    jsonrpc: &'static str,
    id: Value,
    method: &'a str,
    params: P,
}

fn request<P: Serialize>(id: impl Into<Value>, method: &str, params: P) -> Value {
    serde_json::to_value(Request {
        jsonrpc: "2.0",
        id: id.into(),
        method,
        params,
    })
    .unwrap_or_default()
}

/// What a `_meta` of a turn's text block says of it.
#[derive(Serialize)]
struct TurnMeta<'a> {
    service: &'a str,
    refs: &'a [String],
}

#[derive(Serialize)]
struct PromptText<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    text: &'a str,
    #[serde(rename = "_meta")]
    meta: BTreeMap<&'static str, TurnMeta<'a>>,
}

#[derive(Serialize)]
struct Prompt<'a> {
    #[serde(rename = "sessionId")]
    session: &'a str,
    prompt: [PromptText<'a>; 1],
}

#[derive(Serialize)]
struct Resume<'a> {
    #[serde(rename = "sessionId")]
    session: &'a str,
}

#[derive(Serialize)]
struct Nothing {}

#[derive(Serialize)]
struct Who {
    name: &'static str,
    version: &'static str,
}

#[derive(Serialize)]
struct Initialize {
    #[serde(rename = "protocolVersion")]
    protocol: u32,
    #[serde(rename = "clientCapabilities")]
    capabilities: Nothing,
    #[serde(rename = "clientInfo")]
    client: Who,
}

#[derive(Serialize)]
struct Load<'a> {
    #[serde(rename = "sessionId")]
    session: &'a str,
    cwd: &'a str,
    #[serde(rename = "mcpServers")]
    servers: [Nothing; 0],
}

/// What a message of the agent's or the hub's says, as far as a turn goes.
#[derive(Deserialize, Default)]
struct Said {
    method: Option<String>,
    id: Option<Value>,
    params: Option<SaidParams>,
    result: Option<SaidResult>,
    error: Option<SaidError>,
}

#[derive(Deserialize)]
struct SaidParams {
    update: Option<SaidUpdate>,
}

#[derive(Deserialize)]
struct SaidUpdate {
    #[serde(rename = "sessionUpdate")]
    kind: Option<String>,
    #[serde(rename = "_meta")]
    meta: Option<BTreeMap<String, Value>>,
}

#[derive(Deserialize)]
struct SaidResult {
    #[serde(rename = "_meta")]
    meta: Option<BTreeMap<String, Value>>,
}

#[derive(Deserialize)]
struct SaidError {
    message: Option<String>,
}

/// The limit a refused turn's answer names; its time is in seconds.
#[derive(Deserialize)]
struct SaidLimit {
    limit: Option<String>,
    used_permille: Option<u64>,
    resets_at: Option<i64>,
}

/// `message` read for that; one that does not read says nothing.
fn read(message: &Value) -> Said {
    Said::deserialize(message).unwrap_or_default()
}

/// A turn handed to the session and not yet taken or turned down.
pub(super) struct HostTurn {
    done: Sender<TurnOutcome>,
    /// The id the hub asked the agent for the turn under; its answer is the turn's end.
    agent_id: Option<Value>,
}

impl Session {
    /// Where this session is and what runs in it.
    pub(super) fn status(&self) -> SessionStatus {
        let state = self.lock();
        match &state.phase {
            Phase::Live(hub) => {
                let mut status = SessionStatus::at(Seat::Open);
                status.turn_running = hub.turn_running();
                status.queued = u32::try_from(hub.queued_prompts()).unwrap_or(u32::MAX);
                status.permissions =
                    u32::try_from(hub.pending_permissions().count()).unwrap_or(u32::MAX);
                status
            }
            _ => SessionStatus::at(Seat::Closed),
        }
    }

    /// Hands the session `turn` as `client`, and waits until the agent has taken or turned it down, or the link broke.
    pub(super) fn hand_turn(&self, client: &Client, turn: &Turn) -> TurnOutcome {
        self.hand_turn_within(client, turn, CONFIRM_WITHIN)
    }

    /// [`Self::hand_turn`], waiting at most `within` for the agent.
    pub(super) fn hand_turn_within(
        &self,
        client: &Client,
        turn: &Turn,
        within: Duration,
    ) -> TurnOutcome {
        let (done, heard) = mpsc::channel();
        let session = {
            let mut guard = self.lock();
            let state = &mut *guard;
            if state.host_turn.is_some() {
                return TurnOutcome::busy("another turn of the host's waits for the agent");
            }
            let now = self.now_ms();
            let Phase::Live(hub) = &mut state.phase else {
                return TurnOutcome::refused("the session is not open");
            };
            let mut outputs = hub.poll(now);
            if hub.turn_running() {
                return TurnOutcome::busy("a turn is running");
            }
            if hub.queued_prompts() > 0 {
                return TurnOutcome::busy("a message of a client waits to start");
            }
            if hub.pending_permissions().count() > 0 {
                return TurnOutcome::busy("a permission question waits for an answer");
            }
            state.turn_count = state.turn_count.saturating_add(1);
            let id = format!("{TURN_ID}{}", state.turn_count);
            let session = hub.session_id().to_owned();
            let prompt = request(
                id.as_str(),
                "session/prompt",
                Prompt {
                    session: &session,
                    prompt: [PromptText {
                        kind: "text",
                        text: &turn.text,
                        meta: BTreeMap::from([(
                            TURN_META,
                            TurnMeta {
                                service: &turn.service,
                                refs: &turn.refs,
                            },
                        )]),
                    }],
                },
            );
            let (sent, refused) = Self::send_prompt(state, client, &id, &prompt);
            outputs.extend(sent);
            if let Some(why) = refused {
                self.dispatch(state, outputs);
                return TurnOutcome::refused(why);
            }
            let agent_id = outputs.iter().find_map(|output| match output {
                Output::ToAgent(message) => Some(read(message))
                    .filter(|said| said.method.as_deref() == Some("session/prompt"))
                    .and_then(|said| said.id),
                _ => None,
            });
            if agent_id.is_none() {
                self.dispatch(state, outputs);
                return TurnOutcome::refused("the hub did not start the turn");
            }
            state.host_turn = Some(HostTurn { done, agent_id });
            self.dispatch(state, outputs);
            session
        };
        // Kept for a history the agent replays once the hub's own log is gone.
        host_turns::keep(
            self.services.db(),
            &self.entry,
            &session,
            &turn.text,
            &turn.service,
            &turn.refs,
        );
        match heard.recv_timeout(within) {
            Ok(outcome) => outcome,
            Err(RecvTimeoutError::Timeout) => {
                let _ = self.lock().host_turn.take();
                // It may have been answered in the instant between.
                heard.try_recv().unwrap_or_else(|_| {
                    TurnOutcome::unknown(format!(
                        "the agent said nothing in {} seconds",
                        within.as_secs()
                    ))
                })
            }
            Err(RecvTimeoutError::Disconnected) => {
                TurnOutcome::unknown("the session ended before the agent answered")
            }
        }
    }

    /// Sends `prompt` (a `session/prompt` request under `id`) as `client`: through that key's attachment when it is attached, else
    /// attached for that one message and detached again. The hub does not echo a prompt to the client that sent it, and nobody at it
    /// wrote this one, so that client is shown it as the others are. Returns what the hub has to send and, when the hub or the
    /// session's policy refused the prompt, why.
    pub(super) fn send_prompt(
        state: &mut State,
        client: &Client,
        id: &str,
        prompt: &Value,
    ) -> (Vec<Output>, Option<String>) {
        let Phase::Live(hub) = &mut state.phase else {
            return (Vec::new(), None);
        };
        let mut outputs = Vec::new();
        if hub.attached().any(|each| each.id == client.id) {
            state.watch_asks.insert((client.id.clone(), id.to_owned()));
            let before = hub.head();
            match hub.from_client(&client.id, prompt) {
                Ok(sent) => outputs = sent,
                Err(error) => return (outputs, Some(error.to_string())),
            }
            let echoed: Vec<Value> = hub.log_after(before).cloned().collect();
            outputs.extend(echoed.into_iter().map(|message| Output::ToClient {
                client: client.id.clone(),
                message,
            }));
        } else {
            if let Err(error) = hub.connect(client.clone()) {
                let why = match error {
                    HubError::Refused(why) => why,
                    other => other.to_string(),
                };
                return (outputs, Some(why));
            }
            let session = hub.session_id().to_owned();
            let resume = request(
                format!("{id}-attach"),
                "session/resume",
                Resume { session: &session },
            );
            for sent in [
                hub.from_client(&client.id, &resume),
                hub.from_client(&client.id, prompt),
                hub.disconnect(&client.id),
            ] {
                outputs.extend(sent.unwrap_or_default());
            }
        }
        // A refusal is answered at once, under the prompt's id.
        let refused = outputs.iter().find_map(|output| match output {
            Output::ToClient {
                client: to,
                message,
            } if *to == client.id => Some(read(message))
                .filter(|said| said.id.as_ref().and_then(Value::as_str) == Some(id))
                .and_then(|said| said.error?.message),
            _ => None,
        });
        if refused.is_some() {
            state.watch_asks.remove(&(client.id.clone(), id.to_owned()));
        }
        (outputs, refused)
    }

    /// What the agent's `message` says of the turn handed to it: told to whoever waits for it. Called with the message before the hub
    /// reads it.
    pub(super) fn judge_turn(state: &mut State, message: &Value) {
        let Some(turn) = &state.host_turn else {
            return;
        };
        let running = matches!(&state.phase, Phase::Live(hub) if hub.turn_running());
        if !running {
            return;
        }
        let message = read(message);
        let said = match (message.method.as_deref(), message.id.as_ref()) {
            // The agent is working on it, or asks something in it. What an agent may say at any time says nothing of the turn.
            (Some(method), id) if shows_work(method, id.is_some(), &message) => {
                Some(TurnOutcome::accepted())
            }
            (None, Some(id)) if turn.agent_id.as_ref() == Some(id) => Some(answer_of(&message)),
            _ => None,
        };
        if let Some(said) = said {
            let _ = turn.done.send(said);
            state.host_turn = None;
        }
    }

    /// The agent ended with a turn of the host's not yet answered: it is not known whether the agent had it.
    pub(super) fn lose_turn(state: &mut State) {
        if let Some(turn) = state.host_turn.take() {
            let _ = turn.done.send(TurnOutcome::unknown(
                "the agent's connection ended before it answered",
            ));
        }
    }
}

/// Whether the agent's `method` is work on the turn it was handed: a request of its own, or an update of the turn's content.
fn shows_work(method: &str, request: bool, message: &Said) -> bool {
    let kind = || {
        let update = message.params.as_ref()?.update.as_ref()?;
        // A notice the host's limits wrote is not the agent's, and comes before a turn they refuse too.
        let limits = update
            .meta
            .as_ref()
            .is_some_and(|meta| meta.contains_key(crate::limits::META_KEY));
        update.kind.as_deref().filter(|_| !limits)
    };
    request
        || method == "session/update"
            && matches!(
                kind(),
                Some(
                    "agent_message_chunk"
                        | "agent_thought_chunk"
                        | "agent_message"
                        | "agent_thought"
                        | "tool_call"
                        | "tool_call_update"
                        | "plan"
                        | "plan_update"
                )
            )
}

/// What the agent's answer to the turn's prompt is: an error is a refusal, so is a stop the host's limits made, and any other is the
/// turn's end after it was taken.
fn answer_of(message: &Said) -> TurnOutcome {
    if let Some(error) = &message.error {
        return TurnOutcome::refused(
            error
                .message
                .as_deref()
                .unwrap_or("the agent answered with an error"),
        );
    }
    let limit = message
        .result
        .as_ref()
        .and_then(|result| result.meta.as_ref()?.get(crate::limits::META_KEY))
        .and_then(|limit| SaidLimit::deserialize(limit).ok());
    let Some(limit) = limit else {
        return TurnOutcome::accepted();
    };
    let used = limit.used_permille.map_or_else(String::new, |permille| {
        format!(" ({} percent used)", permille / 10)
    });
    let name = limit.limit.as_deref().unwrap_or("a limit");
    TurnOutcome::refused(format!("the limit {name} stops new turns{used}"))
        .not_before(limit.resets_at.map(|at| at.saturating_mul(1000)))
}

/// What the services reach of the shared sessions a host holds.
pub(crate) struct Port {
    /// Nothing here is owned: a port outlives its host, in what the process reads stored secrets through, and the entries and
    /// the log both lead to the host's databases.
    pub(crate) local: alloc::sync::Weak<Local>,
    /// Where the host's limits are read, when it keeps a usage log.
    pub(crate) usage: Option<alloc::sync::Weak<crate::usage_log::UsageLog>>,
}

impl SessionPort for Port {
    fn status(&self, agent: Option<&str>, session: &str) -> SessionStatus {
        let way_in = self.local.upgrade();
        let Some((local, host)) = way_in
            .as_deref()
            .and_then(|local| Some((local, local.host()?)))
        else {
            return SessionStatus::at(Seat::Unkept);
        };
        if let Some(open) = host.hosted.find_open(agent, session) {
            return open.status();
        }
        let kept = match agent {
            Some(agent) => local.keeps(agent).unwrap_or(false),
            None => false,
        };
        SessionStatus::at(if kept { Seat::Closed } else { Seat::Unkept })
    }

    fn start_turn(&self, agent: Option<&str>, session: &str, turn: &Turn) -> TurnOutcome {
        let Some(host) = self.local.upgrade().and_then(|local| local.host()) else {
            return TurnOutcome::refused("the host is stopping");
        };
        let Some(open) = host.hosted.find_open(agent, session) else {
            return TurnOutcome::refused("the session is not open");
        };
        if let Some(rules) = self
            .usage
            .as_ref()
            .and_then(alloc::sync::Weak::upgrade)
            .and_then(|log| log.rules())
            && let Some((why, until)) = rules.holds_next_turn(session)
        {
            return TurnOutcome::refused(why).not_before(until.map(|at| at.saturating_mul(1000)));
        }
        open.hand_turn(&host.hosted.owner_client(&turn.service), turn)
    }

    fn open(&self, agent: &str, session: &str, folder: Option<&str>) -> Result<(), String> {
        let Some(local) = self.local.upgrade().filter(|local| local.host().is_some()) else {
            return Err("the host is stopping".to_owned());
        };
        if local.keeps(agent) != Some(true) {
            return Err(format!(
                "{agent} does not keep its sessions, so this one cannot be opened again by the host"
            ));
        }
        if local.running(agent, session) {
            return Ok(());
        }
        let link = local.open(agent).map_err(|error| error.to_string())?;
        let until = std::time::Instant::now() + OPEN_WITHIN;
        let result = (|| {
            let hello = Initialize {
                protocol: 1,
                capabilities: Nothing {},
                client: Who {
                    name: "canoa-service",
                    version: env!("CARGO_PKG_VERSION"),
                },
            };
            call(&link, 1, request(1, "initialize", hello), until)?;
            let load = Load {
                session,
                cwd: folder.unwrap_or("."),
                servers: [],
            };
            call(&link, 2, request(2, "session/load", load), until)
        })();
        // Dropping the link ends this connection; the session is shared and goes on without it.
        link.close();
        result
    }
}

/// Sends `message`, the request numbered `id`, and waits until `until` for what answers it; what else arrives is not looked at.
fn call(link: &Link, id: u64, message: Value, until: std::time::Instant) -> Result<(), String> {
    link.send(message.to_string().as_bytes())
        .map_err(|_| "the connection ended".to_owned())?;
    loop {
        let left = until.saturating_duration_since(std::time::Instant::now());
        if left.is_zero() {
            return Err("the session took too long to open".to_owned());
        }
        match link.receive(Some(left.min(Duration::from_millis(200)))) {
            Ok(Some(bytes)) => {
                let Ok(said) = serde_json::from_slice::<Said>(&bytes) else {
                    continue;
                };
                if said.method.is_none() && said.id.as_ref().and_then(Value::as_u64) == Some(id) {
                    return match said.error {
                        Some(error) => Err(error.message.unwrap_or_else(|| "an error".to_owned())),
                        None => Ok(()),
                    };
                }
            }
            Ok(None) | Err(crate::local::LinkError::Ended) => {
                return Err("the connection ended".to_owned());
            }
            Err(_) => {}
        }
    }
}

impl Hosted {
    /// The open session `session`, of `agent` when that is known.
    pub(super) fn find_open(&self, agent: Option<&str>, session: &str) -> Option<Arc<Session>> {
        self.lock()
            .iter()
            .find(|each| agent.is_none_or(|agent| each.entry == agent) && each.has_id(session))
            .cloned()
    }

    /// This host's own key as a client, which the turns the host hands are sent as.
    pub(super) fn owner_client(&self, service: &str) -> Client {
        self.asker(None).label(service)
    }
}
