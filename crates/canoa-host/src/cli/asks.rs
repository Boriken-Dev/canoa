//! `canoa asks`: read, add, update, withdraw, answer, dismiss and poll waiting answers for what agents left ("For you").
//!
//! Works with or without a host running on the home:
//! - The person's `list`, `show`, `answer` and `dismiss` go through a running host's `@control` channel over the home's link pipe,
//!   so its windows are told at once; with none running they read and write the store themselves.
//! - `add`, `update`, `withdraw` and `waiting` run the agent's own code (`canoa_asks::tools`, `Asks`) on the store. A running host
//!   looks at the store on a timer and tells its windows and the person of what it finds there.
//!
//! Agent-written fields are untrusted text and are escaped with [`crate::run::said::shown`] when printed as plain text.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "files, clocks, env and streams are std's"
)]

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use cabuya::mux::{CloseReason, Limits, LinkStream as _, Mux, Side};
use canoa::session_service::{ControlCall, Refusal, ToolCall};
use canoa::typed;
use canoa_asks::config::Config as AsksConfig;
use canoa_asks::control as asks_control;
use canoa_asks::model::{
    AddArgs, AskView, Author, ChoiceArg, Delivery, Kind, PersonAnswer, PersonAsk, PersonDismiss,
    PersonList, PersonListReply, PersonRead, State, Told, UpdateArgs, WaitingReply, Wanted,
    WithdrawArgs, Word,
};
use canoa_asks::store::Asks;
use canoa_asks::tools::{self, Who};
use clap::{Args, Subcommand, ValueEnum};
use coqui_acp_api::guatiao::{FromValue, ToValue};
use coqui_acp_api::jsonrpc::{Carried, Outcome as RpcOutcome, Request, Response, RpcId};
use coqui_acp_api::mcp::{ToolContent, ToolResult};
use coqui_transport::Channel as _;
use data_encoding::HEXLOWER;
use sha2::{Digest as _, Sha256};

use super::args::{ConfigArgs, Format};
use super::commands::{load_or_default, print};
use super::{Failed, Front, home_of};
use crate::agent_mark;
use crate::home::Home;
use crate::run::said;
use crate::serve::linked::{self, DialError};

/// How long one control call to a running host waits for its answer.
const HOST_WAIT: Duration = Duration::from_secs(15);

/// Environment variable naming the session for external tools and hooks (`CANOA_ASKS_SESSION` by default).
fn session_env_name() -> String {
    format!("{}_ASKS_SESSION", canoa::brand::ENV_PREFIX)
}

/// `canoa asks`.
#[derive(Debug, Args)]
pub(super) struct AsksArgs {
    /// canoa.cfg, as `serve` reads it (used for `[host.services.asks]` limits).
    #[arg(long, global = true, env = canoa::brand::CONFIG)]
    pub(super) config: Option<String>,
    /// Print structs as JSON instead of plain text.
    #[arg(long, global = true)]
    pub(super) json: bool,
    #[command(subcommand)]
    pub(super) command: AsksCommand,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
pub(super) enum StateArg {
    Active,
    Open,
    Answered,
    Delivered,
    Withdrawn,
    Dismissed,
    All,
}

impl From<StateArg> for Wanted {
    fn from(value: StateArg) -> Self {
        match value {
            StateArg::Active => Self::Active,
            StateArg::Open => Self::Open,
            StateArg::Answered => Self::Answered,
            StateArg::Delivered => Self::Delivered,
            StateArg::Withdrawn => Self::Withdrawn,
            StateArg::Dismissed => Self::Dismissed,
            StateArg::All => Self::All,
        }
    }
}

#[derive(Clone, Copy, Debug, ValueEnum)]
pub(super) enum KindArg {
    Question,
    Todo,
    Review,
}

impl From<KindArg> for Kind {
    fn from(value: KindArg) -> Self {
        match value {
            KindArg::Question => Self::Question,
            KindArg::Todo => Self::Todo,
            KindArg::Review => Self::Review,
        }
    }
}

#[derive(Debug, Subcommand)]
pub(super) enum AsksCommand {
    /// List asks.
    List {
        /// Filter by state (all when omitted).
        #[arg(long, value_enum)]
        state: Option<StateArg>,
        /// Only asks of this workspace folder.
        #[arg(long)]
        workspace: Option<PathBuf>,
        /// Only asks of this session id.
        #[arg(long)]
        session: Option<String>,
        /// Words to look for in the title, details or meanwhile.
        #[arg(long)]
        words: Option<String>,
        /// Only open asks that are due now (not put off to a later time).
        #[arg(long)]
        due: bool,
        /// Maximum number of asks to print.
        #[arg(long)]
        limit: Option<u64>,
    },
    /// Show one ask in full.
    Show {
        /// The ask id (for example `a1`).
        id: String,
    },
    /// Add a new ask for the person while going on with work.
    Add {
        /// One-line title saying what you need from the person.
        title: String,
        /// Markdown details with everything needed to decide.
        #[arg(long)]
        details: Option<String>,
        /// What kind of ask this is (default: question).
        #[arg(long, value_enum)]
        kind: Option<KindArg>,
        /// A choice label the person can pick (repeat for several choices).
        #[arg(long = "choice", value_name = "LABEL")]
        choices: Vec<String>,
        /// Allow the person to pick more than one choice.
        #[arg(long)]
        multiple: bool,
        /// What you assumed and are going on with until the person answers.
        #[arg(long)]
        meanwhile: Option<String>,
        /// When the answer is needed (free text, e.g. "before the release").
        #[arg(long)]
        needed_by: Option<String>,
        /// A file path, URL or name the person should look at (repeat for several).
        #[arg(long = "ref", value_name = "REF")]
        references: Vec<String>,
        /// Workspace folder (defaults to CLAUDE_PROJECT_DIR, else the current directory).
        #[arg(long)]
        cwd: Option<PathBuf>,
        /// Session id (defaults to CANOA_ASKS_SESSION, else one made from the workspace).
        #[arg(long)]
        session: Option<String>,
    },
    /// Answer an open or answered ask as the person.
    Answer {
        /// The ask id (for example `a1`).
        id: String,
        /// Revision you read; reads the current revision when omitted.
        #[arg(long)]
        revision: Option<u64>,
        /// Choice id to pick (`1`, `2`, ...; repeat when multiple choices are allowed).
        #[arg(long = "choice", value_name = "CHOICE_ID")]
        choices: Vec<String>,
        /// Free-text answer.
        #[arg(long)]
        text: Option<String>,
    },
    /// Update an open ask (takes over the ask for this session).
    Update {
        /// The ask id (for example `a1`).
        id: String,
        /// Revision you read; reads the current revision when omitted.
        #[arg(long)]
        revision: Option<u64>,
        /// New title.
        #[arg(long)]
        title: Option<String>,
        /// New details (replaces the old).
        #[arg(long)]
        details: Option<String>,
        /// New choices (replaces the old; repeat for several).
        #[arg(long = "choice", value_name = "LABEL")]
        choices: Vec<String>,
        /// Whether multiple choices may be picked.
        #[arg(long)]
        multiple: Option<bool>,
        /// New assumption (empty string clears it).
        #[arg(long)]
        meanwhile: Option<String>,
        /// New needed-by text (empty string clears it).
        #[arg(long)]
        needed_by: Option<String>,
        /// New references (replaces the old; repeat for several).
        #[arg(long = "ref", value_name = "REF")]
        references: Vec<String>,
        /// Append an agent line to the ask's thread.
        #[arg(long)]
        say: Option<String>,
        /// Workspace folder (defaults to CLAUDE_PROJECT_DIR, else the current directory).
        #[arg(long)]
        cwd: Option<PathBuf>,
        /// Session id (defaults to CANOA_ASKS_SESSION, else one made from the workspace).
        #[arg(long)]
        session: Option<String>,
    },
    /// Withdraw an open ask with a reason.
    Withdraw {
        /// The ask id (for example `a1`).
        id: String,
        /// Why this ask no longer matters.
        reason: String,
        /// Revision you read; reads the current revision when omitted.
        #[arg(long)]
        revision: Option<u64>,
        /// Workspace folder (defaults to CLAUDE_PROJECT_DIR, else the current directory).
        #[arg(long)]
        cwd: Option<PathBuf>,
        /// Session id (defaults to CANOA_ASKS_SESSION, else one made from the workspace).
        #[arg(long)]
        session: Option<String>,
    },
    /// Dismiss an open or answered ask as the person ("decide for yourself").
    Dismiss {
        /// The ask id (for example `a1`).
        id: String,
        /// Revision you read; reads the current revision when omitted.
        #[arg(long)]
        revision: Option<u64>,
        /// Optional note for the agent.
        #[arg(long)]
        text: Option<String>,
    },
    /// Print the answers the person gave that this session has not been given yet, for a prompt or stop hook of a program Canoa
    /// does not run, and count them given. Prints nothing when none wait.
    Waiting {
        /// Workspace folder (defaults to CLAUDE_PROJECT_DIR, else the current directory).
        #[arg(long)]
        cwd: Option<PathBuf>,
        /// Session id (defaults to CANOA_ASKS_SESSION, else one made from the workspace).
        #[arg(long)]
        session: Option<String>,
        /// Inspect waiting answers without marking them delivered.
        #[arg(long)]
        peek: bool,
        /// For a stop hook: say what waits on standard error and end with status 2, which Claude Code and Codex hand to the agent
        /// before it stops. A prompt hook needs no flag: what a command prints is added to the prompt.
        #[arg(long, conflicts_with = "json")]
        stop_hook: bool,
    },
}

pub(super) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
        })
}

/// Reads `[host.services.asks]` from `config` (or defaults when no file exists).
pub(super) fn asks_config(config: Option<&str>, front: &dyn Front) -> Result<AsksConfig, Failed> {
    let args = ConfigArgs {
        config: config.map(str::to_owned),
        format: Format::Text,
    };
    let loaded = load_or_default(&args, front)?;
    AsksConfig::from_table(loaded.services.get(canoa_asks::SERVICE).map(String::as_str))
        .map_err(Failed::usage)
}

/// Opens the home's asks store directly (`<home>/asks/asks.sqlite3`).
pub(super) fn open_asks(home: &Home) -> Result<std::sync::Arc<Asks>, Failed> {
    Asks::open(&home.dir().join(canoa_asks::SERVICE)).map_err(Failed::run)
}

/// Settles which workspace and which session an external command or MCP server speaks for, without asking the agent.
///
/// The workspace is `cwd`, else `CLAUDE_PROJECT_DIR` (which Claude Code gives its MCP servers and hooks alike), else the current
/// directory, spelled by [`canoa_asks::workspace::key`]. The session is `session`, else `CANOA_ASKS_SESSION`, else one made from
/// the workspace: an MCP server and a hook of one program see different environments, so a harness's own session variable
/// would give them two queues, and an answer to an ask of an ended conversation would reach nobody. `agent` is left `None`:
/// Canoa cannot start a turn in such a program.
pub(super) fn resolve_who(cwd: Option<&Path>, session: Option<&str>) -> Result<Who, Failed> {
    let dir = match cwd {
        Some(dir) => dir.to_path_buf(),
        None => match env_nonempty("CLAUDE_PROJECT_DIR") {
            Some(dir) => PathBuf::from(dir),
            None => std::env::current_dir().map_err(Failed::run)?,
        },
    };
    let workspace = canoa_asks::workspace::key(&dir.to_string_lossy());
    let chosen = session
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
        .or_else(|| env_nonempty(&session_env_name()))
        .unwrap_or_else(|| external_session(&workspace));
    Ok(Who {
        session: chosen,
        workspace,
        agent: None,
    })
}

fn env_nonempty(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

/// Deterministic external session id for `workspace`: `ext:<first 16 hex chars of sha256(workspace)>`.
pub(super) fn external_session(workspace: &str) -> String {
    let digest = Sha256::digest(workspace.as_bytes());
    let hex = HEXLOWER.encode(&digest[..8]);
    format!("ext:{hex}")
}

/// What trying to reach a running host on `home` produced.
pub(super) enum HostCall<R> {
    /// The running host answered.
    Answered(Result<R, Failed>),
    /// No host is listening on this home; fall back to the store on disk.
    NotRunning,
    /// A host runs and refused this process (e.g. a process started by an agent).
    Refused(String),
}

/// Sends one control call `method` with JSON-encoded `encoded` parameters to the running host on `home`, if one listens.
pub(super) fn call_host_encoded(
    home: &Home,
    method: &str,
    encoded: &str,
) -> Result<HostCall<String>, Failed> {
    let carried = serde_json::from_str::<Carried>(encoded).map_err(Failed::run)?;
    let request = Request::new(RpcId::Number(1), method, Some(carried));
    let wire = serde_json::to_vec(&request).map_err(Failed::run)?;
    let dialed = linked::dial(home, |sealed| {
        let mut limits = Limits::default();
        limits.max_message = crate::config::DEFAULT_MAX_MESSAGE_BYTES;
        let mut outcome: Result<Vec<u8>, Failed> = Err(Failed::run(
            "the link to the running host ended without an answer",
        ));
        Mux::run(sealed, Side::Dialed, limits, None, |mux| {
            let stream = match mux.open(crate::control::NAME) {
                Ok(stream) => stream,
                Err(error) => {
                    outcome = Err(Failed::run(format!(
                        "the running host refused the control stream: {error}"
                    )));
                    return;
                }
            };
            if let Err(error) = stream.send_within(&wire, HOST_WAIT) {
                outcome = Err(Failed::run(format!(
                    "could not send to the running host: {error}"
                )));
                stream.close_with(CloseReason::Broken, "");
                return;
            }
            match stream.receive(Some(HOST_WAIT)) {
                Ok(Some(bytes)) => outcome = Ok(bytes),
                Ok(None) => {}
                Err(error) => {
                    outcome = Err(Failed::run(format!(
                        "the running host did not answer: {error}"
                    )));
                }
            }
            stream.close_with(CloseReason::Done, "");
        });
        outcome
    });
    match dialed {
        Ok(Ok(bytes)) => {
            let response = serde_json::from_slice::<Response<Carried, Carried>>(&bytes)
                .map_err(Failed::run)?;
            match response.outcome {
                RpcOutcome::Error(error) => {
                    let failed = if error.code == -32602 {
                        Failed::usage(error.message)
                    } else {
                        Failed::run(error.message)
                    };
                    Ok(HostCall::Answered(Err(failed)))
                }
                RpcOutcome::Result(value) => {
                    let text = serde_json::to_string(&value).map_err(Failed::run)?;
                    Ok(HostCall::Answered(Ok(text)))
                }
            }
        }
        Ok(Err(failed)) => Ok(HostCall::Answered(Err(failed))),
        Err(DialError::NotListening) => Ok(HostCall::NotRunning),
        Err(DialError::Refused(why)) => Ok(HostCall::Refused(why)),
        Err(DialError::Failed(why)) => {
            tracing::debug!("running host could not be reached for {method}: {why}");
            Ok(HostCall::NotRunning)
        }
    }
}

/// Sends one typed control call `method` with `params` to the running host on `home`, if one listens.
fn call_host<P: ToValue, R: FromValue>(
    home: &Home,
    method: &str,
    params: &P,
) -> Result<HostCall<R>, Failed> {
    let encoded = typed::to_json(params).map_err(Failed::run)?;
    match call_host_encoded(home, method, &encoded)? {
        HostCall::Answered(Ok(text)) => {
            let decoded: R = typed::from_json(&text).map_err(Failed::run)?;
            Ok(HostCall::Answered(Ok(decoded)))
        }
        HostCall::Answered(Err(failed)) => Ok(HostCall::Answered(Err(failed))),
        HostCall::NotRunning => Ok(HostCall::NotRunning),
        HostCall::Refused(why) => Ok(HostCall::Refused(why)),
    }
}

/// Runs a person control method: through the running host when one is up, else directly on the store.
/// When `person_only` is true, refuses processes marked as started by an agent (`CANOA_AGENT_STARTED`) or refused by the host.
fn run_control<P: ToValue, R: FromValue>(
    home: &Home,
    method: &str,
    params: &P,
    person_only: bool,
) -> Result<R, Failed> {
    if person_only && agent_mark::carried() {
        return Err(Failed::run(format!(
            "only the person answers or dismisses an ask: {} is set here",
            agent_mark::NAME
        )));
    }
    let full = format!("{}/{method}", canoa_asks::SERVICE);
    match call_host::<P, R>(home, &full, params)? {
        HostCall::Answered(answer) => return answer,
        HostCall::Refused(why) if person_only => return Err(Failed::run(why)),
        HostCall::Refused(_) | HostCall::NotRunning => {}
    }
    let asks = open_asks(home)?;
    let encoded = typed::to_json(params).map_err(Failed::run)?;
    let call = ControlCall::new(method, encoded);
    let handled = asks_control::run(&asks, &call, now_ms());
    if let Some(why) = handled.reply.refusal {
        let message = handled
            .reply
            .message
            .unwrap_or_else(|| "the request was refused".to_owned());
        return Err(match why {
            Refusal::BadParams => Failed::usage(message),
            Refusal::NotFound | Refusal::Refused => Failed::run(message),
        });
    }
    let text = handled.reply.result.unwrap_or_else(|| "{}".to_owned());
    typed::from_json(&text).map_err(Failed::run)
}

/// Runs one `canoa asks` subcommand.
pub(super) fn run(args: &AsksArgs, front: &dyn Front) -> Result<(), Failed> {
    let home = home_of(front)?;
    match &args.command {
        AsksCommand::List {
            state,
            workspace,
            session,
            words,
            due,
            limit,
        } => {
            let params = PersonList {
                state: state.map(Wanted::from),
                workspace: workspace
                    .as_deref()
                    .map(|dir| canoa_asks::workspace::key(&dir.to_string_lossy())),
                session: session.clone(),
                words: words.clone(),
                due: (*due).then_some(true),
                limit: *limit,
            };
            let reply: PersonListReply = run_control(&home, "list", &params, false)?;
            if args.json {
                print_json(front, &typed::to_json(&reply).map_err(Failed::run)?)
            } else {
                print_list(front, &reply)
            }
        }
        AsksCommand::Show { id } => {
            let reply: PersonAsk =
                run_control(&home, "read", &PersonRead { id: id.clone() }, false)?;
            if args.json {
                print_json(front, &typed::to_json(&reply).map_err(Failed::run)?)
            } else {
                print_ask(front, &reply.ask)
            }
        }
        AsksCommand::Add {
            title,
            details,
            kind,
            choices,
            multiple,
            meanwhile,
            needed_by,
            references,
            cwd,
            session,
        } => {
            let config = asks_config(args.config.as_deref(), front)?;
            let who = resolve_who(cwd.as_deref(), session.as_deref())?;
            let add_args = AddArgs {
                title: title.clone(),
                details: details.clone(),
                kind: kind.map(Kind::from),
                choices: (!choices.is_empty()).then(|| {
                    choices
                        .iter()
                        .map(|label| ChoiceArg {
                            label: label.clone(),
                            detail: None,
                            recommended: None,
                        })
                        .collect()
                }),
                multiple: (*multiple).then_some(true),
                meanwhile: meanwhile.clone(),
                needed_by: needed_by.clone(),
                references: (!references.is_empty()).then(|| references.clone()),
            };
            run_agent_tool(&home, &config, &who, "ask_add", &add_args, args.json, front)
        }
        AsksCommand::Answer {
            id,
            revision,
            choices,
            text,
        } => {
            let rev = match revision {
                Some(rev) => *rev,
                None => current_revision(&home, id)?,
            };
            let params = PersonAnswer {
                id: id.clone(),
                revision: rev,
                choices: (!choices.is_empty()).then(|| choices.clone()),
                text: text.clone(),
            };
            let reply: PersonAsk = run_control(&home, "answer", &params, true)?;
            if args.json {
                print_json(front, &typed::to_json(&reply).map_err(Failed::run)?)
            } else {
                print_ask(front, &reply.ask)
            }
        }
        AsksCommand::Update {
            id,
            revision,
            title,
            details,
            choices,
            multiple,
            meanwhile,
            needed_by,
            references,
            say,
            cwd,
            session,
        } => {
            let config = asks_config(args.config.as_deref(), front)?;
            let who = resolve_who(cwd.as_deref(), session.as_deref())?;
            let rev = match revision {
                Some(rev) => *rev,
                None => current_revision(&home, id)?,
            };
            let update_args = UpdateArgs {
                id: id.clone(),
                revision: rev,
                title: title.clone(),
                details: details.clone(),
                choices: (!choices.is_empty()).then(|| {
                    choices
                        .iter()
                        .map(|label| ChoiceArg {
                            label: label.clone(),
                            detail: None,
                            recommended: None,
                        })
                        .collect()
                }),
                multiple: *multiple,
                meanwhile: meanwhile.clone(),
                needed_by: needed_by.clone(),
                references: (!references.is_empty()).then(|| references.clone()),
                say: say.clone(),
            };
            run_agent_tool(
                &home,
                &config,
                &who,
                "ask_update",
                &update_args,
                args.json,
                front,
            )
        }
        AsksCommand::Withdraw {
            id,
            reason,
            revision,
            cwd,
            session,
        } => {
            let config = asks_config(args.config.as_deref(), front)?;
            let who = resolve_who(cwd.as_deref(), session.as_deref())?;
            let rev = match revision {
                Some(rev) => *rev,
                None => current_revision(&home, id)?,
            };
            let withdraw_args = WithdrawArgs {
                id: id.clone(),
                revision: rev,
                reason: reason.clone(),
            };
            run_agent_tool(
                &home,
                &config,
                &who,
                "ask_withdraw",
                &withdraw_args,
                args.json,
                front,
            )
        }
        AsksCommand::Dismiss { id, revision, text } => {
            let rev = match revision {
                Some(rev) => *rev,
                None => current_revision(&home, id)?,
            };
            let params = PersonDismiss {
                id: id.clone(),
                revision: rev,
                text: text.clone(),
            };
            let reply: PersonAsk = run_control(&home, "dismiss", &params, true)?;
            if args.json {
                print_json(front, &typed::to_json(&reply).map_err(Failed::run)?)
            } else {
                print_ask(front, &reply.ask)
            }
        }
        AsksCommand::Waiting {
            cwd,
            session,
            peek,
            stop_hook,
        } => {
            let who = resolve_who(cwd.as_deref(), session.as_deref())?;
            let form = match (args.json, *stop_hook) {
                (true, _) => Form::Json,
                (false, true) => Form::StopHook,
                (false, false) => Form::Text,
            };
            run_waiting(&home, &who.session, *peek, form, front)
        }
    }
}

/// Prints one line of JSON with no character in it that a terminal acts on: an agent wrote some of its words.
fn print_json(front: &dyn Front, line: &str) -> Result<(), Failed> {
    print(front, &said::json_line(line))
}

fn current_revision(home: &Home, id: &str) -> Result<u64, Failed> {
    let reply: PersonAsk = run_control(home, "read", &PersonRead { id: id.to_owned() }, false)?;
    u64::try_from(reply.ask.revision).map_err(|_| Failed::run("ask revision is negative"))
}

/// Runs one of the `canoa-asks` agent tools (`ask_add`, `ask_update`, `ask_withdraw`) over the store by the same code as the
/// session service and `canoa mcp-asks`, and counts the answers it carried as given once they are printed.
fn run_agent_tool<A: ToValue>(
    home: &Home,
    config: &AsksConfig,
    who: &Who,
    tool: &str,
    args: &A,
    json: bool,
    front: &dyn Front,
) -> Result<(), Failed> {
    let asks = open_asks(home)?;
    let encoded = typed::to_json(args).map_err(Failed::run)?;
    let call = ToolCall::new(tool, encoded)
        .in_session(Some(who.session.clone()), Vec::new())
        .in_folder(Some(who.workspace.clone()))
        .in_agent(who.agent.clone());
    let now = now_ms();
    let done = tools::run(&asks, config, who, &call, now);
    let result = done
        .result
        .unwrap_or_else(|| ToolResult::refused("the service gave no answer"));
    let text = result_text(&result);
    let written = if json {
        print_json(front, &text)
    } else if result.is_error {
        Err(Failed::run(text.clone()))
    } else {
        print_tool_outcome(front, &text)
    };
    if let Some(receipt) = &done.receipt
        && let Err(why) = tools::written_to_agent(&asks, receipt, written.is_ok(), now_ms())
    {
        tracing::warn!("{why}");
        front.say(&why);
    }
    if result.is_error && json {
        written?;
        return Err(Failed::run(text));
    }
    written
}

fn result_text(result: &ToolResult) -> String {
    result
        .content
        .iter()
        .filter_map(|part| match part {
            ToolContent::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// How `canoa asks waiting` says what waits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Form {
    Text,
    Json,
    /// On standard error, ending with status 2: the form a stop hook's words reach the agent in.
    StopHook,
}

/// Says what waits for `session` and marks it given (unless `peek`); an answer that could not be said stays waiting.
fn run_waiting(
    home: &Home,
    session: &str,
    peek: bool,
    form: Form,
    front: &dyn Front,
) -> Result<(), Failed> {
    // No store yet is nothing waiting, and a hook run in a folder nobody left anything in makes none.
    let kept = home
        .dir()
        .join(canoa_asks::SERVICE)
        .join(canoa_asks::store::FILE)
        .exists();
    let asks = kept.then(|| open_asks(home)).transpose()?;
    let (claim, taken) = match &asks {
        None => (None, Vec::new()),
        Some(asks) if peek => {
            let rows = asks.of_session(None, session).map_err(Failed::run)?;
            let waiting = rows
                .into_iter()
                .filter(|ask| ask.waiting() && ask.sending == canoa_asks::model::Sending::Idle)
                .collect();
            (None, waiting)
        }
        Some(asks) => {
            let (claim, taken) = asks
                .take_told(None, session, now_ms())
                .map_err(|fail| Failed::run(format!("{fail:?}")))?;
            (Some(claim), taken)
        }
    };
    let told: Vec<Told> = taken.iter().map(tools::told_of).collect();
    let printed = match form {
        Form::Json => {
            let reply = WaitingReply {
                session: session.to_owned(),
                note: (!told.is_empty()).then(|| tools::NOTE.to_owned()),
                from_the_person: told.clone(),
            };
            print_json(front, &typed::to_json(&reply).map_err(Failed::run)?)
        }
        Form::Text if !told.is_empty() => print(front, &waiting_text(&told)),
        Form::StopHook if !told.is_empty() => front
            .write_err(&waiting_text(&told))
            .map_err(|error| Failed::run(error.to_string())),
        Form::Text | Form::StopHook => Ok(()),
    };
    if let (Some(asks), Some(claim)) = (&asks, claim)
        && !taken.is_empty()
    {
        let moved = if printed.is_ok() {
            asks.confirm(None, session, claim, now_ms())
        } else {
            asks.unconfirm(None, session, claim, now_ms())
        };
        if let Err(why) = moved {
            tracing::warn!("what waited could not be marked: {why:?}");
            front.say(&format!("what waited could not be marked: {why:?}"));
        }
    }
    printed?;
    if form == Form::StopHook && !told.is_empty() {
        return Err(Failed {
            status: 2,
            why: String::new(),
        });
    }
    Ok(())
}

fn state_label(state: State) -> &'static str {
    match state {
        State::Open => "open",
        State::Answered => "answered",
        State::Delivered => "delivered",
        State::Withdrawn => "withdrawn",
        State::Dismissed => "dismissed",
    }
}

fn kind_label(kind: Kind) -> &'static str {
    match kind {
        Kind::Question => "question",
        Kind::Todo => "todo",
        Kind::Review => "review",
    }
}

fn delivery_label(delivery: Delivery) -> &'static str {
    match delivery {
        Delivery::Nothing => "nothing",
        Delivery::Waiting => "waiting",
        Delivery::Sending => "sending",
        Delivery::NotConfirmed => "not_confirmed",
        Delivery::Given => "given",
    }
}

fn print_list(front: &dyn Front, reply: &PersonListReply) -> Result<(), Failed> {
    if reply.asks.is_empty() {
        return print(front, "no asks");
    }
    for ask in &reply.asks {
        let waiting = if ask.waiting { " [waiting]" } else { "" };
        print(
            front,
            &format!(
                "{:<5} {:<9} {:<8} r{:<2} {}{}",
                ask.id,
                state_label(ask.state),
                kind_label(ask.kind),
                ask.revision,
                said::shown(&ask.title),
                waiting,
            ),
        )?;
    }
    Ok(())
}

fn print_ask(front: &dyn Front, ask: &AskView) -> Result<(), Failed> {
    print(front, &format!("{}  {}", ask.id, said::shown(&ask.title)))?;
    print(
        front,
        &format!(
            "state: {}  delivery: {}  kind: {}  revision: {}",
            state_label(ask.state),
            delivery_label(ask.delivery),
            kind_label(ask.kind),
            ask.revision
        ),
    )?;
    if !ask.workspace.is_empty() {
        print(
            front,
            &format!("workspace: {}", said::shown(&ask.workspace)),
        )?;
    }
    print(front, &format!("session: {}", said::shown(&ask.session)))?;
    if !ask.details.is_empty() {
        print(front, "")?;
        print(front, &said::shown(&ask.details))?;
    }
    if !ask.choices.is_empty() {
        print(front, "")?;
        print(
            front,
            if ask.multiple {
                "choices (multiple):"
            } else {
                "choices:"
            },
        )?;
        for choice in &ask.choices {
            let rec = if choice.recommended {
                " (recommended)"
            } else {
                ""
            };
            print(
                front,
                &format!("  {}. {}{}", choice.id, said::shown(&choice.label), rec),
            )?;
            if let Some(detail) = &choice.detail {
                print(front, &format!("     {}", said::shown(detail)))?;
            }
        }
    }
    if let Some(meanwhile) = &ask.meanwhile {
        print(front, &format!("meanwhile: {}", said::shown(meanwhile)))?;
    }
    if let Some(needed_by) = &ask.needed_by {
        print(front, &format!("needed_by: {}", said::shown(needed_by)))?;
    }
    if !ask.references.is_empty() {
        let refs: Vec<String> = ask.references.iter().map(|r| said::shown(r)).collect();
        print(front, &format!("references: {}", refs.join(", ")))?;
    }
    if let Some(answer) = &ask.answer {
        let mut parts = Vec::new();
        if !answer.choices.is_empty() {
            parts.push(format!("choices [{}]", answer.choices.join(", ")));
        }
        if let Some(text) = &answer.text {
            parts.push(said::shown(text));
        }
        print(front, &format!("answer: {}", parts.join(" — ")))?;
    }
    if let Some(reason) = &ask.reason {
        print(front, &format!("reason: {}", said::shown(reason)))?;
    }
    if let Some(held) = &ask.held {
        print(front, &format!("held: {}", said::shown(held)))?;
    }
    if !ask.thread.is_empty() {
        print(front, "thread:")?;
        for line in &ask.thread {
            let who = match line.by {
                Author::Agent => "agent",
                Author::Person => "person",
            };
            print(front, &format!("  {who}: {}", said::shown(&line.text)))?;
        }
    }
    Ok(())
}

/// Decoded form of `Sent<AskReply>` printed cleanly in plain text for `add`/`update`/`withdraw`.
#[derive(FromValue)]
#[map(crate = ::coqui_acp_api::guatiao)]
struct ToolAskSent {
    ask: AskView,
    #[map(default)]
    from_the_person: Vec<Told>,
}

fn print_tool_outcome(front: &dyn Front, json_text: &str) -> Result<(), Failed> {
    let sent: ToolAskSent = typed::from_json(json_text).map_err(Failed::run)?;
    print_ask(front, &sent.ask)?;
    if !sent.from_the_person.is_empty() {
        print(front, "")?;
        print(front, &waiting_text(&sent.from_the_person))?;
    }
    Ok(())
}

/// The person's words as plain text, with what to make of them first.
fn waiting_text(told: &[Told]) -> String {
    let mut lines = vec![tools::NOTE.to_owned()];
    for each in told {
        let what = match each.what {
            Word::Answered => "answered",
            Word::Dismissed => "dismissed (decide for yourself)",
            Word::Asked => "follow-up question",
        };
        lines.push(format!(
            "\n{} ({what}): {}",
            each.id,
            said::shown(&each.title)
        ));
        if !each.picked.is_empty() {
            let labels: Vec<String> = each
                .picked
                .iter()
                .map(|c| format!("{} ({})", c.id, said::shown(&c.label)))
                .collect();
            lines.push(format!("  picked: {}", labels.join(", ")));
        }
        if let Some(text) = &each.text {
            lines.push(format!("  wrote: {}", said::shown(text)));
        }
        for line in &each.follow_ups {
            lines.push(format!("  follow-up: {}", said::shown(line)));
        }
    }
    lines.join("\n")
}
