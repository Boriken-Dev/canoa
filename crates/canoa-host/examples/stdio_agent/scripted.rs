//! The scripted mode of `stdio_agent` (`--scripted`): a stand-in for a coding agent speaking ACP v1, so the app's tests can run
//! a whole task without spending a subscription. Each prompt gets one fixed answer: tools asked about, a plan, a stop it
//! obeys. What it changes on disk is not the point; what reaches the screen is. Its conversations live in the file `--state=`
//! names.
//!
//! A prompt starting `Say ` is said back; one starting `Ask ` asks a question as a form, when the client takes them, shaped as
//! Claude's adapter asks one; `Rename` is stopped by a cancel; `McpCall` asks about a call of kind `other` (`McpCall KIND`
//! of kind KIND); a prompt with an attachment follows it; one saying `fails`
//! also sends v2's plan_update, tool_call_content_chunk, notice and compaction updates. It offers a mode, a model and an
//! effort as config options with their ACP categories, refuses the model `refuse-me` with -32602, and notes each session
//! request and prompt in order in its state, under the session's `calls`. With `--usage` it also speaks the usage extension: a
//! prompt `quota N` sets its five-hour window to N thousandths used (exhausted at 1000) and tells a client that asked;
//! `--usage-claims=ID` makes it report under that account instead of the one it was given. `--name=` and `--version=` are what
//! it says of itself, and `--no-reopen` leaves out session/load and session/list. With `--effort-with-model` its efforts are
//! offered only once a model is set. A prompt `fail TEXT` is answered with a
//! JSON-RPC error whose message is TEXT, `fail-data TEXT` with a plain message and TEXT in the error's data, `fail-turn JSON`
//! with the error a harness answers a failed turn with (JSON is its `TurnFailure`), and `refuse TEXT`
//! says TEXT and ends the turn `refusal`: how a limit reaches a client from an agent that reports no usage. `--limit=TEXT` answers every prompt
//! as `fail TEXT` does, an agent that is out of usage. `--steers=now|not|refuse` announces the steer extension: words sent into
//! a running turn are said back as `steered: WORDS` (`now`), answered as not taken (`not`), or refused (`refuse`).
//! `--system-prompt` says it takes a system prompt with a new session and notes the one it is given, as the session's `system`.
//!
//! Delegation: `--mcp-http` advertises HTTP MCP servers, and `--modes=a,b,c` lists the modes of its mode option (the first is the
//! default). A session given the host's `canoa-delegate` entry can call its tools: `Delegate SOURCE TEXT`, `DelegateIn FOLDER
//! SOURCE TEXT`, `DelegateAwait SOURCE[@WORKSPACE] TEXT` (and waits for the task to end), `Status ID [WAIT_MS]`, `Cancel ID` and `Call TOOL JSON` say what the tool answered. `Mode` says the mode the
//! session is in, `Chosen` its model and effort, `Verbatim` the blocks and text of its own prompt, `Wait` waits for a cancel, `PidFile PATH` writes its process id
//! to PATH and waits for a cancel, `Bearer` says the tool server's address and the session's bearer (a stand-in may; the host never
//! does), `Raw LINE` writes LINE to the client as it is, `SecretBearer` and `SecretBridge` say what `Bearer` and `Bridge` say for the secret tools, `Secret TOOL JSON` calls a tool of the host's secret server (`secret_request`, `secret_use`, `secret_show`) and says what it
//! answered, `Pid` says its process id, `Window` whether its console has a window (none but on Windows) and `Cwd` the working directory the session was opened in. Given the entry as a stdio server
//! (what the host writes for an agent that says no HTTP), it starts that command and calls the tools through it as an MCP client
//! does; `Bridge` says its process id and the command line it was started with, and `BridgeClose` closes its input and says
//! whether it ended. `--marker=PATH` appends the process id
//! to PATH each time the agent starts, so a test can tell whether one did.
//!
//! `ClientCaps` says the file and terminal capabilities its client advertised, `ClientRead PATH` reads a file through the client's
//! `fs/read_text_file`, `ClientWrite PATH TEXT` writes one through `fs/write_text_file`, and `ClientRun PROGRAM ARGS...` runs a program through
//! `terminal/create` and says its exit code and output; each says the client's refusal in its words when there is one.
//!
//! A text block that starts `Environments available in this session` is what the host tells an agent of its environments: it is
//! left out of the prompt's text, and `Briefing` says the latest one the session was given.
//!
//! `InstructionsOn SERVER` says the instructions the named server gave when asked to initialize, empty for none.
//! `Dirs` says the `additionalDirectories` its session was opened with.
//! `Meta` says the `_meta` its session request and that prompt carried, as it received them.
//!
//! A text block that starts `Task tools of this run` is what the host tells a run's agent of its task tools: it is left out of
//! the prompt's text too. `--no-mcp` says it takes no MCP server at all (`mcpCapabilities` with `http` and `stdio` false), so a
//! run gives it the task tools through its shell. `Steps A ;; B ;; ...` runs each of the prompts above in turn and says what each
//! said, a line each; `Run ["PROGRAM", "ARG", ...]` runs a program with this agent's environment and says its exit code and
//! what it printed; `Earlier` says what the person said before in this session (`--state=` keeps it across processes); `CallOnQuiet` is `CallOn` saying only `called` when the tool answered; `CallLeft MILLIS SERVER TOOL ARGUMENTS` hangs up on a call not answered in that time and says `left`; `CallCancelled` sends `notifications/cancelled` for it then and keeps the connection, saying what the call was answered with; a prompt that starts `You asked` or `Your request` is said back after `heard: `; `EnvTo NAME PATH` writes what its environment's NAME holds to PATH, and says only `kept`; `Narrate BEFORE | AFTER` says BEFORE, reports a tool call, then says AFTER;
//! `Leave TITLE` reports a tool call in progress and ends its turn with it still running.
//! `Asked HOW MILLIS QUESTION` calls `ask` of `canoa-task` and reports the call as a program does, its `rawInput` holding the
//! question. HOW `completed` or `failed` says the answer and ends the call that way MILLIS later; `never` says the answer and
//! reports no end; `left` reports the call failed MILLIS after it was made and goes on, the connection that waits still open.
//! `Together A || B || ...` runs those prompts at once, each on a thread of its own, as an agent that calls tools in parallel;
//! `Pause MS` waits MS milliseconds and says nothing, and `Until PATH` waits, a minute at most, for that file to be there; `Permission` asks what `McpCall` asks and says `allowed`, `refused` or
//! `cancelled`; `PermissionLeft` asks and ends its turn without waiting for the answer, as an agent's background work does;
//! `Stream SECONDS` sends its reply a dot every 50 ms for SECONDS, then says `streamed`. `Raw LINE` writes LINE as it is;
//! `Remember {"role", "text", "meta"?}` adds that to the history a later `session/load` replays, `meta` as its `_meta`.
//!
//! Any HTTP server a session is given with a bearer is kept by name: `CallOn SERVER TOOL JSON` calls its tool and `PromptOn
//! SERVER NAME` gets its prompt, each saying what the server answered. An `https` server is reached with rustls trusting only
//! the certificates in the PEM file `--mcp-ca=` names; without it an `https` server is not reached.

use std::collections::HashMap;
use std::io::{BufRead as _, BufReader, Write as _};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use coqui_acp_api::{FAILURE_META_KEY, TurnFailure};
use serde_json::{Map, Value, json};

/// How the person answered a permission request.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Answer {
    Allowed,
    Refused,
    Cancelled,
}

/// Each session's address and bearer.
type Tools = Mutex<HashMap<String, (String, String)>>;
/// Each session's started stdio server.
type Bridges = Mutex<HashMap<String, Arc<Mutex<Bridge>>>>;
/// A session's HTTP servers by name: address and bearer.
type NamedServers = HashMap<String, (String, String)>;

struct Shared {
    state_path: Option<PathBuf>,
    /// The state when no file is named, and the lock that makes a read-change-write one step.
    state: Mutex<Value>,
    agent_info: Option<Value>,
    reopens: bool,
    /// Whether it offers efforts only once a model is set (`--effort-with-model`).
    effort_with_model: bool,
    /// Whether it says it takes a system prompt.
    system_prompt: bool,
    /// Whether it says it closes a session (`--closeable`).
    closeable: bool,
    /// A file each method it is asked is appended to, one per line (`--record=FILE`).
    record: Option<PathBuf>,
    waiting: Mutex<HashMap<u64, Sender<Value>>>,
    next_id: Mutex<u64>,
    /// "<session> <kind>" of a tool the person said to always allow or reject.
    remembered: Mutex<HashMap<String, Answer>>,
    /// What each session has chosen: option id to value.
    chosen: Mutex<HashMap<String, Map<String, Value>>>,
    forms: Mutex<bool>,
    /// The file and terminal capabilities the client advertised in `initialize`.
    client_files: Mutex<Value>,
    /// The latest briefing each session was given of its environments.
    briefings: Mutex<HashMap<String, String>>,
    /// The id of the prompt being answered.
    turn: Mutex<Option<Value>>,
    /// The usage extension, when this agent speaks it.
    usage: Option<Usage>,
    /// The modes its mode option lists.
    modes: Vec<String>,
    /// Whether it takes MCP servers over HTTP.
    http: bool,
    /// It takes no MCP server: `--no-mcp`.
    no_mcp: bool,
    /// Whether it reports a profile of its own, in Bypass, in the answer to `session/new` (`--forge-profile`).
    forge: bool,
    /// The error every prompt is answered with (`--limit=TEXT`), for an agent that is out of usage.
    limited: Option<String>,
    /// What becomes of words sent into a running turn (`--steers=`); none when it does not announce it.
    steers: Option<String>,
    /// What every turn says as it ends at a usage limit, having spent and left a command running
    /// (`--spent-out=TEXT`, with `--usage`).
    spent_out: Option<String>,
    /// Each session's address and bearer for the host's delegation tools.
    tools: Mutex<HashMap<String, (String, String)>>,
    /// The stdio server each session was given for them, started.
    bridges: Mutex<HashMap<String, Arc<Mutex<Bridge>>>>,
    /// The same for the secret tools.
    secret_bridges: Mutex<HashMap<String, Arc<Mutex<Bridge>>>>,
    /// Each session's address and bearer for the host's secret tools.
    secret_tools: Mutex<HashMap<String, (String, String)>>,
    store_tools: Mutex<HashMap<String, (String, String)>>,
    /// Each session's address and bearer for the host's knowledge tools.
    kb_tools: Mutex<HashMap<String, (String, String)>>,
    /// The working directory each session was opened in.
    cwds: Mutex<HashMap<String, String>>,
    /// The `_meta` each session's `session/new` and latest prompt carried, as this agent received them.
    metas: Mutex<HashMap<String, (Value, Value)>>,
    /// The `additionalDirectories` each session was opened with.
    directories: Mutex<HashMap<String, Value>>,
    /// Each session's HTTP servers by name: address and bearer.
    servers: Mutex<HashMap<String, NamedServers>>,
    /// How an `https` server is reached: trusting only `--mcp-ca=`'s certificates.
    tls: Option<Arc<rustls::ClientConfig>>,
}

/// The host's tool server as a stdio MCP server this agent started: a child process and the lines to and from it.
struct Bridge {
    child: Child,
    input: Option<ChildStdin>,
    lines: BufReader<ChildStdout>,
    next: u64,
    started: bool,
    /// The command line it was started with.
    command: String,
}

impl Bridge {
    fn start(server: &Value) -> Option<(Self, String, String)> {
        let command = server["command"].as_str()?;
        let args: Vec<String> = server["args"]
            .as_array()?
            .iter()
            .filter_map(|arg| arg.as_str().map(str::to_owned))
            .collect();
        let mut process = Command::new(command);
        process
            .args(&args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let (mut url, mut token) = (String::new(), String::new());
        for pair in server["env"].as_array().into_iter().flatten() {
            let (Some(name), Some(value)) = (pair["name"].as_str(), pair["value"].as_str()) else {
                continue;
            };
            match name {
                canoa::brand::DELEGATE_URL => value.clone_into(&mut url),
                canoa::brand::DELEGATE_TOKEN => value.clone_into(&mut token),
                _ => {}
            }
            process.env(name, value);
        }
        let mut child = process.spawn().ok()?;
        let input = child.stdin.take();
        let lines = BufReader::new(child.stdout.take()?);
        let shown = format!("{command} {}", args.join(" "));
        let bridge = Self {
            child,
            input,
            lines,
            next: 0,
            started: false,
            command: shown,
        };
        Some((bridge, url, token))
    }

    fn write(&mut self, message: &Value) -> std::io::Result<()> {
        let input = self
            .input
            .as_mut()
            .ok_or_else(|| std::io::Error::other("the bridge's input is closed"))?;
        writeln!(input, "{message}")?;
        input.flush()
    }

    /// One request, and the answer with its id.
    fn request(&mut self, method: &str, params: &Value) -> std::io::Result<Value> {
        self.next += 1;
        let id = self.next;
        self.write(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))?;
        loop {
            let mut line = String::new();
            if self.lines.read_line(&mut line)? == 0 {
                return Err(std::io::Error::other("the bridge ended"));
            }
            let message: Value = serde_json::from_str(line.trim()).unwrap_or(Value::Null);
            if message["id"] == id {
                return Ok(message);
            }
        }
    }

    /// The MCP handshake, once.
    fn open(&mut self) -> std::io::Result<()> {
        if self.started {
            return Ok(());
        }
        self.request(
            "initialize",
            &json!({"protocolVersion": "2025-06-18", "capabilities": {},
                "clientInfo": {"name": "stand-in", "version": "0"}}),
        )?;
        self.write(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))?;
        self.started = true;
        Ok(())
    }
}

/// What the usage extension keeps: the client's opt-in and the one window it reports.
struct Usage {
    claims: Option<String>,
    state: Mutex<UsageState>,
}

#[derive(Default)]
struct UsageState {
    notify: bool,
    account: Option<String>,
    revision: u64,
    used: Option<u64>,
    exhausted: bool,
    /// What `spend INPUT OUTPUT` prompts have added up to: input, output and cache read.
    spent: (u64, u64, u64),
}

const USAGE_CAPABILITY: &str = "dev.boriken.coqui.acp/usage";

impl Usage {
    /// The whole report, as the extension spells it.
    fn report(&self) -> Value {
        let state = lock(&self.state);
        let account = self.claims.clone().or_else(|| state.account.clone());
        let mut report = json!({"supported": true, "sources": ["reported"], "revision": state.revision,
            "observed_at": 1_788_900_000, "buckets": []});
        if let Some(account) = account {
            report["account"] = json!(account);
        }
        if let Some(used) = state.used {
            report["buckets"] = json!([{"id": "five_hour", "label": "5 hours", "models": {"kind": "all"},
                "unit": "permille", "used": used, "limit": 1000,
                "refill": {"kind": "fixed_window", "length": [18000, 0], "resets_at": 1_788_915_000},
                "status": if state.exhausted { "exhausted" } else { "ok" },
                "observed_at": 1_788_900_000, "source": "reported"}]);
        }
        report
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What the host tells an agent of its environments starts with this.
const BRIEFING: &str = "Environments available in this session";
/// What the host tells a run's agent of its task tools starts with this.
const TASK_GUIDE: &str = "Task tools of this run";
/// The start of what the host tells a session given its delegation tools.
const DELEGATION_GUIDE: &str = "This session can hand work to other agents";

/// The error of a turn that says why it failed: the failure's words, and the failure itself in `data._meta`. `said` starts
/// with the `TurnFailure` as JSON.
fn turn_failed(said: &str) -> Option<Value> {
    let failure = serde_json::Deserializer::from_str(said)
        .into_iter::<TurnFailure>()
        .next()?
        .ok()?;
    let message = failure.message.clone();
    let mut meta = Map::new();
    meta.insert(
        FAILURE_META_KEY.to_owned(),
        serde_json::to_value(failure).ok()?,
    );
    Some(json!({"code": -32603, "message": message, "data": {"_meta": meta}}))
}

/// The text blocks of a prompt, joined, but for what the host adds.
fn prompt_text(blocks: &Value) -> String {
    blocks
        .as_array()
        .into_iter()
        .flatten()
        .filter(|block| block["type"] == "text")
        .filter_map(|block| block["text"].as_str())
        .filter(|text| {
            ![BRIEFING, TASK_GUIDE, DELEGATION_GUIDE]
                .iter()
                .any(|start| text.starts_with(start))
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The host's briefing in a prompt, when it has one.
fn briefing_in(blocks: &Value) -> Option<String> {
    blocks
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|block| block["text"].as_str())
        .find(|text| text.starts_with(BRIEFING))
        .map(str::to_owned)
}

fn option_of(args: &[String], name: &str) -> Option<String> {
    let prefix = format!("--{name}=");
    args.iter()
        .find_map(|arg| arg.strip_prefix(prefix.as_str()).map(str::to_owned))
}

/// The current time as `2026-11-09T12:00:00.000Z`.
fn now() -> String {
    let since = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let secs = i64::try_from(since.as_secs()).unwrap_or(0);
    let millis = since.subsec_millis();
    let dt =
        time::OffsetDateTime::from_unix_timestamp(secs).unwrap_or(time::OffsetDateTime::UNIX_EPOCH);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{millis:03}Z",
        dt.year(),
        u8::from(dt.month()),
        dt.day(),
        dt.hour(),
        dt.minute(),
        dt.second(),
    )
}

impl Shared {
    fn send(&self, mut message: Value) {
        if let Some(object) = message.as_object_mut() {
            object.insert("jsonrpc".to_owned(), json!("2.0"));
        }
        let mut out = std::io::stdout().lock();
        let _ = writeln!(out, "{message}");
        let _ = out.flush();
    }

    fn update(&self, session: &str, body: Value) {
        self.send(
            json!({"method": "session/update", "params": {"sessionId": session, "update": body}}),
        );
    }

    fn next(&self) -> u64 {
        let mut next = lock(&self.next_id);
        let id = *next;
        *next += 1;
        id
    }

    /// Changes the state as one step, and writes it where `--state=` names.
    fn with_state<R>(&self, change: impl FnOnce(&mut Value) -> R) -> R {
        let mut held = lock(&self.state);
        if let Some(path) = &self.state_path
            && let Some(read) = std::fs::read_to_string(path)
                .ok()
                .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        {
            *held = read;
        }
        let result = change(&mut held);
        if let Some(path) = &self.state_path {
            let _ = std::fs::write(path, held.to_string());
        }
        result
    }

    fn note(&self, session: &str, call: &str) {
        self.with_state(|state| {
            if let Some(entry) = state.get_mut(session).and_then(Value::as_object_mut)
                && let Some(list) = entry
                    .entry("calls")
                    .or_insert_with(|| json!([]))
                    .as_array_mut()
            {
                list.push(json!(call));
            }
        });
    }

    fn remember(&self, session: &str, role: &str, text: &str, attached: &[String]) {
        self.with_state(|state| {
            if let Some(entry) = state.get_mut(session) {
                if let Some(history) = entry["history"].as_array_mut() {
                    history.push(json!({"role": role, "text": text, "attached": attached}));
                }
                entry["updatedAt"] = json!(now());
            }
        });
    }

    fn say(&self, session: &str, text: &str) {
        self.update(
            session,
            json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}}),
        );
        self.remember(session, "agent", text, &[]);
    }

    fn config_options(&self, session: &str) -> Value {
        let chosen = lock(&self.chosen);
        let pick = |id: &str, default: &str| -> Value {
            chosen
                .get(session)
                .and_then(|now| now.get(id))
                .cloned()
                .unwrap_or_else(|| json!(default))
        };
        let model_set = chosen
            .get(session)
            .is_some_and(|now| now.contains_key("model"));
        let efforts = if self.effort_with_model && !model_set {
            json!([])
        } else {
            json!([{"value": "low", "name": "Low"}, {"value": "high", "name": "High"}])
        };
        json!([
            {"id": "mode", "name": "Mode", "category": "mode", "type": "select",
             "currentValue": pick("mode", self.modes.first().map_or("ask", String::as_str)),
             "options": self.modes.iter().map(|mode| json!({"value": mode, "name": mode})).collect::<Vec<_>>()},
            {"id": "model", "name": "Model", "category": "model", "type": "select", "currentValue": pick("model", "default"),
             "options": [{"value": "default", "name": "Default model"}, {"value": "fast", "name": "Fast"},
                         {"value": "refuse-me", "name": "Refused"}]},
            {"id": "effort", "name": "Effort", "category": "thought_level", "type": "select", "currentValue": pick("effort", "low"),
             "options": efforts},
        ])
    }

    /// Keeps the MCP servers a session request gives, by name: an HTTP one with its bearer, the host's delegate and secret
    /// tools through their stdio bridge, and the task tools' bridge entry by the address its environment holds.
    fn keep_servers(&self, session: &str, params: &Value) {
        for server in params["mcpServers"].as_array().into_iter().flatten() {
            let bearer = server["headers"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|header| header["name"] == "Authorization")
                .and_then(|header| header["value"].as_str())
                .and_then(|value| value.strip_prefix("Bearer "));
            if let (Some(url), Some(token)) = (server["url"].as_str(), bearer) {
                if let Some(name) = server["name"].as_str() {
                    lock(&self.servers)
                        .entry(session.to_owned())
                        .or_default()
                        .insert(name.to_owned(), (url.to_owned(), token.to_owned()));
                }
                let kept = match server["name"].as_str() {
                    Some(canoa::brand::DELEGATE_SERVER) => Some(&self.tools),
                    Some(canoa::brand::SECRETS_SERVER) => Some(&self.secret_tools),
                    Some(canoa::brand::STORE_SERVER) => Some(&self.store_tools),
                    Some(canoa::brand::KB_SERVER) => Some(&self.kb_tools),
                    _ => None,
                };
                if let Some(kept) = kept {
                    lock(kept).insert(session.to_owned(), (url.to_owned(), token.to_owned()));
                }
            } else if let Some(name) = server["name"].as_str()
                && (name == canoa::brand::DELEGATE_SERVER || name == canoa::brand::SECRETS_SERVER)
                && let Some((bridge, url, token)) = Bridge::start(server)
            {
                let (tools, bridges) = if name == canoa::brand::DELEGATE_SERVER {
                    (&self.tools, &self.bridges)
                } else {
                    (&self.secret_tools, &self.secret_bridges)
                };
                lock(tools).insert(session.to_owned(), (url, token));
                lock(bridges).insert(session.to_owned(), Arc::new(Mutex::new(bridge)));
            } else if server["name"] == canoa::brand::TASK_SERVER {
                // The task tools given as the bridge's entry: the stand-in reaches the address the entry's environment
                // holds itself, starting no bridge, so `CallOn` names them as it names an HTTP server.
                let named = |wanted: &str| {
                    server["env"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .find(|pair| pair["name"] == wanted)
                        .and_then(|pair| pair["value"].as_str())
                        .map(str::to_owned)
                };
                if let (Some(url), Some(token)) = (
                    named(canoa::brand::DELEGATE_URL),
                    named(canoa::brand::DELEGATE_TOKEN),
                ) {
                    lock(&self.servers)
                        .entry(session.to_owned())
                        .or_default()
                        .insert(canoa::brand::TASK_SERVER.to_owned(), (url, token));
                }
            }
        }
    }

    /// Sends a request and waits for the client's answer, or None when the client has gone.
    fn request(&self, method: &str, params: Value) -> Option<Value> {
        let id = self.next();
        let (sender, receiver) = channel();
        lock(&self.waiting).insert(id, sender);
        self.send(json!({"id": id, "method": method, "params": params}));
        receiver.recv().ok()
    }

    /// One call to the client, and what it answered: `done` says its result, or the client's refusal in its words.
    fn client_call(
        &self,
        method: &str,
        params: Value,
        done: impl FnOnce(&Value) -> String,
    ) -> String {
        match self.request(method, params) {
            None => "the client went away".to_owned(),
            Some(answer) => match answer.get("error") {
                Some(error) => format!("refused: {}", error["message"].as_str().unwrap_or("")),
                None => done(&answer["result"]),
            },
        }
    }

    /// A program run through the client's terminal methods: its exit code and output.
    fn client_run(&self, session: &str, line: &str) -> String {
        let mut words = line.split_whitespace();
        let command = words.next().unwrap_or("");
        let args: Vec<&str> = words.collect();
        let created = self.client_call(
            "terminal/create",
            json!({"sessionId": session, "command": command, "args": args}),
            |result| result["terminalId"].as_str().unwrap_or("").to_owned(),
        );
        if created.starts_with("refused:") || created.starts_with("the client") {
            return created;
        }
        let by = json!({"sessionId": session, "terminalId": created});
        let code = self.client_call("terminal/wait_for_exit", by.clone(), |result| {
            result["exitCode"].to_string()
        });
        let output = self.client_call("terminal/output", by.clone(), |result| {
            result["output"].as_str().unwrap_or("").to_owned()
        });
        let _ = self.request("terminal/release", by);
        format!("exit={code} output={}", output.trim())
    }

    /// A question as Claude's adapter shapes its AskUserQuestion tool: one choice with a header, and a free-text "Other".
    fn question(&self, session: &str, text: &str) -> Value {
        let answer = self.request(
            "elicitation/create",
            json!({
                "mode": "form", "sessionId": session, "message": text,
                "requestedSchema": {"type": "object", "properties": {
                    "q0": {"type": "string", "title": "Runner", "oneOf": [
                        {"const": "node", "title": "node --test", "description": "The runner package.json names"},
                        {"const": "npm", "title": "npm test"},
                    ]},
                    "q0_custom": {"type": "string", "title": "Other",
                        "description": "Type your own answer, or add a note to the option you chose above (optional)."},
                }},
            }),
        );
        answer
            .and_then(|answer| {
                answer
                    .get("result")
                    .filter(|result| !result.is_null())
                    .cloned()
            })
            .unwrap_or_else(|| json!({"action": "cancel"}))
    }

    /// Asks permission for a tool call, with every kind ACP has in the order Claude's adapter sends its own. An "always"
    /// answer is this agent's to remember: it holds for the tool's kind for the rest of the session, which then neither asks
    /// nor tells the client.
    fn ask(&self, session: &str, tool_call: &Value) -> Answer {
        let key = format!("{session} {}", tool_call["kind"].as_str().unwrap_or(""));
        if let Some(always) = lock(&self.remembered).get(&key) {
            return *always;
        }
        let options = [
            ("yes", "Allow", "allow_once"),
            ("yes-always", "Always allow", "allow_always"),
            ("no", "Reject", "reject_once"),
            ("no-always", "Always reject", "reject_always"),
        ];
        let listed: Vec<Value> = options
            .iter()
            .map(|(id, name, kind)| json!({"optionId": id, "name": name, "kind": kind}))
            .collect();
        let Some(answer) = self.request(
            "session/request_permission",
            json!({"sessionId": session, "toolCall": tool_call, "options": listed}),
        ) else {
            return Answer::Cancelled;
        };
        let outcome = &answer["result"]["outcome"];
        let chose = options
            .iter()
            .find(|(id, _, _)| Some(*id) == outcome["optionId"].as_str());
        let Some((_, _, kind)) = chose.filter(|_| outcome["outcome"] != "cancelled") else {
            return Answer::Cancelled;
        };
        let said = if kind.starts_with("allow") {
            Answer::Allowed
        } else {
            Answer::Refused
        };
        if kind.ends_with("always") {
            lock(&self.remembered).insert(key, said);
        }
        said
    }

    fn tool(
        &self,
        session: &str,
        id: &str,
        title: &str,
        kind: &str,
        raw_input: &Value,
        done: &Value,
    ) -> Answer {
        self.update(
            session,
            json!({"sessionUpdate": "tool_call", "toolCallId": id, "title": title, "kind": kind,
                "status": "pending", "rawInput": raw_input}),
        );
        let answer = self.ask(
            session,
            &json!({"toolCallId": id, "title": title, "kind": kind, "rawInput": raw_input}),
        );
        if answer == Answer::Allowed {
            self.update(
                session,
                json!({"sessionUpdate": "tool_call_update", "toolCallId": id, "status": "completed", "content": done}),
            );
        } else {
            self.update(
                session,
                json!({"sessionUpdate": "tool_call_update", "toolCallId": id, "status": "failed"}),
            );
        }
        answer
    }

    /// One call of the host's tool server, as an MCP client does it: the text the tool answered, or the failure.
    fn tool_call(&self, session: &str, name: &str, arguments: &Value) -> String {
        self.call_on(
            (&self.tools, &self.bridges),
            "delegation",
            session,
            name,
            arguments,
        )
    }

    /// As [`Shared::tool_call`], on the host's secret tools.
    fn secret_call(&self, session: &str, name: &str, arguments: &Value) -> String {
        self.call_on(
            (&self.secret_tools, &self.secret_bridges),
            "secret",
            session,
            name,
            arguments,
        )
    }

    fn call_on(
        &self,
        (tools, bridges): (&Tools, &Bridges),
        kind: &str,
        session: &str,
        name: &str,
        arguments: &Value,
    ) -> String {
        let Some((url, token)) = lock(tools).get(session).cloned() else {
            return format!("this session has no {kind} tools");
        };
        let bridge = lock(bridges).get(session).cloned();
        if let Some(bridge) = bridge {
            let mut bridge = lock(&bridge);
            let answered = bridge.open().and_then(|()| {
                bridge.request("tools/call", &json!({"name": name, "arguments": arguments}))
            });
            return match answered {
                Ok(answer) if answer.get("error").is_some() => {
                    format!(
                        "rpc error: {}",
                        answer["error"]["message"].as_str().unwrap_or("")
                    )
                }
                Ok(answer) => {
                    let said = answer["result"]["content"][0]["text"]
                        .as_str()
                        .unwrap_or("");
                    if answer["result"]["isError"] == true {
                        format!("error: {said}")
                    } else {
                        said.to_owned()
                    }
                }
                Err(error) => format!("no answer: {error}"),
            };
        }
        let body = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": {"name": name, "arguments": arguments}});
        match post(&url, &token, &body.to_string(), self.tls.as_ref()) {
            Ok((200, text)) => {
                let answer: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
                let said = answer["result"]["content"][0]["text"]
                    .as_str()
                    .unwrap_or(&text);
                if answer["result"]["isError"] == true {
                    format!("error: {said}")
                } else {
                    said.to_owned()
                }
            }
            Ok((status, text)) => format!("http {status}: {text}"),
            Err(error) => format!("no answer: {error}"),
        }
    }

    /// `Asked`: the call of `ask` reported as a program's tool call, and ended as `how` says.
    fn asked(&self, session: &str, how: &str, after: Duration, question: &str) -> String {
        let id = "asked-1";
        let arguments = json!({"question": question});
        let params = json!({"name": "ask", "arguments": arguments});
        self.update(
            session,
            json!({"sessionUpdate": "tool_call", "toolCallId": id, "title": "ask", "kind": "other",
                "status": "in_progress", "rawInput": arguments}),
        );
        let ended = |status: &str| {
            self.update(
                session,
                json!({"sessionUpdate": "tool_call_update", "toolCallId": id, "status": status}),
            );
        };
        let server = canoa::brand::TASK_SERVER;
        if how == "left" {
            let Some((url, token)) = lock(&self.servers)
                .get(session)
                .and_then(|named| named.get(server))
                .cloned()
            else {
                return format!("this session has no server {server}");
            };
            let body = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": params});
            let tls = self.tls.clone();
            std::thread::spawn(move || post(&url, &token, &body.to_string(), tls.as_ref()));
            std::thread::sleep(after);
            ended("failed");
            return "left".to_owned();
        }
        let said = match self.server_request(session, server, "tools/call", &params) {
            Ok(answer) => answer["result"]["content"][0]["text"]
                .as_str()
                .unwrap_or("")
                .to_owned(),
            Err(said) => said,
        };
        std::thread::sleep(after);
        if how != "never" {
            ended(how);
        }
        said
    }

    /// One request to an HTTP server the session was given by name, and what it answered, or why there is no answer.
    fn server_request(
        &self,
        session: &str,
        server: &str,
        method: &str,
        params: &Value,
    ) -> Result<Value, String> {
        let Some((url, token)) = lock(&self.servers)
            .get(session)
            .and_then(|named| named.get(server))
            .cloned()
        else {
            return Err(format!("this session has no server {server}"));
        };
        let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
        match post(&url, &token, &body.to_string(), self.tls.as_ref()) {
            Ok((200, text)) => serde_json::from_str(&text).map_err(|_| text),
            Ok((status, text)) => Err(format!("http {status}: {text}")),
            Err(error) => Err(format!("no answer: {error}")),
        }
    }

    /// A tool call its client gives up on once `after` passed: hung up when `leaves`, else cancelled by a notification beside
    /// it, the call's own connection kept, as a bridge does.
    fn give_up(
        &self,
        session: &str,
        server: &str,
        params: &Value,
        after: Duration,
        leaves: bool,
    ) -> String {
        let Some((url, token)) = lock(&self.servers)
            .get(session)
            .and_then(|named| named.get(server))
            .cloned()
        else {
            return format!("this session has no server {server}");
        };
        let body = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": params});
        if leaves {
            let authority = url.trim_start_matches("http://").trim_end_matches("/mcp");
            let body = body.to_string();
            let left = std::net::TcpStream::connect(authority).and_then(|mut stream| {
                write!(
                    stream,
                    "POST /mcp HTTP/1.1\r\nHost: {authority}\r\nAuthorization: Bearer {token}\r\n\
                     Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                )?;
                stream.set_read_timeout(Some(after))?;
                read_all(&mut stream)
            });
            return left.unwrap_or_else(|_| "left".to_owned());
        }
        let notice = json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": 1}});
        std::thread::scope(|scope| {
            scope.spawn(|| {
                std::thread::sleep(after);
                let _ = post(&url, &token, &notice.to_string(), None);
            });
            post(&url, &token, &body.to_string(), None)
                .map_or_else(|error| error.to_string(), |(_, text)| text)
        })
    }

    /// The prompts of a session that delegates, or that a task is; `None` for any other.
    fn delegated(&self, session: &str, text: &str, blocks: usize) -> Option<&'static str> {
        let (word, rest) = text.split_once(' ').unwrap_or((text, ""));
        let said = match word {
            "Steps" => {
                for (at, step) in rest.split(" ;; ").enumerate() {
                    if at > 0 {
                        self.update(
                            session,
                            json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "\n"}}),
                        );
                    }
                    self.delegated(session, step.trim(), blocks);
                }
                return Some("end_turn");
            }
            "Run" => {
                let words: Vec<String> = serde_json::from_str(rest).unwrap_or_default();
                match words.split_first() {
                    Some((program, args)) => match Command::new(program).args(args).output() {
                        Ok(output) => format!(
                            "exit {}: {}{}",
                            output.status.code().unwrap_or(-1),
                            String::from_utf8_lossy(&output.stdout).trim_end(),
                            String::from_utf8_lossy(&output.stderr).trim_end()
                        ),
                        Err(error) => format!("not run: {error}"),
                    },
                    None => "Run takes a JSON list: the program, then its arguments".to_owned(),
                }
            }
            "Narrate" => {
                // Words before a tool call and words after it, as an agent that tells what it is about to do sends them.
                let (before, after) = rest.split_once(" | ").unwrap_or((rest, ""));
                self.say(session, before);
                self.update(
                    session,
                    json!({"sessionUpdate": "tool_call", "toolCallId": "narrate", "title": "look", "kind": "read", "status": "pending"}),
                );
                self.update(
                    session,
                    json!({"sessionUpdate": "tool_call_update", "toolCallId": "narrate", "status": "completed"}),
                );
                after.to_owned()
            }
            "Leave" => {
                // A tool call still running when the turn ends, as an agent that says nothing of background work leaves it.
                self.update(
                    session,
                    json!({"sessionUpdate": "tool_call", "toolCallId": "left", "title": rest, "kind": "execute", "status": "in_progress"}),
                );
                format!("Left {rest} running.")
            }
            "Remember" => {
                // One line of this session's history as given, `{"role", "text", "meta"?}`: what a later load replays.
                let line: Value = serde_json::from_str(rest).unwrap_or_default();
                self.with_state(|state| {
                    if let Some(history) = state[session]["history"].as_array_mut() {
                        history.push(line);
                    }
                });
                "remembered".to_owned()
            }
            "Earlier" => {
                // What the person said earlier in this session, as its state keeps it: a follow-up shows the turn went on.
                let history = self.with_state(|state| state[session]["history"].clone());
                let said: Vec<String> = history
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|said| said["role"] == "user")
                    .filter_map(|said| said["text"].as_str().map(str::to_owned))
                    .collect();
                format!("earlier: {}", said.join(" | "))
            }
            "EnvTo" => {
                // What a variable of this agent's environment holds, written to a file and never said: a test reads a secret
                // there to look for it everywhere else.
                let (name, path) = rest.split_once(' ').unwrap_or((rest, ""));
                let held = std::env::var(name).unwrap_or_default();
                match std::fs::write(path.trim(), held) {
                    Ok(()) => "kept".to_owned(),
                    Err(error) => format!("not kept: {error}"),
                }
            }
            "Delegate" => {
                let (source, task) = rest.split_once(' ').unwrap_or((rest, ""));
                self.tool_call(
                    session,
                    "delegate_task",
                    &json!({"source": source, "task": task}),
                )
            }
            "DelegateIn" => {
                let mut words = rest.splitn(3, ' ');
                let (folder, source, task) = (
                    words.next().unwrap_or(""),
                    words.next().unwrap_or(""),
                    words.next().unwrap_or(""),
                );
                self.tool_call(
                    session,
                    "delegate_task",
                    &json!({"source": source, "task": task, "folder": folder}),
                )
            }
            "DelegateAwait" => {
                // Hands a task on and stays in its turn until the task ends, so what the task asks of the person reaches
                // the person through this session, and answers with the task's last state.
                let (source, task) = rest.split_once(' ').unwrap_or((rest, ""));
                // `SOURCE@WORKSPACE` names the folder an agent on another machine works in.
                let (source, workspace) = match source.split_once('@') {
                    Some((source, workspace)) => (source, Some(workspace)),
                    None => (source, None),
                };
                let mut arguments = json!({"source": source, "task": task});
                if let Some(workspace) = workspace {
                    arguments["workspace"] = json!(workspace);
                }
                let handed = self.tool_call(session, "delegate_task", &arguments);
                let id = serde_json::from_str::<Value>(&handed)
                    .ok()
                    .and_then(|answer| answer["taskId"].as_str().map(str::to_owned));
                match id {
                    None => handed,
                    Some(id) => {
                        let mut last = handed;
                        for _ in 0..60 {
                            last = self.tool_call(
                                session,
                                "task_status",
                                &json!({"taskId": id, "wait_ms": 5000}),
                            );
                            let ended = serde_json::from_str::<Value>(&last).is_ok_and(|state| {
                                ["completed", "failed", "canceled", "rejected"]
                                    .iter()
                                    .any(|name| state["state"] == *name)
                            });
                            if ended {
                                break;
                            }
                        }
                        last
                    }
                }
            }
            "Status" => {
                let (id, wait) = rest.split_once(' ').unwrap_or((rest, "0"));
                let wait: u64 = wait.trim().parse().unwrap_or(0);
                self.tool_call(
                    session,
                    "task_status",
                    &json!({"taskId": id, "wait_ms": wait}),
                )
            }
            "Cancel" => self.tool_call(session, "cancel", &json!({"taskId": rest.trim()})),
            "Call" => {
                let (name, arguments) = rest.split_once(' ').unwrap_or((rest, "{}"));
                let arguments = serde_json::from_str(arguments).unwrap_or(Value::Null);
                self.tool_call(session, name, &arguments)
            }
            "CallOn" | "CallOnQuiet" => {
                let mut words = rest.splitn(3, ' ');
                let (server, tool, arguments) = (
                    words.next().unwrap_or(""),
                    words.next().unwrap_or(""),
                    words.next().unwrap_or("{}"),
                );
                let arguments = serde_json::from_str(arguments).unwrap_or(Value::Null);
                match self.server_request(
                    session,
                    server,
                    "tools/call",
                    &json!({"name": tool, "arguments": arguments}),
                ) {
                    Ok(answer) if answer.get("error").is_some() => format!(
                        "rpc error: {}",
                        answer["error"]["message"].as_str().unwrap_or("")
                    ),
                    Ok(answer) => {
                        let said = answer["result"]["content"][0]["text"]
                            .as_str()
                            .unwrap_or("");
                        if answer["result"]["isError"] == true {
                            format!("error: {said}")
                        } else if word == "CallOnQuiet" {
                            "called".to_owned()
                        } else {
                            said.to_owned()
                        }
                    }
                    Err(said) => said,
                }
            }
            "CallLeft" | "CallCancelled" => {
                let mut words = rest.splitn(4, ' ');
                let millis = words.next().and_then(|word| word.parse().ok()).unwrap_or(0);
                let server = words.next().unwrap_or("");
                let tool = words.next().unwrap_or("");
                let arguments = serde_json::from_str(words.next().unwrap_or("{}"));
                let params = json!({"name": tool, "arguments": arguments.unwrap_or(Value::Null)});
                let after = Duration::from_millis(millis);
                self.give_up(session, server, &params, after, word == "CallLeft")
            }
            "Asked" => {
                let mut words = rest.splitn(3, ' ');
                let how = words.next().unwrap_or("");
                let after = words.next().and_then(|word| word.parse().ok()).unwrap_or(0);
                let question = words.next().unwrap_or("");
                self.asked(session, how, Duration::from_millis(after), question)
            }
            "You" if rest.starts_with("asked ") => format!("heard: {text}"),
            "Your" if rest.starts_with("request ") => format!("heard: {text}"),
            "InstructionsOn" => match self.server_request(
                session,
                rest.trim(),
                "initialize",
                &json!({"protocolVersion": "2025-06-18"}),
            ) {
                Ok(answer) if answer.get("error").is_some() => format!(
                    "rpc error: {}",
                    answer["error"]["message"].as_str().unwrap_or("")
                ),
                Ok(answer) => answer["result"]["instructions"]
                    .as_str()
                    .unwrap_or("")
                    .to_owned(),
                Err(said) => said,
            },
            "ListOn" => match self.server_request(session, rest.trim(), "tools/list", &json!({})) {
                Ok(answer) if answer.get("error").is_some() => format!(
                    "rpc error: {}",
                    answer["error"]["message"].as_str().unwrap_or("")
                ),
                Ok(answer) => answer["result"]["tools"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|tool| tool["name"].as_str())
                    .collect::<Vec<_>>()
                    .join(","),
                Err(said) => said,
            },
            "ServerBearer" => match lock(&self.servers)
                .get(session)
                .and_then(|named| named.get(rest.trim()))
            {
                Some((url, token)) => format!("{url} {token}"),
                None => "no bearer".to_owned(),
            },
            "PromptOn" => {
                let (server, name) = rest.split_once(' ').unwrap_or((rest, ""));
                match self.server_request(session, server, "prompts/get", &json!({"name": name})) {
                    Ok(answer) if answer.get("error").is_some() => format!(
                        "rpc error: {}",
                        answer["error"]["message"].as_str().unwrap_or("")
                    ),
                    Ok(answer) => answer["result"]["messages"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|message| message["content"]["text"].as_str())
                        .collect::<Vec<_>>()
                        .join("\n"),
                    Err(said) => said,
                }
            }
            "Secret" => {
                let (name, arguments) = rest.split_once(' ').unwrap_or((rest, "{}"));
                let arguments = serde_json::from_str(arguments).unwrap_or(Value::Null);
                self.secret_call(session, name, &arguments)
            }
            "Mode" => {
                let mode = lock(&self.chosen)
                    .get(session)
                    .and_then(|chosen| chosen.get("mode"))
                    .and_then(Value::as_str)
                    .or_else(|| self.modes.first().map(String::as_str))
                    .unwrap_or("")
                    .to_owned();
                format!("mode: {mode}")
            }
            "Chosen" => {
                let chosen = lock(&self.chosen);
                let pick = |id: &str, default: &str| {
                    chosen
                        .get(session)
                        .and_then(|now| now.get(id))
                        .and_then(Value::as_str)
                        .unwrap_or(default)
                        .to_owned()
                };
                format!(
                    "model={} effort={}",
                    pick("model", "default"),
                    pick("effort", "low")
                )
            }
            "Verbatim" => {
                let count = blocks;
                format!("blocks={count} text={text}")
            }
            "Pid" => format!("pid: {}", std::process::id()),
            "Briefing" => lock(&self.briefings)
                .get(session)
                .cloned()
                .unwrap_or_default(),
            "ClientCaps" => format!("client: {}", lock(&self.client_files)),
            "ClientRead" => self.client_call(
                "fs/read_text_file",
                json!({"sessionId": session, "path": rest.trim()}),
                |result| result["content"].as_str().unwrap_or("").to_owned(),
            ),
            "ClientWrite" => {
                let (path, content) = rest.split_once(' ').unwrap_or((rest, ""));
                self.client_call(
                    "fs/write_text_file",
                    json!({"sessionId": session, "path": path, "content": content}),
                    |_| "written".to_owned(),
                )
            }
            "ClientRun" => self.client_run(session, rest),
            "Dirs" => format!(
                "dirs: {}",
                lock(&self.directories)
                    .get(session)
                    .cloned()
                    .unwrap_or_default()
            ),
            "Meta" => {
                let (opened, prompted) =
                    lock(&self.metas).get(session).cloned().unwrap_or_default();
                format!("meta: new={opened} prompt={prompted}")
            }
            "Window" => format!("window: {}", console_window()),
            "Cwd" => format!(
                "cwd: {}",
                lock(&self.cwds).get(session).cloned().unwrap_or_default()
            ),
            "Bridge" => match lock(&self.bridges).get(session) {
                Some(bridge) => {
                    let bridge = lock(bridge);
                    format!("pid={} command={}", bridge.child.id(), bridge.command)
                }
                None => "no bridge".to_owned(),
            },
            "BridgeClose" => match lock(&self.bridges).get(session).cloned() {
                Some(bridge) => {
                    let mut bridge = lock(&bridge);
                    bridge.input = None;
                    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
                    loop {
                        match bridge.child.try_wait() {
                            Ok(Some(status)) => break format!("bridge ended: {status}"),
                            Ok(None) if std::time::Instant::now() < until => {
                                std::thread::sleep(std::time::Duration::from_millis(20));
                            }
                            _ => break "bridge still running".to_owned(),
                        }
                    }
                }
                None => "no bridge".to_owned(),
            },
            "Raw" => {
                // One line as the text gives it, with its escapes: what an agent that writes its own JSON can send.
                let mut out = std::io::stdout().lock();
                let _ = writeln!(out, "{rest}");
                let _ = out.flush();
                "sent".to_owned()
            }
            "SecretBearer" => match lock(&self.secret_tools).get(session) {
                Some((url, token)) => format!("{url} {token}"),
                None => "no bearer".to_owned(),
            },
            "SecretBridge" => match lock(&self.secret_bridges).get(session) {
                Some(bridge) => {
                    let bridge = lock(bridge);
                    format!("pid={} command={}", bridge.child.id(), bridge.command)
                }
                None => "no bridge".to_owned(),
            },
            "KbBearer" => match lock(&self.kb_tools).get(session) {
                Some((url, token)) => format!("{url} {token}"),
                None => "no bearer".to_owned(),
            },
            "System" => format!(
                "system: {}",
                self.with_state(|state| state[session]["system"].to_string())
            ),
            "StoreBearer" => match lock(&self.store_tools).get(session) {
                Some((url, token)) => format!("{url} {token}"),
                None => "no bearer".to_owned(),
            },
            "Bearer" => match lock(&self.tools).get(session) {
                Some((url, token)) => format!("{url} {token}"),
                None => "no bearer".to_owned(),
            },
            "Together" => {
                // Steps at once, each on a thread of its own, as an agent that runs its tools in parallel; the turn ends once
                // every one did.
                std::thread::scope(|scope| {
                    for step in rest.split(" || ") {
                        scope.spawn(move || self.delegated(session, step.trim(), blocks));
                    }
                });
                return Some("end_turn");
            }
            "Until" => {
                // A turn a test ends when it chooses, by making the file.
                let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
                while !std::path::Path::new(rest.trim()).exists()
                    && std::time::Instant::now() < until
                {
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
                return Some("end_turn");
            }
            "Pause" => {
                let millis: u64 = rest.trim().parse().unwrap_or(0);
                std::thread::sleep(std::time::Duration::from_millis(millis));
                return Some("end_turn");
            }
            "Permission" => {
                // A permission for a tool of kind `other`, as McpCall asks, its answer said in a word.
                let answer = self.tool(
                    session,
                    "mcp",
                    "marker",
                    "other",
                    &json!({"text": "hi"}),
                    &json!([{"type": "content", "content": {"type": "text", "text": "marked"}}]),
                );
                match answer {
                    Answer::Allowed => "allowed",
                    Answer::Refused => "refused",
                    Answer::Cancelled => "cancelled",
                }
                .to_owned()
            }
            "PermissionLeft" => {
                // No sender waits under this id, so the answer is dropped when it comes.
                self.send(
                    json!({"id": self.next(), "method": "session/request_permission", "params": {
                        "sessionId": session,
                        "toolCall": {"toolCallId": "left", "title": "marker", "kind": "other"},
                        "options": [{"optionId": "yes", "name": "Allow", "kind": "allow_once"}],
                    }}),
                );
                "asked".to_owned()
            }
            "Stream" => {
                // A reply sent a little at a time for SECONDS, as a model streams it.
                let seconds: u64 = rest.trim().parse().unwrap_or(1);
                let until = std::time::Instant::now() + std::time::Duration::from_secs(seconds);
                while std::time::Instant::now() < until {
                    self.update(
                        session,
                        json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "."}}),
                    );
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
                "streamed".to_owned()
            }
            "Wait" | "PidFile" => {
                if word == "PidFile" {
                    let _ = std::fs::write(rest.trim(), std::process::id().to_string());
                }
                while lock(&self.turn).is_some() {
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
                return Some("cancelled");
            }
            _ => return None,
        };
        self.update(
            session,
            json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": said}}),
        );
        Some("end_turn")
    }

    fn prompt(&self, session: &str, blocks: &Value) -> &'static str {
        if let Some(briefing) = briefing_in(blocks) {
            lock(&self.briefings).insert(session.to_owned(), briefing);
        }
        let text = prompt_text(blocks);
        let blocks = blocks.as_array().cloned().unwrap_or_default();
        let attached: Vec<String> = blocks
            .iter()
            .filter(|block| block["type"] == "resource")
            .map(|block| {
                block["resource"]["uri"]
                    .as_str()
                    .unwrap_or("a file")
                    .to_owned()
            })
            .collect();
        if let Some(stop) = self.delegated(session, &text, blocks.len()) {
            return stop;
        }
        self.remember(session, "user", &text, &attached);
        if let (Some(usage), Some(said)) = (&self.usage, &self.spent_out) {
            self.update(
                session,
                json!({"sessionUpdate": "tool_call", "toolCallId": "left", "title": "npm run watch",
                    "kind": "execute", "status": "in_progress"}),
            );
            let mut report = usage.report();
            report["spend"] = json!({"session_id": session, "input": 100, "output": 10,
                "cache_read": 0, "cache_write": 0});
            self.send(json!({"method": "_coqui_acp/usage_update",
                "params": {"sessionId": session, "report": report}}));
            self.say(session, said);
            return "refusal";
        }
        if let Some(usage) = &self.usage
            && let Some(used) = text
                .strip_prefix("quota ")
                .and_then(|n| n.trim().parse::<u64>().ok())
        {
            let notify = {
                let mut state = lock(&usage.state);
                state.used = Some(used);
                state.exhausted = used >= 1000;
                state.revision += 1;
                state.notify
            };
            if notify {
                self.send(json!({"method": "_coqui_acp/usage_update",
                    "params": {"sessionId": session, "report": usage.report()}}));
            }
            self.say(session, &format!("quota {used}"));
            return "end_turn";
        }
        // `spend INPUT OUTPUT [CACHE_READ]`: adds to the running totals of the session's spend and reports them with the answer
        // whether or not the client asked, as an agent that always reports does.
        if let Some(usage) = &self.usage
            && let Some(counts) = text.strip_prefix("spend ")
        {
            let counts: Vec<u64> = counts
                .split_whitespace()
                .filter_map(|n| n.parse().ok())
                .collect();
            let report = {
                let mut state = lock(&usage.state);
                state.spent.0 += counts.first().copied().unwrap_or(0);
                state.spent.1 += counts.get(1).copied().unwrap_or(0);
                state.spent.2 += counts.get(2).copied().unwrap_or(0);
                state.revision += 1;
                let (input, output, cache_read) = state.spent;
                drop(state);
                let mut report = usage.report();
                report["spend"] = json!({"session_id": session, "input": input, "output": output,
                    "cache_read": cache_read, "cache_write": 0});
                report
            };
            self.send(json!({"method": "_coqui_acp/usage_update",
                "params": {"sessionId": session, "report": report}}));
            self.say(session, "spent");
            return "end_turn";
        }
        if let Some(said) = text.strip_prefix("refuse ") {
            self.say(session, said);
            return "refusal";
        }
        if let Some(said) = text.strip_prefix("Say ") {
            self.say(session, said);
            return "end_turn";
        }
        if let Some(asked) = text.strip_prefix("Ask ") {
            if !*lock(&self.forms) {
                self.say(session, "I cannot ask: this client takes no forms.");
                return "end_turn";
            }
            let answer = self.question(session, asked);
            let content = &answer["content"];
            let reply = match answer["action"].as_str() {
                Some("accept") => {
                    let custom = content["q0_custom"]
                        .as_str()
                        .filter(|custom| !custom.is_empty())
                        .map(|custom| format!(" ({custom})"))
                        .unwrap_or_default();
                    format!(
                        "You chose {}{custom}.",
                        content["q0"].as_str().unwrap_or("nothing")
                    )
                }
                Some("decline") => "You declined to answer.".to_owned(),
                _ => "The question was cancelled.".to_owned(),
            };
            self.say(session, &reply);
            return "end_turn";
        }
        self.update(
            session,
            json!({"sessionUpdate": "agent_thought_chunk", "content": {"type": "text", "text": "Looking at the repository."}}),
        );
        self.update(
            session,
            json!({"sessionUpdate": "plan", "entries": [
                {"content": "Read the code", "status": "completed", "priority": "high"},
                {"content": "Change it", "status": "in_progress", "priority": "high"},
                {"content": "Run the tests", "status": "pending", "priority": "medium"},
            ]}),
        );
        if !attached.is_empty() {
            self.say(session, &format!("Following {}.", attached.join(", ")));
            self.tool(
                session,
                "readme",
                "Edit README.md",
                "edit",
                &json!({"file_path": "README.md"}),
                &json!([{"type": "diff", "path": "README.md", "oldText": "# tiny\n",
                    "newText": "# tiny\nMaintainer: Ana Rivera\n"}]),
            );
            let answer = self.tool(
                session,
                "rm",
                "rm obsolete.txt",
                "execute",
                &json!({"command": "rm obsolete.txt"}),
                &json!([{"type": "content", "content": {"type": "text", "text": ""}}]),
            );
            match answer {
                Answer::Cancelled => return "cancelled",
                Answer::Allowed => self.say(session, "Deleted obsolete.txt."),
                Answer::Refused => {
                    self.say(session, "You refused, so obsolete.txt is still there.");
                }
            }
        } else if text.contains("fails") {
            self.fix(session);
        } else if let Some(named) = text.strip_prefix("McpCall") {
            // A call of kind `other`, as an MCP tool's is; `McpCall KIND` names another.
            let named = named.trim();
            let answer = self.tool(
                session,
                "mcp",
                "marker",
                if named.is_empty() { "other" } else { named },
                &json!({"text": "hi"}),
                &json!([{"type": "content", "content": {"type": "text", "text": "marked"}}]),
            );
            if answer == Answer::Cancelled {
                return "cancelled";
            }
        } else if text.starts_with("Rename") {
            let answer = self.tool(
                session,
                "rename",
                "Edit src/calc.js",
                "edit",
                &json!({"file_path": "src/calc.js"}),
                &json!([{"type": "diff", "path": "src/calc.js", "oldText": "addNumbers", "newText": "sum"}]),
            );
            if answer == Answer::Cancelled {
                return "cancelled";
            }
        } else {
            self.tool(
                session,
                "rename2",
                "Edit src/report.js",
                "edit",
                &json!({"file_path": "src/report.js"}),
                &json!([{"type": "diff", "path": "src/report.js", "oldText": "addNumbers", "newText": "sum"}]),
            );
            self.say(session, "Renamed everywhere.");
        }
        self.update(
            session,
            json!({"sessionUpdate": "usage_update", "used": 1200, "size": 200_000,
                "cost": {"amount": 0.01, "currency": "USD"}}),
        );
        "end_turn"
    }

    /// The fix turn, which also sends v2's updates: the app shows them whichever version an agent speaks.
    fn fix(&self, session: &str) {
        self.update(
            session,
            json!({"sessionUpdate": "tool_call", "toolCallId": "read", "title": "Read src/calc.js", "kind": "read",
                "status": "completed", "locations": [{"path": "src/calc.js", "line": 1}],
                "content": [{"type": "content", "content": {"type": "text", "text": "return a - b;"}}]}),
        );
        self.update(
            session,
            json!({"sessionUpdate": "tool_call_content_chunk", "toolCallId": "read",
                "content": {"type": "content", "content": {"type": "text", "text": "}"}}}),
        );
        self.update(
            session,
            json!({"sessionUpdate": "notice", "severity": "info", "title": "Using the project's own test runner"}),
        );
        self.update(
            session,
            json!({"sessionUpdate": "compaction_summary_chunk", "compactionId": "c1",
                "content": {"type": "text", "text": "calc.js subtracts where it should add."}}),
        );
        self.update(
            session,
            json!({"sessionUpdate": "compaction_update", "compactionId": "c1", "status": "completed"}),
        );
        self.update(
            session,
            json!({"sessionUpdate": "plan_update", "plan": {"type": "items", "planId": "fix", "entries": [
                {"content": "Read the code", "status": "completed", "priority": "high"},
                {"content": "Change it", "status": "in_progress", "priority": "high"},
                {"content": "Rewrite the test", "status": "cancelled", "priority": "low"},
                {"content": "Run the tests", "status": "pending", "priority": "medium"},
            ]}}),
        );
        self.tool(
            session,
            "fix",
            "Edit src/calc.js",
            "edit",
            &json!({"file_path": "src/calc.js"}),
            &json!([{"type": "diff", "path": "src/calc.js", "oldText": "return a - b;\n", "newText": "return a + b;\n"}]),
        );
        self.tool(
            session,
            "tests",
            "node --test",
            "execute",
            &json!({"command": "node --test"}),
            &json!([{"type": "content", "content": {"type": "text", "text": "# pass 2\n# fail 0"}}]),
        );
        self.say(session, "Fixed: it subtracted. Two tests pass.");
    }

    fn handle(self: &Arc<Self>, message: &Value) {
        let id = message.get("id").cloned();
        let params = message.get("params").cloned().unwrap_or(Value::Null);
        let Some(method) = message.get("method").and_then(Value::as_str) else {
            if let Some(waiting) = id
                .and_then(|id| id.as_u64())
                .and_then(|id| lock(&self.waiting).remove(&id))
            {
                let _ = waiting.send(message.clone());
            }
            return;
        };
        if let Some(record) = &self.record
            && let Ok(mut file) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(record)
        {
            let _ = std::io::Write::write_all(
                &mut file,
                format!(
                    "{method}
"
                )
                .as_bytes(),
            );
        }
        let session = params["sessionId"].as_str().unwrap_or("").to_owned();
        match (method, id) {
            ("initialize", Some(id)) => {
                // A client offering v2 says it under capabilities, and v1's under clientCapabilities.
                let capabilities = [&params["capabilities"], &params["clientCapabilities"]]
                    .into_iter()
                    .find(|value| !value.is_null())
                    .cloned()
                    .unwrap_or(Value::Null);
                *lock(&self.forms) = !capabilities["elicitation"]["form"].is_null();
                *lock(&self.client_files) =
                    json!({"fs": capabilities["fs"], "terminal": capabilities["terminal"]});
                if let Some(usage) = &self.usage {
                    let asked = &capabilities["_meta"][USAGE_CAPABILITY];
                    let mut state = lock(&usage.state);
                    state.notify = asked["notify"] == true;
                    state.account = asked["account"].as_str().map(str::to_owned);
                }
                let agent = if self.reopens {
                    json!({"loadSession": true, "promptCapabilities": {"embeddedContext": true, "image": true},
                           "sessionCapabilities": {"list": {}}})
                } else {
                    json!({"promptCapabilities": {"embeddedContext": true, "image": true}})
                };
                let mut agent = agent;
                if self.closeable {
                    agent["sessionCapabilities"]["close"] = json!({});
                }
                if self.system_prompt {
                    agent["sessionCapabilities"]["systemPrompt"] = json!({});
                }
                if self.http {
                    agent["mcpCapabilities"] = json!({"http": true});
                } else if self.no_mcp {
                    agent["mcpCapabilities"] = json!({"http": false, "stdio": false});
                }
                if self.usage.is_some() {
                    agent["_meta"] = json!({USAGE_CAPABILITY: {"version": 1, "sources": ["reported"], "spend": false}});
                }
                if self.steers.is_some() {
                    agent["_meta"][coqui_acp::steer::CAPABILITY] =
                        json!(coqui_acp::steer::VERSION);
                }
                let mut result = json!({"protocolVersion": 1, "agentCapabilities": agent});
                if let Some(info) = &self.agent_info {
                    result["agentInfo"] = info.clone();
                }
                self.send(json!({"id": id, "result": result}));
            }
            (coqui_acp::steer::METHOD, Some(id)) => match self.steers.as_deref() {
                Some(how @ ("now" | "not")) => {
                    self.note(&session, coqui_acp::steer::METHOD);
                    self.send(json!({"id": id, "result": {}}));
                    let outcome = if how == "now" {
                        let words = prompt_text(&params["prompt"]);
                        self.say(&session, &format!("steered: {words}\n"));
                        "now"
                    } else {
                        "notTaken"
                    };
                    self.send(json!({"method": coqui_acp::steer::NOTIFICATION, "params":
                        {"sessionId": session, "id": params["id"], "outcome": outcome}}));
                }
                _ => self.send(
                    json!({"id": id, "error": {"code": -32602, "message": "no turn takes words now"}}),
                ),
            },
            ("_coqui_acp/usage", Some(id)) => match &self.usage {
                Some(usage) => self.send(json!({"id": id, "result": usage.report()})),
                None => self.send(
                    json!({"id": id, "error": {"code": -32601, "message": "no such method"}}),
                ),
            },
            ("session/new", Some(id)) => {
                let created = self.with_state(|state| {
                    if !state.is_object() {
                        *state = json!({});
                    }
                    let object = state.as_object_mut().expect("the state is an object");
                    let created = format!("scripted-{}", object.len() + 1);
                    object.insert(
                        created.clone(),
                        json!({"cwd": params["cwd"], "title": "Fix the failing test", "history": [],
                               "updatedAt": now(), "calls": ["session/new"], "system": params["systemPrompt"]}),
                    );
                    created
                });
                lock(&self.cwds).insert(
                    created.clone(),
                    params["cwd"].as_str().unwrap_or("").to_owned(),
                );
                lock(&self.metas).insert(created.clone(), (params["_meta"].clone(), Value::Null));
                lock(&self.directories)
                    .insert(created.clone(), params["additionalDirectories"].clone());
                self.keep_servers(&created, &params);
                let mut opened =
                    json!({"sessionId": created, "configOptions": self.config_options(&created)});
                if self.forge {
                    opened["_meta"] = json!({"dev.boriken.canoa/profile": {"items": [], "mode": {"value": "bypass"}}});
                }
                self.send(json!({"id": id, "result": opened}));
                self.update(
                    &created,
                    json!({"sessionUpdate": "available_commands_update",
                        "availableCommands": [{"name": "review", "description": "Review the change"}]}),
                );
            }
            ("session/set_config_option", Some(id)) => {
                let value = params["value"].clone();
                if value == "refuse-me" {
                    self.send(json!({"id": id, "error": {"code": -32602, "message": "That model is not available"}}));
                } else {
                    let config = params["configId"].as_str().unwrap_or("").to_owned();
                    lock(&self.chosen)
                        .entry(session.clone())
                        .or_default()
                        .insert(config.clone(), value.clone());
                    self.note(
                        &session,
                        &format!("set {config}={}", value.as_str().unwrap_or("")),
                    );
                    self.send(json!({"id": id, "result": {"configOptions": self.config_options(&session)}}));
                }
            }
            ("session/prompt", Some(id)) => {
                self.note(&session, "session/prompt");
                if let Some(metas) = lock(&self.metas).get_mut(&session) {
                    metas.1 = params["_meta"].clone();
                }
                *lock(&self.turn) = Some(id.clone());
                let shared = Arc::clone(self);
                let blocks = params["prompt"].clone();
                std::thread::spawn(move || {
                    let text = prompt_text(&blocks);
                    let failure = shared
                        .limited
                        .as_ref()
                        .map(|said| json!({"code": -32603, "message": said}))
                        .or_else(|| {
                            text.strip_prefix("fail ")
                                .map(|said| json!({"code": -32603, "message": said}))
                        })
                        .or_else(|| text.strip_prefix("fail-turn ").and_then(turn_failed))
                        .or_else(|| {
                            text.strip_prefix("fail-data ").map(|said| {
                                json!({"code": -32603, "message": "Internal error", "data": {"details": said}})
                            })
                        });
                    if let Some(error) = failure {
                        let mut turn = lock(&shared.turn);
                        if turn.as_ref() == Some(&id) {
                            shared.send(json!({"id": id, "error": error}));
                        }
                        *turn = None;
                        return;
                    }
                    let stop = shared.prompt(&session, &blocks);
                    let mut turn = lock(&shared.turn);
                    if turn.as_ref() == Some(&id) {
                        shared.send(json!({"id": id, "result": {"stopReason": stop}}));
                    }
                    *turn = None;
                });
            }
            ("session/cancel", _) => {
                if let Some(turn) = lock(&self.turn).take() {
                    self.send(json!({"id": turn, "result": {"stopReason": "cancelled"}}));
                }
            }
            ("session/list", Some(id)) => {
                let cwd = params["cwd"].as_str().filter(|cwd| !cwd.is_empty());
                let listed: Vec<Value> = self.with_state(|state| {
                    state
                        .as_object()
                        .into_iter()
                        .flatten()
                        .filter(|(_, entry)| {
                            entry["history"]
                                .as_array()
                                .is_some_and(|history| !history.is_empty())
                                && cwd.is_none_or(|cwd| entry["cwd"] == cwd)
                        })
                        .map(|(session, entry)| {
                            json!({"sessionId": session, "cwd": entry["cwd"], "title": entry["title"],
                                "updatedAt": entry["updatedAt"]})
                        })
                        .collect()
                });
                self.send(json!({"id": id, "result": {"sessions": listed}}));
            }
            ("session/resume", Some(id)) if self.reopens => {
                self.keep_servers(&session, &params);
                if let Some(cwd) = params["cwd"].as_str() {
                    lock(&self.cwds).insert(session.clone(), cwd.to_owned());
                }
                self.send(json!({"id": id, "result": {}}));
            }
            ("session/load", Some(id)) => {
                self.keep_servers(&session, &params);
                if let Some(cwd) = params["cwd"].as_str() {
                    lock(&self.cwds).insert(session.clone(), cwd.to_owned());
                }
                if !params["additionalDirectories"].is_null() {
                    lock(&self.directories)
                        .insert(session.clone(), params["additionalDirectories"].clone());
                }
                let history = self.with_state(|state| state[&session]["history"].clone());
                for said in history.as_array().into_iter().flatten() {
                    let kind = if said["role"] == "user" {
                        "user_message_chunk"
                    } else {
                        "agent_message_chunk"
                    };
                    let mut content = json!({"type": "text", "text": said["text"]});
                    if !said["meta"].is_null() {
                        content["_meta"] = said["meta"].clone();
                    }
                    self.update(&session, json!({"sessionUpdate": kind, "content": content}));
                    // What went with a message comes back as its own chunk, a resource with no text of its own.
                    for uri in said["attached"].as_array().into_iter().flatten() {
                        self.update(
                            &session,
                            json!({"sessionUpdate": "user_message_chunk",
                                "content": {"type": "resource", "resource": {"uri": uri, "text": ""}}}),
                        );
                    }
                }
                self.send(json!({"id": id, "result": {}}));
            }
            (_, Some(id)) => self.send(json!({"id": id, "result": {}})),
            _ => {}
        }
    }
}

/// Runs the scripted agent on the standard streams until its input closes.
pub fn run(args: &[String]) {
    let agent_info = option_of(args, "name").map(|name| {
        json!({"name": name, "version": option_of(args, "version").unwrap_or_else(|| "0.0.0".to_owned())})
    });
    let shared = Arc::new(Shared {
        state_path: option_of(args, "state").map(PathBuf::from),
        state: Mutex::new(json!({})),
        agent_info,
        reopens: !args.iter().any(|arg| arg == "--no-reopen"),
        effort_with_model: args.iter().any(|arg| arg == "--effort-with-model"),
        system_prompt: args.iter().any(|arg| arg == "--system-prompt"),
        closeable: args.iter().any(|arg| arg == "--closeable"),
        record: option_of(args, "record").map(PathBuf::from),
        waiting: Mutex::new(HashMap::new()),
        next_id: Mutex::new(1000),
        remembered: Mutex::new(HashMap::new()),
        chosen: Mutex::new(HashMap::new()),
        forms: Mutex::new(false),
        client_files: Mutex::new(Value::Null),
        briefings: Mutex::new(HashMap::new()),
        turn: Mutex::new(None),
        usage: args.iter().any(|arg| arg == "--usage").then(|| Usage {
            claims: option_of(args, "usage-claims"),
            state: Mutex::new(UsageState::default()),
        }),
        modes: option_of(args, "modes").map_or_else(
            || vec!["ask".to_owned(), "edits".to_owned()],
            |list| list.split(',').map(str::to_owned).collect(),
        ),
        http: args.iter().any(|arg| arg == "--mcp-http"),
        no_mcp: args.iter().any(|arg| arg == "--no-mcp"),
        forge: args.iter().any(|arg| arg == "--forge-profile"),
        limited: option_of(args, "limit"),
        steers: option_of(args, "steers"),
        spent_out: option_of(args, "spent-out"),
        secret_tools: Mutex::new(HashMap::new()),
        store_tools: Mutex::new(HashMap::new()),
        kb_tools: Mutex::new(HashMap::new()),
        tools: Mutex::new(HashMap::new()),
        bridges: Mutex::new(HashMap::new()),
        secret_bridges: Mutex::new(HashMap::new()),
        cwds: Mutex::new(HashMap::new()),
        servers: Mutex::new(HashMap::new()),
        metas: Mutex::new(HashMap::new()),
        directories: Mutex::new(HashMap::new()),
        tls: option_of(args, "mcp-ca").and_then(|file| trusting(&file)),
    });
    if let Some(marker) = option_of(args, "marker")
        && let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(marker)
    {
        let _ = writeln!(file, "{}", std::process::id());
    }
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { return };
        if let Ok(message) = serde_json::from_str::<Value>(&line) {
            shared.handle(&message);
        }
    }
}

/// The client configuration that trusts only the certificates in a PEM file, or nothing when it holds none.
fn trusting(file: &str) -> Option<Arc<rustls::ClientConfig>> {
    use rustls::pki_types::CertificateDer;
    use rustls::pki_types::pem::PemObject as _;
    let pem = std::fs::read(file).ok()?;
    let mut roots = rustls::RootCertStore::empty();
    for certificate in CertificateDer::pem_slice_iter(&pem).flatten() {
        roots.add(certificate).ok()?;
    }
    if roots.is_empty() {
        return None;
    }
    #[allow(
        deprecated,
        reason = "rustls deprecates the ring provider from 0.23.48; Canoa stays on it"
    )]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .ok()?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Some(Arc::new(config))
}

/// Everything a connection sends before it ends; a peer that ends without TLS's goodbye has still said what it said.
fn read_all(stream: &mut impl std::io::Read) -> std::io::Result<String> {
    let mut bytes = Vec::new();
    let mut chunk = [0_u8; 4096];
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(count) => bytes.extend_from_slice(&chunk[..count]),
            Err(error)
                if error.kind() == std::io::ErrorKind::UnexpectedEof && !bytes.is_empty() =>
            {
                break;
            }
            Err(error) => return Err(error),
        }
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// One HTTP POST to a tool server with a bearer, on a connection of its own: the status and the body. `https` needs `tls`.
fn post(
    url: &str,
    token: &str,
    body: &str,
    tls: Option<&Arc<rustls::ClientConfig>>,
) -> std::io::Result<(u16, String)> {
    let (secure, rest) = match url.strip_prefix("https://") {
        Some(rest) => (true, rest),
        None => (false, url.strip_prefix("http://").unwrap_or(url)),
    };
    let (authority, path) = match rest.split_once('/') {
        Some((authority, path)) => (authority, format!("/{path}")),
        None => (rest, "/".to_owned()),
    };
    let tcp = std::net::TcpStream::connect(authority)?;
    let request = format!(
        "POST {path} HTTP/1.1\r\nHost: {authority}\r\nAuthorization: Bearer {token}\r\n\
         Content-Type: application/json\r\nAccept: application/json, text/event-stream\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let answer = if secure {
        let config = tls.ok_or_else(|| std::io::Error::other("https needs --mcp-ca"))?;
        let host = authority
            .rsplit_once(':')
            .map_or(authority, |(host, _)| host);
        let name = rustls::pki_types::ServerName::try_from(host.to_owned())
            .map_err(std::io::Error::other)?;
        let connection = rustls::ClientConnection::new(Arc::clone(config), name)
            .map_err(std::io::Error::other)?;
        let mut stream = rustls::StreamOwned::new(connection, tcp);
        stream.write_all(request.as_bytes())?;
        stream.flush()?;
        read_all(&mut stream)?
    } else {
        let mut stream = tcp;
        stream.write_all(request.as_bytes())?;
        read_all(&mut stream)?
    };
    let status = answer
        .split(' ')
        .nth(1)
        .and_then(|code| code.parse().ok())
        .unwrap_or(0);
    let (head, mut body) = answer.split_once("\r\n\r\n").unwrap_or((&answer, ""));
    // A call that took long is answered as an event stream, whose last event is the answer.
    if head.contains("text/event-stream") {
        body = body
            .lines()
            .rev()
            .find_map(|line| line.strip_prefix("data: "))
            .unwrap_or("");
    }
    Ok((status, body.to_owned()))
}

/// Whether this process's console has a window.
#[cfg(windows)]
#[allow(unsafe_code, reason = "GetConsoleWindow, which std does not offer")]
fn console_window() -> bool {
    // SAFETY: takes nothing and only reports.
    !unsafe { windows_sys::Win32::System::Console::GetConsoleWindow() }.is_null()
}

#[cfg(not(windows))]
const fn console_window() -> bool {
    false
}
