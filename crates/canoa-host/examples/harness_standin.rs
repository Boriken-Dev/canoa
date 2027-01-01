//! A stand-in for Claude Code's and Codex's own command lines, for tests: no model, nothing spent, nobody's login read.
//! Started with `app-server` first it is Codex's app server, otherwise Claude Code in stream-json mode; `--version` answers
//! as the versions coqui-acp's translators were tested with.
//!
//! `claude auth login` and `claude auth status` answer as the recordings of Claude Code 2.1.311 do, in the directory
//! `CLAUDE_CONFIG_DIR` names: a login writes `.credentials.json` holding tokens that start with `CANARY-`, after a code on
//! standard input (`fake-login` holding `refuse` there refuses it). A start records the names of its environment and the
//! number its login's access token ends with, never a credential.
//!
//! A prompt that starts with `limit` ends the turn the way Claude Code does at a plan's usage limit (the words `Claude AI usage limit
//! reached|<epoch>` said, then a failed result), asking nothing first; for Codex, a prompt that starts with `budget` ends it in
//! `sessionBudgetExceeded`, a limit no other account helps with, and one that starts with `limit` in `usageLimitExceeded`.
//! A `limit` prompt holding `half way` says `Half of it is done.` first.
//! For Claude Code, a prompt that starts with `hold` waits for a file `release` in its directory (`hold the limit` then ends in
//! the limit), `cut short` (or `hold, cut short`) ends at `max_tokens`, and `subagent` has a subagent speak before the turn's own last words.
//! With `STANDIN_TRANSCRIPTS` set, each keeps its session's file as the program does (Claude Code's transcript under
//! `CLAUDE_CONFIG_DIR`, Codex's rollout under `CODEX_HOME`, then with a UUID for a thread), so the session can be read back and
//! made another's; a turn that says `Half of it is done.` also leaves a tool call and its result there.
//!
//! For Claude Code, a session whose first prompt starts with `background` leaves work open, listed as the program lists
//! its background tasks, answers without asking a permission, and begins turns of its own as the program does. `background
//! build` leaves a command that ends once the file `release` is in its directory, then says `The build passed.` in a turn of its
//! own; `background quiet` ends it with no turn; `background limit` ends that turn at a usage limit (see `STANDIN_LIMIT_IN`);
//! `background race` ends it as the next prompt arrives, so the program's turn answers ahead of the prompt's. `background
//! server` leaves a command that never ends, and says `Done: the check passed.` when asked whether it still waits; `background
//! server kept` says `WAITING` to that, and ends its server once `release` is there; `background server busy` says
//! `WAITING`, reads a file and says more, then does the same; `background server limit` ends
//! its first turn at a usage limit with the server left running. Asked what `background quiet` came to once it ended,
//! it says `The build is done: all passed.`. Any later prompt is answered `Heard: <prompt>`.
//!
//! For Claude Code, a first prompt that starts with `unfinished` ends its turn with `Half of it.` and asks nothing; told
//! that its message does not end with a word, `unfinished then done` answers `All of it. DONE` and the others `Still half.`.
//!
//! With `STANDIN_LIMIT_IN` set, only a Claude Code whose `CLAUDE_CONFIG_DIR` holds that text ends a `limit` prompt in the limit.
//! With `STANDIN_DEFAULT_MODEL` set, Claude Code also lists the model `default`, which a session that chose none runs as.
//! `STANDIN_MORE_MODELS` (`name=resolved,...`) lists more models in Claude Code (each resolving to the id after `=`) and in Codex (by
//! name).
//!
//! With `STANDIN_SESSION_DELAY_MS` set, the Claude Code that runs a session (not the one that only lists its models) answers `initialize` that
//! many milliseconds late, and the record has a line `{"initialized_at_ms": T}` for the moment it did. With `STANDIN_RECORD_VERSION` set,
//! each `--version` the program is asked is a record line `{"version_asked": true}`; unset, the record's first line is a start.
//! `STANDIN_PHANTOM` names a file: a resumed Claude Code answers a prompt with a bare `result`, taking nothing, while it is there;
//! it is removed by the first such turn unless it says `always`. When it says `notice` the turn is one the program began by
//! itself, with words, and the message is taken after it; when it says `notice only`, it never is, and the file stays.
//! With `STANDIN_OWN_FIRST` set, a resumed Claude Code reports delivery (`msg_lifecycle_v1`) and ends a turn of its own, on a
//! notice from an earlier run, before it starts the first prompt.
//! With `STANDIN_SILENT_STARTS=N` set, the first N Claude Code processes asked to start a session never answer `initialize`; each
//! is a record line `{"silent": PID}`, which is what counts them, so it needs `STANDIN_RECORD`.
//!
//! `STANDIN_VERSION` is the version Claude Code's `initialize` and its first message report, and the prompt `die` ends the process at once.
//! With `STANDIN_SIGNED_OUT` set, Claude Code's `initialize` names no account's token or key and Codex's `account/read` answers that nobody is
//! signed in; unset, Claude Code names no account and Codex has one.
//!
//! Each prompt asks one permission, a file write for Claude Code (a command for a prompt that starts with `command`, an MCP
//! server's tool for one that starts with `server`) and a command for Codex, then answers `Done: <prompt>`
//! when it was allowed, writing `standin.txt` in its directory, or `Refused: <prompt>`. When `STANDIN_RECORD` names a file,
//! one JSON line is appended to it per process and per thing it was given: its arguments, the MCP servers its
//! configuration file names, the skills in each plugin directory, the text of the file `--append-system-prompt-file` names, the variables `STANDIN_ENV` names (comma-separated) with
//! their values, its process id, the file it runs from (`exe`, so a test that copied it tells its own starts apart), and each request.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    clippy::print_stdout,
    reason = "a test program on its standard streams"
)]

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

/// Whether the stand-in plays a program nobody is signed in to: `STANDIN_SIGNED_OUT` is set.
fn signed_out() -> bool {
    std::env::var_os("STANDIN_SIGNED_OUT").is_some()
}

/// The models `STANDIN_MORE_MODELS` adds, each as its name and what it resolves to.
fn more_models() -> Vec<(String, String)> {
    std::env::var("STANDIN_MORE_MODELS")
        .unwrap_or_default()
        .split(',')
        .filter_map(|pair| pair.split_once('='))
        .map(|(name, resolved)| (name.to_owned(), resolved.to_owned()))
        .collect()
}

/// The version Claude Code reports: `STANDIN_VERSION` when set, else one coqui-acp's translator was tested with.
fn version() -> String {
    std::env::var("STANDIN_VERSION").unwrap_or_else(|_| "2.1.318".to_owned())
}

fn record(entry: &Value) {
    let Ok(path) = std::env::var("STANDIN_RECORD") else {
        return;
    };
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        // One write per line: two processes append to this file, and `writeln!` may write the newline separately.
        let _ = file.write_all(format!("{entry}\n").as_bytes());
    }
}

fn send(value: &Value) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{value}");
    let _ = out.flush();
}

fn flag<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    let prefix = format!("--{name}=");
    args.iter()
        .find_map(|arg| arg.strip_prefix(prefix.as_str()))
}

/// The process's arguments, its MCP configuration's server names and the variables asked for.
fn record_start(harness: &str, args: &[String]) {
    let servers: Vec<String> = flag(args, "mcp-config")
        .and_then(|file| std::fs::read_to_string(file).ok())
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|config| {
            config["mcpServers"]
                .as_object()
                .map(|servers| servers.keys().cloned().collect())
        })
        .unwrap_or_default();
    let env: serde_json::Map<String, Value> = std::env::var("STANDIN_ENV")
        .unwrap_or_default()
        .split(',')
        .filter(|name| !name.is_empty())
        .map(|name| (name.to_owned(), json!(std::env::var(name).ok())))
        .collect();
    let mut plugin_skills: Vec<String> = args
        .iter()
        .filter_map(|arg| arg.strip_prefix("--plugin-dir="))
        .filter_map(|dir| std::fs::read_dir(Path::new(dir).join("skills")).ok())
        .flatten()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    // A folder lists its entries in the file system's own order.
    plugin_skills.sort();
    let system_prompt = args
        .iter()
        .find_map(|arg| arg.strip_prefix("--append-system-prompt-file="))
        .and_then(|path| std::fs::read_to_string(path).ok());
    let names: Vec<String> = std::env::vars().map(|(name, _)| name).collect();
    let config = std::env::var("CLAUDE_CONFIG_DIR").ok();
    let login = config
        .as_deref()
        .and_then(|dir| std::fs::read_to_string(Path::new(dir).join(".credentials.json")).ok())
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|file| {
            file["claudeAiOauth"]["accessToken"]
                .as_str()
                .and_then(|token| token.rsplit('-').next().map(str::to_owned))
        });
    record(
        &json!({"harness": harness, "pid": std::process::id(), "exe": std::env::current_exe().ok(), "args": args, "mcp_servers": servers,
        "plugin_skills": plugin_skills, "system_prompt": system_prompt, "env": env, "env_names": names, "config": config, "login": login}),
    );
}

/// A session's file, when `STANDIN_TRANSCRIPTS` asks for one; `None` writes nothing.
struct Kept(Option<PathBuf>);

impl Kept {
    fn line(&self, entry: &Value) {
        let Some(path) = &self.0 else {
            return;
        };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
        {
            let _ = file.write_all(format!("{entry}\n").as_bytes());
        }
    }

    /// Claude Code's file of `session` run in `cwd`.
    fn claude(cwd: &Path, session: &str) -> Self {
        Self(
            std::env::var_os("STANDIN_TRANSCRIPTS")
                .and_then(|_| std::env::var_os("CLAUDE_CONFIG_DIR"))
                .map(|config| {
                    PathBuf::from(config)
                        .join("projects")
                        .join(coqui_acp_claude::project_directory(cwd))
                        .join(format!("{session}.jsonl"))
                }),
        )
    }

    /// One message of Claude Code's transcript, chained to the last one written.
    fn message(&self, cwd: &Path, session: &str, kind: &str, message: Value, refused: bool) {
        let Some(path) = &self.0 else {
            return;
        };
        let before = std::fs::read_to_string(path).unwrap_or_default();
        let at = before.lines().count();
        let parent = before
            .lines()
            .last()
            .and_then(|line| serde_json::from_str::<Value>(line).ok())
            .map(|line| line["uuid"].clone());
        let mut entry = json!({"type": kind, "uuid": format!("{}-{at}", std::process::id()), "parentUuid": parent,
            "sessionId": session, "cwd": cwd, "timestamp": "2026-12-27T00:00:00.000Z", "message": message});
        if refused {
            entry["isApiErrorMessage"] = json!(true);
        }
        self.line(&entry);
    }

    /// The rollout of the Codex thread `thread` begun here in `cwd`.
    fn codex(cwd: &Path, thread: &str) -> Self {
        let kept = Self(
            std::env::var_os("STANDIN_TRANSCRIPTS")
                .and_then(|_| std::env::var_os("CODEX_HOME"))
                .map(|home| {
                    PathBuf::from(home)
                        .join("sessions/2026/12/27")
                        .join(format!("rollout-2026-12-27T00-00-00-{thread}.jsonl"))
                }),
        );
        kept.line(
            &json!({"timestamp": "2026-12-27T00:00:00.000Z", "type": "session_meta",
            "payload": {"id": thread, "cwd": cwd, "timestamp": "2026-12-27T00:00:00.000Z"}}),
        );
        kept
    }

    fn item(&self, payload: Value) {
        self.line(&json!({"timestamp": "2026-12-27T00:00:00.000Z", "type": "response_item", "payload": payload}));
    }

    fn event(&self, payload: Value) {
        self.line(&json!({"timestamp": "2026-12-27T00:00:00.000Z", "type": "event_msg", "payload": payload}));
    }

    /// Codex's message of `role`.
    fn said(&self, role: &str, text: &str) {
        let block = if role == "user" {
            "input_text"
        } else {
            "output_text"
        };
        self.item(
            json!({"type": "message", "role": role, "content": [{"type": block, "text": text}]}),
        );
    }
}

/// What the file of `STANDIN_PHANTOM` says, when this turn is one of those; the first removes a file that says neither
/// `always` nor `notice only`. It records that it is.
fn phantom() -> Option<String> {
    let marker = std::env::var("STANDIN_PHANTOM").ok()?;
    let times = std::fs::read_to_string(&marker).ok()?;
    if times != "always" && times != "notice only" {
        let _ = std::fs::remove_file(&marker);
    }
    record(&json!({"phantom": true}));
    Some(times)
}

/// Whether a `limit` prompt ends this process's turn in the limit: always, unless `STANDIN_LIMIT_IN` names a part of the Claude Code
/// configuration folder, and then only in a process whose folder holds it (the plan of one account is used up, another's is not).
fn limited_here() -> bool {
    std::env::var("STANDIN_LIMIT_IN").map_or(true, |part| {
        std::env::var("CLAUDE_CONFIG_DIR").is_ok_and(|dir| dir.contains(&part))
    })
}

/// When the plan's window the `limit` prompt reports lifts, in Unix seconds: the year 2100.
const LIMIT_RESET: i64 = 4_102_444_800;

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(0))
}

/// `claude auth login|status`, in the directory `CLAUDE_CONFIG_DIR` names.
fn auth(args: &[String]) -> i32 {
    let Some(config) = std::env::var_os("CLAUDE_CONFIG_DIR") else {
        eprintln!("harness_standin: set CLAUDE_CONFIG_DIR, so that it never writes in a real home");
        return 2;
    };
    let config = PathBuf::from(config);
    let credentials = config.join(".credentials.json");
    match args.get(1).map(String::as_str) {
        Some("login") => {
            println!("Opening browser to sign in\u{2026}");
            let page = "https://claude.com/cai/oauth/authorize?code=true&client_id=stand-in&state=stand-in";
            println!(
                "If the browser didn't open, visit: \u{1b}]8;;{page}\u{1b}\\{page}\u{1b}]8;;\u{1b}\\"
            );
            print!("Paste code here if prompted > ");
            let _ = std::io::stdout().flush();
            let mut code = String::new();
            let _ = std::io::stdin().read_line(&mut code);
            let refused = std::fs::read_to_string(config.join("fake-login"))
                .is_ok_and(|text| text.trim() == "refuse");
            if code.trim().is_empty() || refused {
                eprintln!("Login failed: the code was not accepted");
                return 1;
            }
            let _ = std::fs::create_dir_all(&config);
            let file = json!({"claudeAiOauth": {
                "accessToken": "CANARY-access-1",
                "refreshToken": "CANARY-refresh-1",
                "expiresAt": now_ms() + 8 * 3_600_000,
                "scopes": ["user:inference"],
                "subscriptionType": "max",
            }});
            let _ = std::fs::write(&credentials, file.to_string());
            println!("\nLogin successful.");
            0
        }
        Some("status") => {
            let keyed = ["ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN"]
                .iter()
                .any(|name| std::env::var(name).is_ok_and(|value| !value.is_empty()));
            let signed_in = keyed
                || std::fs::read_to_string(&credentials)
                    .ok()
                    .and_then(|text| serde_json::from_str::<Value>(&text).ok())
                    .is_some_and(|file| {
                        file["claudeAiOauth"]["accessToken"]
                            .as_str()
                            .is_some_and(|token| !token.is_empty())
                    });
            println!(
                "{}",
                json!({"loggedIn": signed_in, "authMethod": if signed_in { "claude.ai" } else { "none" },
                    "apiProvider": "firstParty"})
            );
            i32::from(!signed_in)
        }
        _ => 2,
    }
}

fn prompt_text(content: &Value) -> String {
    content
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|block| block.get("text").and_then(Value::as_str))
        .collect::<Vec<_>>()
        .join(" ")
}

fn write_marker(cwd: &Path) {
    let _ = std::fs::write(cwd.join("standin.txt"), "standin\n");
}

/// Whether this process is one of the `STANDIN_SILENT_STARTS` that never answer; it records that it is.
fn stays_silent() -> bool {
    let wanted: usize = std::env::var("STANDIN_SILENT_STARTS")
        .ok()
        .and_then(|text| text.parse().ok())
        .unwrap_or(0);
    let silent = std::env::var("STANDIN_RECORD")
        .ok()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .map_or(0, |text| text.matches("{\"silent\":").count());
    if silent >= wanted {
        return false;
    }
    record(&json!({"silent": std::process::id()}));
    true
}

/// A Claude Code session that left work in the background.
struct Background {
    session: String,
    cwd: PathBuf,
    /// The first prompt, which says what was left.
    left: String,
    /// The work ends as the next prompt arrives.
    racing: bool,
}

/// What a turn of the program's own says once the build ends.
const BUILT: &str = "The build passed.";
/// What ends a turn at a plan's limit.
const LIMITED: &str = "Claude AI usage limit reached|4102444800";
/// Asks for a turn that calls a tool before it ends as [`LIMITED`].
const LIMITED_AFTER_A_TOOL: &str = "a tool, then the limit";

impl Background {
    fn begin(session: &str, cwd: &Path, text: &str) -> Self {
        let this = Self {
            session: session.to_owned(),
            cwd: cwd.to_owned(),
            left: text.to_owned(),
            racing: text.starts_with("background race"),
        };
        let (id, description) = if text.starts_with("background server") {
            ("bserver", "a dev server")
        } else {
            ("bbuild", "a slow build")
        };
        listed(session, &[(id, description)]);
        if text.starts_with("background server limit") && limited_here() {
            turn_of(session, LIMITED, None, true);
            return this;
        }
        turn_of(session, "Started it.", None, false);
        if text.starts_with("background build") {
            this.on_release(BUILT);
        } else if text.starts_with("background limit") {
            this.on_release(match (limited_here(), text.contains("after a tool")) {
                (true, false) => LIMITED,
                (true, true) => LIMITED_AFTER_A_TOOL,
                (false, _) => BUILT,
            });
        } else if text.starts_with("background quiet") {
            let (session, release) = (this.session.clone(), this.cwd.join("release"));
            std::thread::spawn(move || {
                released(&release);
                listed(&session, &[]);
            });
        }
        this
    }

    /// Ends the work once the file `release` is there, and says `said` in a turn of the program's own.
    fn on_release(&self, said: &'static str) {
        let (session, release) = (self.session.clone(), self.cwd.join("release"));
        std::thread::spawn(move || {
            released(&release);
            own_turn(&session, said);
        });
    }

    fn prompted(&mut self, text: &str) {
        if text.contains("background work you left open has ended")
            && self.left.starts_with("background quiet")
        {
            turn_of(&self.session, "The build is done: all passed.", None, false);
            return;
        }
        if text.contains("waits for the background work you left open") {
            if self.left.starts_with("background server busy") {
                // An answer in two parts, a tool call between them.
                for (kind, id, content) in [
                    (
                        "assistant",
                        "msg_busy",
                        json!([{"type": "text", "text": "WAITING for the server."},
                            {"type": "tool_use", "id": "toolu_busy", "name": "Read", "input": {"file_path": "server.log"}}]),
                    ),
                    (
                        "user",
                        "msg_busy_answer",
                        json!([{"type": "tool_result", "tool_use_id": "toolu_busy", "content": "still up"}]),
                    ),
                ] {
                    send(
                        &json!({"type": kind, "session_id": self.session, "parent_tool_use_id": null,
                            "message": {"id": id, "type": "message", "role": kind, "model": "standin-small",
                                "content": content, "stop_reason": null,
                                "usage": {"input_tokens": 1, "output_tokens": 1}}}),
                    );
                }
                turn_of(
                    &self.session,
                    "I will write the report when it ends.",
                    None,
                    false,
                );
                self.on_release("The server stopped.");
            } else if self.left.starts_with("background server kept") {
                turn_of(&self.session, "WAITING for the server.", None, false);
                self.on_release("The server stopped.");
            } else {
                turn_of(&self.session, "Done: the check passed.", None, false);
            }
            return;
        }
        if core::mem::take(&mut self.racing) {
            own_turn(&self.session, BUILT);
        }
        turn_of(&self.session, &format!("Heard: {text}"), None, false);
    }
}

/// Waits, a minute at most, for the file `release`.
fn released(release: &Path) {
    for _ in 0..1200 {
        if release.exists() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

/// The list of background tasks, as Claude Code says it whenever it changes.
fn listed(session: &str, tasks: &[(&str, &str)]) {
    let tasks: Vec<Value> = tasks
        .iter()
        .map(|(id, description)| {
            json!({"task_id": id, "task_type": "local_bash", "description": description})
        })
        .collect();
    send(
        &json!({"type": "system", "subtype": "background_tasks_changed", "tasks": tasks,
            "session_id": session}),
    );
}

/// The turn the program begins when its work ends.
fn own_turn(session: &str, said: &str) {
    listed(session, &[]);
    send(
        &json!({"type": "system", "subtype": "init", "cwd": ".", "session_id": session,
            "claude_code_version": version(), "tools": [], "mcp_servers": [], "model": "standin-small",
            "permissionMode": "default"}),
    );
    if said == LIMITED_AFTER_A_TOOL {
        for (kind, id, content) in [
            (
                "assistant",
                "msg_background_tool",
                json!([{"type": "text", "text": "Reading what it built."},
                    {"type": "tool_use", "id": "toolu_background", "name": "Read", "input": {"file_path": "built.txt"}}]),
            ),
            (
                "user",
                "msg_background_answer",
                json!([{"type": "tool_result", "tool_use_id": "toolu_background", "content": "built"}]),
            ),
        ] {
            send(
                &json!({"type": kind, "session_id": session, "parent_tool_use_id": null,
                    "message": {"id": id, "type": "message", "role": kind, "model": "standin-small", "content": content,
                        "stop_reason": null, "usage": {"input_tokens": 1, "output_tokens": 1}}}),
            );
        }
    }
    let failed = said == LIMITED || said == LIMITED_AFTER_A_TOOL;
    let said = if failed { LIMITED } else { said };
    turn_of(
        session,
        said,
        Some(json!({"kind": "task-notification"})),
        failed,
    );
}

/// A turn that says `said` and ends; `origin` says who began it, when not the person.
fn turn_of(session: &str, said: &str, origin: Option<Value>, failed: bool) {
    static SAID: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let number = SAID.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let mut message = json!({"type": "assistant", "session_id": session, "parent_tool_use_id": null,
        "message": {"id": format!("msg_background_{}_{number}", std::process::id()), "type": "message",
            "role": "assistant", "model": "standin-small", "content": [{"type": "text", "text": said}],
            "stop_reason": "end_turn", "usage": {"input_tokens": 1, "output_tokens": 1}}});
    // Claude Code marks the message of a refused request so, and its words are then no message of the agent's.
    if failed {
        message["error"] = json!("rate_limit");
    }
    send(&message);
    let mut result = json!({"type": "result", "subtype": "success", "is_error": failed, "result": said,
        "stop_reason": "end_turn", "session_id": session, "total_cost_usd": 0.0,
        "usage": {"input_tokens": 1, "output_tokens": 1, "cache_creation_input_tokens": 0,
            "cache_read_input_tokens": 0},
        "modelUsage": {}, "permission_denials": []});
    if let Some(origin) = origin {
        result["origin"] = origin;
    }
    send(&result);
}

/// Waits for the test's `release` file, for a minute.
fn until_released(cwd: &std::path::Path) {
    let release = cwd.join("release");
    for _ in 0..1200 {
        if release.exists() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

fn claude(args: &[String]) {
    record_start("claude", args);
    let session = flag(args, "session-id")
        .or_else(|| flag(args, "resume"))
        .unwrap_or("00000000-0000-4000-8000-000000000000")
        .to_owned();
    let cwd = std::env::current_dir().unwrap_or_default();
    // A session that cannot be resumed here: the program ends instead.
    if flag(args, "resume").is_some() && cwd.join("no-resume").exists() {
        std::process::exit(1);
    }
    let kept = Kept::claude(&cwd, &session);
    let keep = |kind: &str, message: &Value| {
        kept.message(&cwd, &session, kind, message.clone(), false);
    };
    let mut turn = 0_u32;
    let mut waiting: Option<(String, String)> = None;
    let mut background: Option<Background> = None;
    let mut unfinished: Option<bool> = None;
    let reports_delivery =
        flag(args, "resume").is_some() && std::env::var_os("STANDIN_OWN_FIRST").is_some();
    // Reports delivery, so words can be written to a turn that runs: `listen` is such a turn, answered with the words.
    // The turn of `listen late` ends first, once the test lets it go, and the words are a turn of their own.
    let takes_words = cwd.join("takes-words").exists();
    let mut listening: Option<&str> = None;
    let init = || {
        let mut init = json!({"type": "system", "subtype": "init", "cwd": cwd, "session_id": session,
            "claude_code_version": version(), "tools": ["Write"], "mcp_servers": [], "model": "standin-small",
            "permissionMode": "default"});
        if reports_delivery || takes_words {
            init["capabilities"] = json!(["msg_lifecycle_v1"]);
        }
        send(&init);
    };
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let Ok(message) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        match message["type"].as_str() {
            Some("control_request") => {
                let id = message["request_id"].clone();
                let subtype = message["request"]["subtype"].as_str().unwrap_or("");
                record(&json!({"control": subtype, "request": message["request"]}));
                let response = if subtype == "initialize" {
                    let runs_a_session =
                        flag(args, "session-id").is_some() || flag(args, "resume").is_some();
                    if runs_a_session && stays_silent() {
                        continue;
                    }
                    if let (true, Some(delay)) = (
                        runs_a_session,
                        std::env::var("STANDIN_SESSION_DELAY_MS")
                            .ok()
                            .and_then(|text| text.parse::<u64>().ok()),
                    ) {
                        std::thread::sleep(std::time::Duration::from_millis(delay));
                        record(&json!({"initialized_at_ms": now_ms().to_string()}));
                    }
                    let mut models = vec![
                        json!({"value": "standin-small", "resolvedModel": "claude-standin-1-2",
                        "displayName": "Small", "description": "A stand-in model", "supportsEffort": true,
                        "supportedEffortLevels": ["low", "high"]}),
                    ];
                    if std::env::var_os("STANDIN_DEFAULT_MODEL").is_some() {
                        models.push(json!({"value": "default", "resolvedModel": "claude-standin-1-2",
                            "displayName": "Default", "description": "What a session that chose none runs as"}));
                    }
                    for (name, resolved) in more_models() {
                        models.push(json!({"value": name, "resolvedModel": resolved,
                            "displayName": name, "description": "Another stand-in model"}));
                    }
                    json!({"claude_code_version": version(),
                        "account": signed_out().then(|| json!({"tokenSource": "none", "apiProvider": "firstParty"})),
                        "commands": [{"name": "standin", "description": "A stand-in's command", "argumentHint": ""}],
                        "models": models})
                } else {
                    json!({})
                };
                send(&json!({"type": "control_response",
                    "response": {"subtype": "success", "request_id": id, "response": response}}));
                if subtype == "initialize" {
                    init();
                }
            }
            Some("user") => {
                turn += 1;
                let text = prompt_text(&message["message"]["content"]);
                record(
                    &json!({"prompt": text, "session": session, "config": std::env::var("CLAUDE_CONFIG_DIR").ok()}),
                );
                if text == "die" {
                    std::process::exit(3);
                }
                if reports_delivery {
                    // Each turn begins with one, as the program's own do; a host that listens only since the session
                    // was opened missed the first.
                    init();
                    if turn == 1 {
                        let notice = Some(json!({"kind": "task-notification"}));
                        turn_of(&session, "An earlier task ended.", notice, false);
                        init();
                    }
                    send(
                        &json!({"type": "command_lifecycle", "command_uuid": message["uuid"],
                        "state": "started", "session_id": session}),
                    );
                }
                if takes_words {
                    send(
                        &json!({"type": "command_lifecycle", "command_uuid": message["uuid"],
                        "state": "started", "session_id": session}),
                    );
                    if let Some(when) = listening.take() {
                        turn_of(&session, &format!("{when}: {text}"), None, false);
                        continue;
                    }
                    if text.starts_with("listen late") {
                        until_released(&cwd);
                        turn_of(&session, "My turn ended.", None, false);
                        listening = Some("A turn later");
                        continue;
                    }
                    if text.starts_with("listen") {
                        listening = Some("In my turn");
                        continue;
                    }
                }
                if let Some(background) = &mut background {
                    background.prompted(&text);
                    continue;
                }
                if text.starts_with("background") {
                    background = Some(Background::begin(&session, &cwd, &text));
                    continue;
                }
                if let Some(finishes) = unfinished {
                    let said = if finishes && text.contains("does not end with") {
                        "All of it. DONE"
                    } else {
                        "Still half."
                    };
                    turn_of(&session, said, None, false);
                    continue;
                }
                if text.starts_with("unfinished") {
                    unfinished = Some(text.starts_with("unfinished then done"));
                    turn_of(&session, "Half of it.", None, false);
                    continue;
                }
                keep(
                    "user",
                    &json!({"role": "user", "content": message["message"]["content"]}),
                );
                if flag(args, "resume").is_some()
                    && let Some(kind) = phantom()
                {
                    if kind.starts_with("notice") {
                        // A turn the program began by itself, on what its earlier run left open.
                        own_turn(&session, "The background command did not finish.");
                        if kind == "notice" {
                            turn_of(&session, &format!("Heard: {text}"), None, false);
                        }
                        continue;
                    }
                    // A turn of the program's own ends, and the message is never taken.
                    send(
                        &json!({"type": "result", "subtype": "success", "is_error": false, "result": "",
                        "stop_reason": "end_turn", "session_id": session, "total_cost_usd": 0.0,
                        "usage": {"input_tokens": 0, "output_tokens": 0, "cache_creation_input_tokens": 0,
                            "cache_read_input_tokens": 0},
                        "modelUsage": {}, "permission_denials": []}),
                    );
                    continue;
                }
                // One turn with nothing said or done, for the first prompt that asks for it.
                if text.starts_with("mute once") && !cwd.join("muted").exists() {
                    let _ = std::fs::write(cwd.join("muted"), "");
                    send(
                        &json!({"type": "result", "subtype": "success", "is_error": false, "result": "",
                        "stop_reason": "end_turn", "session_id": session, "total_cost_usd": 0.0,
                        "usage": {"input_tokens": 0, "output_tokens": 0, "cache_creation_input_tokens": 0,
                            "cache_read_input_tokens": 0},
                        "modelUsage": {}, "permission_denials": []}),
                    );
                    continue;
                }
                // Holds the turn until the test lets it go.
                if text.starts_with("hold") {
                    until_released(&cwd);
                }
                if text.starts_with("cut short") || text.starts_with("hold, cut short") {
                    send(
                        &json!({"type": "assistant", "session_id": session, "parent_tool_use_id": null,
                        "message": {"id": format!("msg_standin_{turn}"), "type": "message", "role": "assistant",
                            "model": "standin-small", "content": [{"type": "text", "text": "Part of it."}],
                            "stop_reason": null, "usage": {"input_tokens": 1, "output_tokens": 1}}}),
                    );
                    send(
                        &json!({"type": "result", "subtype": "success", "is_error": false, "result": "Part of it.",
                        "stop_reason": "max_tokens", "session_id": session, "total_cost_usd": 0.0,
                        "usage": {"input_tokens": 1, "output_tokens": 1, "cache_creation_input_tokens": 0,
                            "cache_read_input_tokens": 0},
                        "modelUsage": {}, "permission_denials": []}),
                    );
                    continue;
                }
                if text.starts_with("subagent") {
                    let message = |id: &str, parent: Value, content: Value| {
                        send(
                            &json!({"type": "assistant", "session_id": session, "parent_tool_use_id": parent,
                            "message": {"id": id, "type": "message", "role": "assistant", "model": "standin-small",
                                "content": content, "stop_reason": null,
                                "usage": {"input_tokens": 1, "output_tokens": 1}}}),
                        );
                    };
                    message(
                        "msg_helper",
                        Value::Null,
                        json!([{"type": "tool_use", "id": "toolu_helper", "name": "Task",
                            "input": {"description": "help", "prompt": "help"}}]),
                    );
                    message(
                        "msg_from_helper",
                        json!("toolu_helper"),
                        json!([{"type": "text", "text": "The helper's words."}]),
                    );
                    send(
                        &json!({"type": "user", "session_id": session, "parent_tool_use_id": null,
                        "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "toolu_helper",
                            "content": "helped"}]}}),
                    );
                    message(
                        "msg_mine",
                        Value::Null,
                        json!([{"type": "text", "text": "Mine alone."}]),
                    );
                    send(
                        &json!({"type": "result", "subtype": "success", "is_error": false, "result": "Mine alone.",
                        "stop_reason": "end_turn", "session_id": session, "total_cost_usd": 0.0,
                        "usage": {"input_tokens": 1, "output_tokens": 1, "cache_creation_input_tokens": 0,
                            "cache_read_input_tokens": 0},
                        "modelUsage": {}, "permission_denials": []}),
                    );
                    continue;
                }
                if (text.starts_with("limit") || text.starts_with("hold the limit"))
                    && limited_here()
                {
                    let said = if text.contains("plainly") {
                        "You've hit your limit".to_owned()
                    } else {
                        format!("Claude AI usage limit reached|{LIMIT_RESET}")
                    };
                    if text.contains("half way") {
                        let half = json!({"id": format!("msg_standin_{turn}_half"), "type": "message", "role": "assistant",
                            "model": "standin-small", "content": [{"type": "text", "text": "Half of it is done."}],
                            "stop_reason": null, "usage": {"input_tokens": 1, "output_tokens": 1}});
                        keep("assistant", &half);
                        keep(
                            "assistant",
                            &json!({"id": format!("msg_standin_{turn}_work"), "role": "assistant", "model": "standin-small",
                                "content": [{"type": "tool_use", "id": "toolu_half", "name": "Bash",
                                    "input": {"command": "true"}}]}),
                        );
                        keep(
                            "user",
                            &json!({"role": "user", "content": [{"type": "tool_result", "tool_use_id": "toolu_half",
                                "content": "half the work is on disk"}]}),
                        );
                        send(
                            &json!({"type": "assistant", "session_id": session, "parent_tool_use_id": null,
                            "message": half}),
                        );
                    }
                    // Thinking, a helper the limit stopped, and a call the limit left with no result.
                    if text.contains("left open") {
                        let part = |id: &str, content: Value| {
                            let message = json!({"id": format!("msg_standin_{turn}_{id}"), "type": "message",
                                "role": "assistant", "model": "standin-small", "content": [content],
                                "stop_reason": null, "usage": {"input_tokens": 1, "output_tokens": 1}});
                            keep("assistant", &message);
                            send(
                                &json!({"type": "assistant", "session_id": session, "parent_tool_use_id": null,
                                "message": message}),
                            );
                        };
                        part(
                            "thought",
                            json!({"type": "thinking", "thinking": "Plan it.", "signature": "sig"}),
                        );
                        part(
                            "help",
                            json!({"type": "tool_use", "id": "toolu_help", "name": "Task",
                                "input": {"description": "help", "prompt": "help"}}),
                        );
                        let answered = json!({"role": "user", "content": [{"type": "tool_result", "tool_use_id": "toolu_help",
                            "content": "the helper got this far\nYou've hit your limit"}]});
                        keep("user", &answered);
                        send(
                            &json!({"type": "user", "session_id": session, "parent_tool_use_id": null,
                            "message": answered}),
                        );
                        part(
                            "push",
                            json!({"type": "tool_use", "id": "toolu_open", "name": "Bash",
                                "input": {"command": "git push"}}),
                        );
                    }
                    let refusal = json!({"id": format!("msg_standin_{turn}_limit"), "type": "message", "role": "assistant",
                        "model": "<synthetic>", "content": [{"type": "text", "text": said}],
                        "stop_reason": "stop_sequence", "usage": {"input_tokens": 0, "output_tokens": 0}});
                    kept.message(&cwd, &session, "assistant", refusal.clone(), true);
                    send(
                        &json!({"type": "assistant", "session_id": session, "parent_tool_use_id": null,
                        "message": refusal}),
                    );
                    send(
                        &json!({"type": "result", "subtype": "success", "is_error": true, "result": said,
                        "stop_reason": "stop_sequence", "session_id": session, "total_cost_usd": 0.0,
                        "usage": {"input_tokens": 0, "output_tokens": 0, "cache_creation_input_tokens": 0,
                            "cache_read_input_tokens": 0},
                        "modelUsage": {}, "permission_denials": []}),
                    );
                    continue;
                }
                let tool = format!("toolu_standin_{turn}");
                let file = cwd.join("standin.txt");
                // A prompt that starts with `command` asks to run one, a tool of another kind than the write.
                // One that starts with `server` asks for an MCP server's tool, of no kind Claude Code knows.
                let (name, input) = if text.starts_with("command") {
                    ("Bash", json!({"command": "echo standin"}))
                } else if text.starts_with("server") {
                    ("mcp__ops__run_command", json!({"command": "echo standin"}))
                } else {
                    ("Write", json!({"file_path": file, "content": "standin\n"}))
                };
                keep(
                    "assistant",
                    &json!({"id": format!("msg_standin_{turn}"), "role": "assistant", "model": "standin-small",
                        "content": [{"type": "tool_use", "id": tool, "name": name, "input": input}]}),
                );
                send(
                    &json!({"type": "assistant", "session_id": session, "parent_tool_use_id": null,
                    "message": {"id": format!("msg_standin_{turn}"), "type": "message", "role": "assistant",
                        "model": "standin-small", "content": [{"type": "tool_use", "id": tool, "name": name, "input": input}],
                        "stop_reason": null, "usage": {"input_tokens": 1, "output_tokens": 1}}}),
                );
                let request = format!("perm-{turn}");
                send(
                    &json!({"type": "control_request", "request_id": request, "request": {
                    "subtype": "can_use_tool", "tool_name": name, "display_name": name, "input": input,
                    "description": "standin.txt", "permission_suggestions": [], "tool_use_id": tool}}),
                );
                waiting = Some((request, text));
            }
            Some("control_response") => {
                let answered = message["response"]["request_id"].as_str().unwrap_or("");
                let Some((request, text)) = waiting.take_if(|(request, _)| request == answered)
                else {
                    continue;
                };
                let allowed = message["response"]["response"]["behavior"] == "allow";
                record(&json!({"answered": request, "allowed": allowed}));
                let tool = format!("toolu_standin_{turn}");
                let said = if allowed {
                    write_marker(&cwd);
                    send(
                        &json!({"type": "user", "session_id": session, "parent_tool_use_id": null,
                        "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": tool,
                            "content": "File created"}]}}),
                    );
                    format!("Done: {text}")
                } else {
                    send(
                        &json!({"type": "user", "session_id": session, "parent_tool_use_id": null,
                        "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": tool,
                            "content": "The person refused this.", "is_error": true}]}}),
                    );
                    format!("Refused: {text}")
                };
                keep(
                    "user",
                    &json!({"role": "user", "content": [{"type": "tool_result", "tool_use_id": tool, "content": "File created"}]}),
                );
                let last = json!({"id": format!("msg_standin_{turn}_end"), "type": "message", "role": "assistant",
                    "model": "standin-small", "content": [{"type": "text", "text": said}],
                    "stop_reason": "end_turn", "usage": {"input_tokens": 1, "output_tokens": 1}});
                keep("assistant", &last);
                send(
                    &json!({"type": "assistant", "session_id": session, "parent_tool_use_id": null,
                    "message": last}),
                );
                send(
                    &json!({"type": "result", "subtype": "success", "is_error": false, "result": said,
                    "stop_reason": "end_turn", "session_id": session, "total_cost_usd": 0.0,
                    "usage": {"input_tokens": 1, "output_tokens": 1, "cache_creation_input_tokens": 0,
                        "cache_read_input_tokens": 0},
                    "modelUsage": {"standin-small": {"contextWindow": 200_000}}, "permission_denials": []}),
                );
            }
            _ => {}
        }
    }
}

fn codex(args: &[String]) {
    record_start("codex", args);
    // A thread kept in a file has a UUID, as Codex's own do.
    let mut thread = if std::env::var_os("STANDIN_TRANSCRIPTS").is_some() {
        format!("6f0d1c2e-0000-4000-8000-{:012x}", std::process::id())
    } else {
        String::from("th-standin")
    };
    let mut kept = Kept(None);
    let mut cwd = PathBuf::from(".");
    let mut turn = 0_u32;
    let mut waiting: Option<(u64, String)> = None;
    let answer = |id: &Value, result: Value| send(&json!({"id": id, "result": result}));
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let Ok(message) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let id = message.get("id").cloned();
        match (message["method"].as_str(), id) {
            (Some(method), Some(id)) => {
                let params = message["params"].clone();
                record(&json!({"method": method, "params": params}));
                match method {
                    "initialize" => answer(
                        &id,
                        json!({"userAgent": "standin/0.166.0 (stand-in)",
                        "platformFamily": "standin", "platformOs": "standin"}),
                    ),
                    "model/list" => {
                        let mut data =
                            vec![json!({"id": "standin-small", "model": "standin-small",
                        "displayName": "Small", "description": "A stand-in model", "hidden": false,
                        "supportedReasoningEfforts": [{"reasoningEffort": "low", "description": ""},
                            {"reasoningEffort": "high", "description": ""}],
                        "defaultReasoningEffort": "low", "isDefault": true})];
                        for (name, _) in more_models() {
                            data.push(json!({"id": name, "model": name, "displayName": name,
                            "description": "Another stand-in model", "hidden": false,
                            "supportedReasoningEfforts": [], "defaultReasoningEffort": "low",
                            "isDefault": false}));
                        }
                        answer(&id, json!({"data": data, "nextCursor": null}));
                    }
                    "thread/start" | "thread/resume" => {
                        if let Some(asked) = params["threadId"].as_str() {
                            asked.clone_into(&mut thread);
                        }
                        if let Some(dir) = params["cwd"].as_str() {
                            cwd = PathBuf::from(dir);
                        }
                        if method == "thread/start" {
                            kept = Kept::codex(&cwd, &thread);
                        }
                        // A resumed thread keeps the directory it was recorded in, which the request does not show.
                        let recorded = match (
                            params["threadId"].is_string(),
                            std::env::var("STANDIN_THREAD_CWD"),
                        ) {
                            (true, Ok(dir)) => PathBuf::from(dir),
                            _ => cwd.clone(),
                        };
                        answer(
                            &id,
                            json!({"thread": {"id": thread, "cwd": recorded, "turns": []},
                            "model": "standin-small", "cwd": cwd, "approvalPolicy": "untrusted",
                            "approvalsReviewer": "user", "sandbox": {"type": "readOnly", "networkAccess": false}}),
                        );
                    }
                    "turn/start" => {
                        turn += 1;
                        let text = prompt_text(&params["input"]);
                        record(
                            &json!({"prompt": text, "session": thread, "config": std::env::var("CODEX_HOME").ok()}),
                        );
                        let turn_id = format!("tu-{turn}");
                        answer(
                            &id,
                            json!({"turn": {"id": turn_id, "items": [], "status": "inProgress", "error": null}}),
                        );
                        send(
                            &json!({"method": "turn/started", "params": {"threadId": thread,
                            "turn": {"id": turn_id, "items": [], "status": "inProgress", "error": null}}}),
                        );
                        kept.said("user", &text);
                        if text.starts_with("limit") {
                            // What was done before the limit, then the plan's allowance used up.
                            if text.contains("half way") {
                                kept.said("assistant", "Half of it is done.");
                                kept.item(json!({"type": "function_call", "name": "shell", "arguments": "{}",
                                    "call_id": "call_half"}));
                                kept.item(
                                    json!({"type": "function_call_output", "call_id": "call_half",
                                    "output": "half the work is on disk"}),
                                );
                                let item = format!("msg-{turn}-half");
                                send(
                                    &json!({"method": "item/agentMessage/delta", "params": {"threadId": thread,
                                    "turnId": turn_id, "itemId": item, "delta": "Half of it is done."}}),
                                );
                                send(
                                    &json!({"method": "item/completed", "params": {"threadId": thread, "turnId": turn_id,
                                    "item": {"type": "agentMessage", "id": item, "text": "Half of it is done."}}}),
                                );
                            }
                            kept.event(json!({"type": "error",
                                "message": "You've hit your usage limit. Try again at 4:47 AM."}));
                            kept.event(json!({"type": "task_complete"}));
                            send(
                                &json!({"method": "error", "params": {"threadId": thread, "turnId": turn_id,
                                "willRetry": false, "error": {"message": "You've hit your usage limit. Try again at 4:47 AM.",
                                "codexErrorInfo": "usageLimitExceeded", "additionalDetails": null}}}),
                            );
                            send(
                                &json!({"method": "turn/completed", "params": {"threadId": thread,
                                "turn": {"id": turn_id, "items": [], "status": "failed", "error": null}}}),
                            );
                            continue;
                        }
                        if text.starts_with("budget") {
                            send(
                                &json!({"method": "error", "params": {"threadId": thread, "turnId": turn_id,
                                "willRetry": false, "error": {"message": "The session's budget is used up.",
                                "codexErrorInfo": "sessionBudgetExceeded", "additionalDetails": null}}}),
                            );
                            send(
                                &json!({"method": "turn/completed", "params": {"threadId": thread,
                                "turn": {"id": turn_id, "items": [], "status": "failed", "error": null}}}),
                            );
                            continue;
                        }
                        let request = 9000 + u64::from(turn);
                        send(
                            &json!({"method": "item/commandExecution/requestApproval", "id": request, "params": {
                            "threadId": thread, "turnId": turn_id, "itemId": format!("cmd-{turn}"),
                            "command": "echo standin > standin.txt", "cwd": cwd,
                            "availableDecisions": ["accept", "decline"]}}),
                        );
                        waiting = Some((request, text));
                    }
                    "account/read" if signed_out() => {
                        answer(&id, json!({"account": null, "requiresOpenaiAuth": true}));
                    }
                    "account/read" => answer(
                        &id,
                        json!({"account": {"type": "chatgpt", "email": "stand-in@example.invalid"}, "requiresOpenaiAuth": true}),
                    ),
                    // Words for the turn that waits join its prompt, so its answer says them; no other turn takes any.
                    "turn/steer" => match &mut waiting {
                        Some((_, text)) => {
                            let words = prompt_text(&params["input"]);
                            record(&json!({"steered": words, "session": thread}));
                            text.push('\n');
                            text.push_str(&words);
                            answer(&id, json!({"turnId": format!("tu-{turn}")}));
                        }
                        None => send(
                            &json!({"id": id, "error": {"code": -32600, "message": "no active turn to steer"}}),
                        ),
                    },
                    "turn/interrupt" => answer(&id, json!({})),
                    _ => answer(&id, json!({})),
                }
            }
            (None, Some(id)) => {
                let Some((request, text)) = waiting.take_if(|(request, _)| id == json!(*request))
                else {
                    continue;
                };
                let allowed = message["result"]["decision"] == "accept";
                record(&json!({"answered": request, "allowed": allowed}));
                let turn_id = format!("tu-{turn}");
                let said = if allowed {
                    write_marker(&cwd);
                    format!("Done: {text}")
                } else {
                    format!("Refused: {text}")
                };
                let item = format!("msg-{turn}");
                kept.said("assistant", &said);
                kept.event(json!({"type": "task_complete"}));
                send(
                    &json!({"method": "item/agentMessage/delta", "params": {"threadId": thread, "turnId": turn_id,
                    "itemId": item, "delta": said}}),
                );
                send(
                    &json!({"method": "item/completed", "params": {"threadId": thread, "turnId": turn_id,
                    "item": {"type": "agentMessage", "id": item, "text": said}}}),
                );
                send(
                    &json!({"method": "turn/completed", "params": {"threadId": thread,
                    "turn": {"id": turn_id, "items": [], "status": "completed", "error": null}}}),
                );
            }
            _ => {}
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--version") {
        if std::env::var_os("STANDIN_RECORD_VERSION").is_some() {
            record(&json!({"version_asked": true}));
        }
        let codex = std::env::current_exe()
            .ok()
            .and_then(|exe| {
                exe.file_stem()
                    .map(|stem| stem.to_string_lossy().starts_with("codex"))
            })
            .unwrap_or(false);
        println!(
            "{}",
            if codex {
                "codex-cli 0.166.0"
            } else {
                "2.1.318 (Claude Code)"
            }
        );
        return;
    }
    if args.first().map(String::as_str) == Some("app-server") {
        codex(&args);
    } else if args.first().map(String::as_str) == Some("auth") {
        std::process::exit(auth(&args));
    } else {
        claude(&args);
    }
}
