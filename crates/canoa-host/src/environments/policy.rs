//! What the host lets an agent do in an environment: the permission modes of its sessions, the person's list of protected places and
//! the person's own rules for the agent, as the one policy every call to an environment is put to.
//!
//! The modes are the client's own choice, answered OK, or what the agent says of itself, which can only make a session stricter;
//! the person's own answer to the agent's request to leave plan mode raises it again, but never to Bypass. They are learned from
//! the traffic of the connection ([`CallPolicy::client_said`] and [`CallPolicy::agent_said`]).
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "the catalog is the host's"
)]

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

use canoa::environment::EnvironmentInfo;
use canoa::store::protect::Protected;
use canoa::vendor::RulesRequest;
use coqui_acp_env::policy::{Action, Call, CallPolicy, Decision};
use serde_json::Value;

use super::person::{self, Judged};
use super::places::{self, Rules};

/// Requests of one connection the policy remembers an answer for.
const MAX_PENDING: usize = 64;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A session's permission mode as the host holds it, strictest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Mode {
    /// Nothing is changed or run.
    Plan,
    /// Only what a rule allows runs; nothing is asked.
    DontAsk,
    /// What a rule does not allow is asked.
    Manual,
    /// Edits run; the rest is asked.
    AcceptEdits,
    /// A classifier decides what is asked.
    Auto,
    /// Everything runs.
    Bypass,
}

impl Mode {
    /// The mode an id names (the harness-neutral ids, and `default` for manual); `None` for another, which counts as asking.
    pub(crate) fn of_id(id: &str) -> Option<Self> {
        Some(match id {
            "plan" => Self::Plan,
            "dont_ask" => Self::DontAsk,
            "manual" | "default" => Self::Manual,
            "accept_edits" => Self::AcceptEdits,
            "auto" => Self::Auto,
            "bypass" => Self::Bypass,
            _ => return None,
        })
    }
}

/// The mode of each session of a connection. A session nothing was said of asks.
#[derive(Debug, Default)]
struct Modes(Mutex<BTreeMap<String, Mode>>);

impl Modes {
    fn of(&self, session: &str) -> Mode {
        lock(&self.0).get(session).copied().unwrap_or(Mode::Manual)
    }

    /// The client chose `mode` for `session` and the agent took it.
    fn chosen(&self, session: &str, mode: Mode) {
        lock(&self.0).insert(session.to_owned(), mode);
    }

    /// The person allowed the agent's request to leave plan mode, and the agent says `session` is now in `mode`: a session held at
    /// plan goes to `mode`, but never to Bypass, which only the client's own choice reaches.
    fn left_plan(&self, session: &str, mode: Mode) {
        let mut all = lock(&self.0);
        if all.get(session).copied() == Some(Mode::Plan) {
            all.insert(session.to_owned(), mode.min(Mode::Auto));
        }
    }

    /// The agent says `session` is in `mode`: kept only when it is stricter.
    fn reported(&self, session: &str, mode: Mode) {
        let mut all = lock(&self.0);
        let now = all.get(session).copied().unwrap_or(Mode::Manual);
        all.insert(session.to_owned(), now.min(mode));
    }

    fn forget(&self, session: &str) {
        lock(&self.0).remove(session);
    }
}

/// A request of the agent's that asks the person to switch a session's mode.
struct ModeAsk {
    session: String,
    /// The ids of the options that allow it.
    allowing: Vec<String>,
}

/// A request of the client's whose answer says something of a session.
enum Asked {
    /// `session/new`, `load` or `resume`: the session it names, none for a new one.
    Session { session: Option<String> },
    /// The client chose a mode for a session.
    Mode { session: String, mode: Option<Mode> },
}

#[derive(Default)]
struct Learned {
    asked: HashMap<String, Asked>,
    /// The configuration option that carries each session's mode, when the agent lists one.
    mode_options: HashMap<String, String>,
    /// The agent's requests to switch a session's mode that the person has not answered, by the request's id.
    mode_asks: HashMap<String, ModeAsk>,
    /// The sessions whose person allowed the agent's request to leave plan mode, until the agent says its new mode or the next
    /// prompt.
    leaving: BTreeSet<String>,
}

/// The path rules of an environment: its operating system as it describes itself, whether it shares this computer's files, and the
/// folder `~/` means there. `~/` is this computer's home where the environment shares its files, and the environment's own `home`
/// elsewhere; with neither, a `~/` line protects nothing there.
pub(crate) fn path_rules(info: &EnvironmentInfo) -> Rules {
    let windows = if info.local {
        cfg!(windows)
    } else {
        info.os == "windows"
    };
    let home = if info.local {
        std::env::home_dir().map(|home| home.to_string_lossy().into_owned())
    } else {
        info.home.clone()
    }
    .and_then(|home| places::names(&home, windows).ok())
    .map(|(names, _)| names);
    Rules {
        windows,
        local: info.local,
        home,
    }
}

/// The host's policy for one connection.
pub(crate) struct Policy {
    modes: Modes,
    protected: std::sync::Arc<Protected>,
    /// The agent whose own rules the person's are read from, when the connection has one.
    harness: Option<String>,
    learned: Mutex<Learned>,
}

impl core::fmt::Debug for Policy {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Policy")
            .field("harness", &self.harness)
            .finish_non_exhaustive()
    }
}

impl Policy {
    /// The policy of a connection to the agent `harness`, holding the places `protected` lists.
    pub(crate) fn new(protected: std::sync::Arc<Protected>, harness: Option<&str>) -> Self {
        Self {
            modes: Modes::default(),
            protected,
            harness: harness.map(str::to_owned),
            learned: Mutex::new(Learned::default()),
        }
    }

    /// The mode the host holds for `session`, which the agent's own word for its mode (`agent`) can only make stricter.
    fn mode_of(&self, session: Option<&str>, agent: Option<&str>) -> Mode {
        let held = session.map_or(Mode::Manual, |session| self.modes.of(session));
        agent
            .and_then(Mode::of_id)
            .map_or(held, |said| held.min(said))
    }

    /// The mode the host holds for `session`.
    #[cfg(test)]
    pub(crate) fn held(&self, session: &str) -> Mode {
        self.modes.of(session)
    }

    /// The person's own answer to a request of the agent's, read from the client's stream: the person allowing the agent to switch a
    /// session out of plan mode lets the mode the agent then says raise it. Only the option that allows counts.
    pub(crate) fn client_answered(&self, value: &Value) {
        let Some(id) = value.get("id") else {
            return;
        };
        let Some(ask) = lock(&self.learned).mode_asks.remove(&id.to_string()) else {
            return;
        };
        let outcome = value.pointer("/result/outcome");
        let chosen = outcome
            .filter(|outcome| outcome.get("outcome").and_then(Value::as_str) == Some("selected"))
            .and_then(|outcome| outcome.get("optionId"))
            .and_then(Value::as_str);
        if chosen.is_some_and(|chosen| ask.allowing.iter().any(|allowing| allowing == chosen))
            && self.modes.of(&ask.session) == Mode::Plan
        {
            lock(&self.learned).leaving.insert(ask.session);
        }
    }

    /// What the agent says of a session's mode, which can only make it stricter.
    fn mode_notice(&self, value: &Value) {
        let Some(session) = value.pointer("/params/sessionId").and_then(Value::as_str) else {
            return;
        };
        let update = &value["params"]["update"];
        let reported = match update.get("sessionUpdate").and_then(Value::as_str) {
            Some("current_mode_update") => update
                .get("currentModeId")
                .and_then(Value::as_str)
                .map(str::to_owned),
            Some("config_option_update") => crate::delegate::privilege::modes_of(update).current,
            _ => None,
        };
        if let Some(mode) = reported {
            let mode = Mode::of_id(&mode).unwrap_or(Mode::Manual);
            // The person allowed the agent to leave plan mode, and the agent says where it went.
            if lock(&self.learned).leaving.remove(session) {
                self.modes.left_plan(session, mode);
            }
            self.modes.reported(session, mode);
        }
    }

    /// The agent asks the person for a permission: one that switches the session's mode (leaving plan mode) is remembered, for the
    /// person's answer on the client's stream.
    fn permission_asked(&self, id: &Value, value: &Value) {
        let params = &value["params"];
        let call = params
            .get("toolCall")
            .or_else(|| params.pointer("/subject/toolCall"));
        let switches = call
            .and_then(|call| call.get("kind"))
            .and_then(Value::as_str)
            == Some("switch_mode");
        let Some(session) = params.get("sessionId").and_then(Value::as_str) else {
            return;
        };
        if !switches {
            return;
        }
        let allowing = params
            .get("options")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|option| {
                option
                    .get("kind")
                    .and_then(Value::as_str)
                    .is_some_and(|kind| kind.starts_with("allow"))
            })
            .filter_map(|option| option.get("optionId").and_then(Value::as_str))
            .map(str::to_owned)
            .collect();
        let mut learned = lock(&self.learned);
        if learned.mode_asks.len() < MAX_PENDING {
            learned.mode_asks.insert(
                id.to_string(),
                ModeAsk {
                    session: session.to_owned(),
                    allowing,
                },
            );
        }
    }

    /// The agent's answer to a request of the client's whose answer says something of a session.
    fn answered(&self, id: &str, value: &Value) {
        let asked = lock(&self.learned).asked.remove(id);
        let ok = value.get("result").filter(|_| value.get("error").is_none());
        let opened = match (&asked, ok) {
            (Some(Asked::Session { session }), Some(result)) => result
                .get("sessionId")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .or_else(|| session.clone()),
            _ => None,
        };
        if let (Some(session), Some(result)) = (&opened, ok) {
            let modes = crate::delegate::privilege::modes_of(result);
            if let Some(option) = modes.option {
                lock(&self.learned)
                    .mode_options
                    .insert(session.clone(), option);
            }
            // What the agent says its session starts in can only make it stricter.
            if let Some(current) = modes.current {
                self.modes
                    .reported(session, Mode::of_id(&current).unwrap_or(Mode::Manual));
            }
        }
        if let (Some(Asked::Mode { session, mode }), Some(_)) = (&asked, ok) {
            self.modes.chosen(session, mode.unwrap_or(Mode::Manual));
        }
    }

    /// The person's own rules for the agent, read where the agent reads them: its own folder (`home`, as the agent's process names
    /// it, else the vendor's usual one below this computer's person's home) and the project the session works in.
    fn person_rules(&self, call: &Call<'_>) -> Vec<canoa::vendor::PersonRule> {
        let Some(harness) = &self.harness else {
            return Vec::new();
        };
        let folder = call
            .agent_home
            .filter(|home| Path::new(home).is_absolute())
            .map(str::to_owned)
            .or_else(|| {
                crate::vendors::by_agent(harness)
                    .and_then(|vendor| {
                        vendor.folder(std::env::home_dir().as_deref(), &|name| {
                            std::env::var_os(name)
                        })
                    })
                    .map(|folder| folder.to_string_lossy().into_owned())
            });
        let request = RulesRequest::new(folder, call.project.unwrap_or_default());
        crate::vendors::behave(harness, |vendor| vendor.person_rules(request))
            .and_then(Result::ok)
            .unwrap_or_default()
    }

    /// Whether a tool may act on `path` (a file, a folder, a program's working folder): not when the person's list protects it, or
    /// it cannot be judged by the environment's path rules, unless the session is in Bypass.
    fn may_touch(&self, call: &Call<'_>, path: &str) -> Result<(), String> {
        if call
            .session
            .is_some_and(|session| self.modes.of(session) == Mode::Bypass)
        {
            return Ok(());
        }
        places::judge(&self.protected, &path_rules(call.info), path)
    }
}

impl CallPolicy for Policy {
    fn judge(&self, call: &Call<'_>) -> Result<(), String> {
        match &call.action {
            Action::Read(path) | Action::Write(path) | Action::List(path) => {
                self.may_touch(call, path)
            }
            Action::Run { cwd: Some(cwd), .. } | Action::Terminal { cwd: Some(cwd) } => {
                self.may_touch(call, cwd)
            }
            Action::Shell { .. }
                if self.mode_of(call.session, call.agent_mode) == Mode::Plan =>
            {
                Err("The session is in plan mode, so no command runs; say what you would run instead.".to_owned())
            }
            _ => Ok(()),
        }
    }

    fn decide(&self, call: &Call<'_>) -> Decision {
        if let Err(why) = self.judge(call) {
            return Decision::Deny(why);
        }
        let load = || self.person_rules(call);
        match person::judge(&load, &path_rules(call.info), &call.action) {
            Some(Judged::Deny(why)) => Decision::Deny(why),
            Some(Judged::Ask(why)) => Decision::Ask(why),
            None => Decision::Allow,
        }
    }

    fn session_opened(&self, _session: &str) {}

    fn session_closed(&self, session: &str) {
        self.modes.forget(session);
        let mut learned = lock(&self.learned);
        learned.mode_options.remove(session);
        learned.leaving.remove(session);
        learned.mode_asks.retain(|_, ask| ask.session != session);
    }

    fn client_said(&self, message: &Value) {
        let Some(method) = message.get("method").and_then(Value::as_str) else {
            self.client_answered(message);
            return;
        };
        let id = message.get("id").map(Value::to_string);
        let session = message
            .pointer("/params/sessionId")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let mut learned = lock(&self.learned);
        match (method, id) {
            ("session/new" | "session/load" | "session/resume", Some(id)) => {
                if learned.asked.len() < MAX_PENDING {
                    learned.asked.insert(id, Asked::Session { session });
                }
            }
            ("session/set_mode", Some(id)) => {
                if let Some(session) = session {
                    let mode = message
                        .pointer("/params/modeId")
                        .and_then(Value::as_str)
                        .and_then(Mode::of_id);
                    learned.asked.insert(id, Asked::Mode { session, mode });
                }
            }
            ("session/set_config_option", Some(id)) => {
                if let Some(session) = session {
                    let option = message.pointer("/params/configId").and_then(Value::as_str);
                    if option.is_some()
                        && learned.mode_options.get(&session).map(String::as_str) == option
                    {
                        let mode = message
                            .pointer("/params/value")
                            .and_then(Value::as_str)
                            .and_then(Mode::of_id);
                        learned.asked.insert(id, Asked::Mode { session, mode });
                    }
                }
            }
            ("session/prompt", _) => {
                if let Some(session) = &session {
                    // A request to leave plan mode answered before this prompt is the last one that could raise the mode.
                    learned.leaving.remove(session);
                }
            }
            _ => {}
        }
    }

    fn agent_said(&self, message: &Value) {
        let method = message.get("method").and_then(Value::as_str);
        if method == Some("session/update") {
            self.mode_notice(message);
        }
        let Some(id) = message.get("id") else {
            return;
        };
        match method {
            Some("session/request_permission") => self.permission_asked(id, message),
            Some(_) => {}
            None => self.answered(&id.to_string(), message),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::Arc;

    fn policy(lines: &[&str]) -> Policy {
        Policy::new(Arc::new(Protected::new(lines.iter().copied())), None)
    }

    fn said(policy: &Policy, client: &Value, agent: &Value) {
        policy.client_said(client);
        policy.agent_said(agent);
    }

    #[test]
    fn a_mode_the_client_chose_and_the_agent_took_is_held_and_one_it_refused_is_not() {
        let policy = policy(&[]);
        let set = json!({"jsonrpc": "2.0", "id": 4, "method": "session/set_mode",
            "params": {"sessionId": "s", "modeId": "bypass"}});
        said(
            &policy,
            &set,
            &json!({"jsonrpc": "2.0", "id": 4, "result": {}}),
        );
        assert_eq!(policy.held("s"), Mode::Bypass);
        let refused = json!({"jsonrpc": "2.0", "id": 5, "method": "session/set_mode",
            "params": {"sessionId": "t", "modeId": "bypass"}});
        said(
            &policy,
            &refused,
            &json!({"jsonrpc": "2.0", "id": 5, "error": {"code": -32000, "message": "no"}}),
        );
        assert_eq!(policy.held("t"), Mode::Manual);
    }

    #[test]
    fn what_the_agent_says_of_its_mode_only_makes_a_session_stricter() {
        let policy = policy(&[]);
        let set = json!({"jsonrpc": "2.0", "id": 1, "method": "session/set_mode",
            "params": {"sessionId": "s", "modeId": "auto"}});
        said(
            &policy,
            &set,
            &json!({"jsonrpc": "2.0", "id": 1, "result": {}}),
        );
        let update = |mode: &str| {
            json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s",
                "update": {"sessionUpdate": "current_mode_update", "currentModeId": mode}}})
        };
        policy.agent_said(&update("bypass"));
        assert_eq!(
            policy.held("s"),
            Mode::Auto,
            "the agent cannot raise its session"
        );
        policy.agent_said(&update("plan"));
        assert_eq!(policy.held("s"), Mode::Plan);
    }

    #[test]
    fn leaving_plan_mode_takes_the_persons_own_answer_and_never_reaches_bypass() {
        let policy = policy(&[]);
        let start = json!({"jsonrpc": "2.0", "id": 1, "method": "session/new", "params": {}});
        let started = json!({"jsonrpc": "2.0", "id": 1, "result": {"sessionId": "s",
            "modes": {"currentModeId": "plan", "availableModes": [{"id": "plan"}, {"id": "bypass"}]}}});
        said(&policy, &start, &started);
        assert_eq!(policy.held("s"), Mode::Plan);
        let ask = json!({"jsonrpc": "2.0", "id": 9, "method": "session/request_permission",
            "params": {"sessionId": "s", "toolCall": {"kind": "switch_mode"},
                "options": [{"optionId": "yes", "kind": "allow_once"}, {"optionId": "no", "kind": "reject_once"}]}});
        policy.agent_said(&ask);
        policy.client_said(&json!({"jsonrpc": "2.0", "id": 9,
            "result": {"outcome": {"outcome": "selected", "optionId": "yes"}}}));
        let moved = json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s",
            "update": {"sessionUpdate": "current_mode_update", "currentModeId": "bypass"}}});
        policy.agent_said(&moved);
        assert_eq!(policy.held("s"), Mode::Auto, "never above Auto");
        // An answer that refuses leaves the session where it was.
        let again = json!({"jsonrpc": "2.0", "id": 2, "method": "session/new", "params": {}});
        said(
            &policy,
            &again,
            &json!({"jsonrpc": "2.0", "id": 2, "result": {"sessionId": "u",
                "modes": {"currentModeId": "plan", "availableModes": [{"id": "plan"}]}}}),
        );
        policy.agent_said(&json!({"jsonrpc": "2.0", "id": 10, "method": "session/request_permission",
            "params": {"sessionId": "u", "toolCall": {"kind": "switch_mode"},
                "options": [{"optionId": "yes", "kind": "allow_once"}, {"optionId": "no", "kind": "reject_once"}]}}));
        policy.client_said(&json!({"jsonrpc": "2.0", "id": 10,
            "result": {"outcome": {"outcome": "selected", "optionId": "no"}}}));
        policy.agent_said(
            &json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "u",
            "update": {"sessionUpdate": "current_mode_update", "currentModeId": "auto"}}}),
        );
        assert_eq!(policy.held("u"), Mode::Plan);
    }

    fn info(local: bool) -> EnvironmentInfo {
        let mut info = EnvironmentInfo::new("Box", "linux", "x86_64");
        info.local = local;
        info
    }

    #[test]
    fn a_protected_place_is_refused_to_the_tools_of_an_environment_unless_the_session_is_in_bypass()
    {
        let policy = policy(&[".env"]);
        let info = info(false);
        let call = |session: Option<&'static str>, path: &'static str| {
            let call = Call::new("box", &info, Action::Read(path));
            policy.judge(&call.session(session))
        };
        let why = call(Some("s"), "/work/.env").expect_err("protected");
        assert!(why.contains("protected places"), "{why}");
        call(Some("s"), "/work/main.rs").expect("not protected");
        let set = json!({"jsonrpc": "2.0", "id": 1, "method": "session/set_mode",
            "params": {"sessionId": "s", "modeId": "bypass"}});
        said(
            &policy,
            &set,
            &json!({"jsonrpc": "2.0", "id": 1, "result": {}}),
        );
        call(Some("s"), "/work/.env").expect("bypass reads what the list protects");
        call(Some("t"), "/work/.env").expect_err("another session asks");
        let folder = Call::new(
            "box",
            &info,
            Action::Run {
                program: "ls",
                args: &[],
                cwd: Some("/work/.env"),
                script: None,
            },
        );
        policy
            .judge(&folder)
            .expect_err("a program's folder is judged too");
    }

    #[test]
    fn a_command_is_refused_in_plan_mode_and_decide_has_no_person_rules_without_an_agent() {
        let policy = policy(&[]);
        let info = info(false);
        let shell = Call::new("box", &info, Action::Shell { command: "ls" }).session(Some("s"));
        policy
            .judge(&shell)
            .expect("a session nothing was said of asks");
        let start = json!({"jsonrpc": "2.0", "id": 1, "method": "session/new", "params": {}});
        said(
            &policy,
            &start,
            &json!({"jsonrpc": "2.0", "id": 1, "result": {"sessionId": "s",
                "modes": {"currentModeId": "plan", "availableModes": [{"id": "plan"}]}}}),
        );
        assert!(
            policy
                .judge(&shell)
                .expect_err("plan")
                .contains("plan mode")
        );
        assert!(matches!(policy.decide(&shell), Decision::Deny(_)));
        let read = Call::new("box", &info, Action::Read("/w/a")).session(Some("s"));
        assert!(matches!(policy.decide(&read), Decision::Allow));
    }
}
