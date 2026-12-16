//! The `memory` session service: the five tools for an agent's sessions, the question a change under the right `ask` puts to the
//! person, and the control methods `memory/list`, `memory/read`, `memory/write`, `memory/forget`, `memory/clear` and
//! `memory/context`.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "digests and files are std's"
)]

use std::sync::Arc;

use canoa::reach::HostReach;
use canoa::session_service::{
    Answer, Context, ControlCall, ControlReply, Outcome, Question, Refusal as Why, Resume,
    ServiceHost, ServiceInfo, SessionService, SkillFile, ToolCall, ToolInfo,
};
use coqui_acp_api::guatiao::library::ProviderError;
use coqui_acp_api::guatiao::{Provider, Status as Code};
use coqui_acp_api::mcp::ToolResult;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest as _, Sha256};

use crate::files::FileStore;
use crate::host::{Caller, Config, SCOPE, ServiceHost as Host};
use crate::json::Json;
use crate::model::{Asked, Asking, Memory, MemoryStore as _};
use crate::rank::{Query, rank, summaries_block};
use crate::tools::{Reply, Tools, record_json};

/// The service's id: the key of its table (`[host.services.memory]`) and the namespace of its control methods.
pub const SERVICE: &str = "memory";
/// The MCP server a session is given, and the skill that says when to use it.
pub const SERVER_NAME: &str = canoa::brand::MEMORY_SERVER;
const SKILL: &str = include_str!("canoa-memory.md");

/// What the start of a conversation says of the summaries block that follows.
const LEAD: &str =
    "Your memory of the person, newest first; read one with memory_read when you need it.";

/// The memory service: what an agent keeps of the person, to its sessions.
#[derive(Default, Debug, Clone, Copy, Provider)]
#[provider(SessionService, id = "memory", crate = ::coqui_acp_api::guatiao)]
pub struct MemoryService;

/// The input schemas of the five tools, as the contract lists them.
fn tool_infos() -> Vec<ToolInfo> {
    let object = |properties: &str, required: &str| {
        // typed-boundary: free-form a tool's input schema is a JSON Schema document the host forwards as text
        format!(
            r#"{{"type":"object","additionalProperties":false,"properties":{properties},"required":[{required}]}}"#
        )
    };
    vec![
        ToolInfo::new(
            "memory_search",
            "Find the person's memories by words (any of them matches, best first), narrowed by kind, topics, words of the title \
             and scope; with no words, the newest. Answers ids, titles and summaries, never the text. Read only.",
            object(
                r#"{"words":{"type":"string","description":"Words to look for in the title, summary, topics and text; a memory holding any of them matches, best first. Left out, the newest are listed."},"kind":{"type":"string","description":"Only memories of this kind."},"topics":{"type":"array","items":{"type":"string"},"description":"Only memories on each of these topics, whatever their case."},"title":{"type":"string","description":"Only memories whose title holds each of these words."},"scope":{"type":"string","description":"Only this scope; left out, every scope you may read."}}"#,
                "",
            ),
        ),
        ToolInfo::new(
            "memory_read",
            "Read one memory whole: its text, revision, who made it and its marks. Read only.",
            object(
                r#"{"id":{"type":"string","description":"The memory's ID, as memory_search gave it."}}"#,
                r#""id""#,
            ),
        ),
        ToolInfo::new(
            "memory_write",
            "Keep a new memory, or a new revision of one (name its id and the revision you read). It writes the whole memory: a \
             summary or topics you leave out are gone. A memory that moved on since you read it is refused as stale: read it \
             again and change what it holds now.",
            object(
                r#"{"id":{"type":"string","description":"The memory to change; leave it out for a new one."},"revision":{"type":"integer","minimum":1,"description":"The revision you read; required with id, and only with id."},"scope":{"type":"string","description":"For a new memory, where it goes; the host's default when left out. With id, only its own scope."},"kind":{"type":"string","description":"For a new memory, its kind; memory when left out. With id, only its own kind."},"title":{"type":"string","description":"A short title; it may repeat."},"summary":{"type":["string","null"],"description":"One line saying what it is for."},"topics":{"type":"array","items":{"type":"string"},"description":"Free words a search uses; the whole new list."},"text":{"type":"string","description":"The whole new text."}}"#,
                r#""title","text""#,
            ),
        ),
        ToolInfo::new(
            "memory_forget",
            "Forget a memory and every revision of it, naming the revision you read.",
            object(
                r#"{"id":{"type":"string"},"revision":{"type":"integer","minimum":1,"description":"The revision you read."}}"#,
                r#""id","revision""#,
            ),
        ),
        ToolInfo::new(
            "memory_versions",
            "Read the revisions kept before a memory's current one, newest first. Read only.",
            object(r#"{"id":{"type":"string"}}"#, r#""id""#),
        ),
    ]
}

fn host_of(context: &Context) -> Result<Arc<dyn ServiceHost>, ProviderError> {
    canoa::session_service::host(context)
        .ok_or_else(|| ProviderError::new(Code::GUATIAO_ERR_GONE, "this host is gone"))
}

/// The folder of the memories, the table of `[host.services.memory]` and the host of one call.
struct Open {
    store: FileStore,
    config: Config,
}

impl Open {
    fn of(host: &dyn ServiceHost) -> Result<Self, String> {
        let config = Config::parse(&host.config(SERVICE)?)?;
        let store = FileStore::new(host.state_dir(SERVICE)?);
        Ok(Self { store, config })
    }

    fn host(&self) -> Result<Host, String> {
        Host::new(self.store.clone(), &self.config)
    }
}

/// The text of a change as the person is asked about it, cut so a long memory is not a long card.
fn card(asking: &Asking) -> (String, String, String) {
    fn cut(text: &str) -> String {
        const MAX: usize = 1500;
        if text.chars().count() <= MAX {
            return text.to_owned();
        }
        let mut out: String = text.chars().take(MAX).collect();
        out.push('…');
        out
    }
    let title = match (asking.tool, &asking.id) {
        ("memory_forget", _) => format!("Forget the memory “{}”", asking.title),
        (_, Some(_)) => format!("Change the memory “{}”", asking.title),
        (_, None) => format!("Keep a new memory “{}”", asking.title),
    };
    let mut text = format!("In {}, the memory “{}”.", asking.scope, asking.title);
    let mut digest = Sha256::new();
    digest.update(asking.tool.as_bytes());
    digest.update(asking.title.as_bytes());
    if let Some(diff) = &asking.diff {
        match &diff.old_text {
            Some(old) => text.push_str(&format!("\n\nNow:\n{}", cut(old))),
            None => text.push_str("\n\nNew."),
        }
        if !diff.new_text.is_empty() {
            text.push_str(&format!("\n\nBecomes:\n{}", cut(&diff.new_text)));
        }
        digest.update(diff.path.as_bytes());
        digest.update(diff.old_text.as_deref().unwrap_or_default().as_bytes());
        digest.update(diff.new_text.as_bytes());
    }
    let hex: String = digest
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    (title, text, hex)
}

/// The note the session says of the changes a call made.
fn note_of(host: &Host) -> Option<String> {
    let shown = host.shown();
    if shown.is_empty() {
        return None;
    }
    let mut lines = Vec::new();
    for item in shown {
        let mut line = match &item.old_text {
            None => "Memory kept: ".to_owned(),
            Some(_) if item.new_text.is_empty() => "Memory forgotten: ".to_owned(),
            Some(_) => "Memory changed: ".to_owned(),
        };
        line.push_str(&item.path);
        if let Some(old) = &item.old_text {
            line.push_str(&format!("\n- {}", first_line(old)));
        }
        if !item.new_text.is_empty() {
            line.push_str(&format!("\n+ {}", first_line(&item.new_text)));
        }
        lines.push(line);
    }
    Some(lines.join("\n"))
}

fn first_line(text: &str) -> String {
    let line = text.lines().next().unwrap_or_default();
    let mut out: String = line.chars().take(200).collect();
    if out.len() < line.len() || text.lines().nth(1).is_some() {
        out.push('…');
    }
    out
}

/// What a call keeps to be run again when the person has answered: the tool's arguments and who asked.
#[derive(Serialize, Deserialize)]
struct Pending {
    /// The tool's arguments as the agent sent them.
    arguments: Value,
    session: String,
    exposed: Vec<String>,
}

impl MemoryService {
    // typed-boundary: free-form an agent's tool arguments are checked against the tool's schema by the tools
    fn run(
        context: &Context,
        tool: &str,
        arguments: &Value,
        caller: &Caller,
    ) -> Result<Outcome, String> {
        let service = host_of(context).map_err(|why| why.to_string())?;
        let open = Open::of(&*service)?;
        let host = open.host()?;
        let reply = Tools::new(&open.store, &host).call(caller, tool, arguments);
        let exposes = host.new_sources();
        Ok(match reply {
            Reply::Result(text) => {
                let outcome = Outcome::answered(&ToolResult::text(text)).exposing(exposes);
                match note_of(&host) {
                    Some(note) => outcome.noting(note),
                    None => outcome,
                }
            }
            Reply::Refused(text) => Outcome::answered(&ToolResult::refused(text)).exposing(exposes),
            Reply::Waiting(asking) => {
                let (title, text, digest) = card(&asking);
                let Caller::Agent {
                    session, exposed, ..
                } = caller
                else {
                    return Err("a person's own change asks no one".to_owned());
                };
                let (session, exposed) = (session.clone(), exposed.clone());
                let state = serde_json::to_string(&Pending {
                    arguments: arguments.clone(),
                    session,
                    exposed,
                })
                .map_err(|why| why.to_string())?;
                Outcome::asking(Question::new(title, text, digest, state)).exposing(exposes)
            }
        })
    }
}

fn failed_call(why: &str) -> Outcome {
    Outcome::answered(&ToolResult::refused(why))
}

impl SessionService for MemoryService {
    fn describe(&self) -> Result<ServiceInfo, ProviderError> {
        let mut info = ServiceInfo::new(SERVICE, "Memory");
        info.server = Some(SERVER_NAME.to_owned());
        info.tools = tool_infos();
        info.skill = Some(SERVER_NAME.to_owned());
        info.skill_files = vec![SkillFile::new(
            "SKILL.md",
            SKILL
                .replace("@SERVER@", SERVER_NAME)
                .replace("@PREFIX@", canoa::brand::SERVER_PREFIX),
        )];
        Ok(info)
    }

    fn offered(
        &self,
        context: Context,
        _reach: &dyn HostReach,
        assistant: bool,
    ) -> Result<bool, ProviderError> {
        let Ok(host) = host_of(&context) else {
            return Ok(false);
        };
        // A host with no home has nowhere to keep memories, so it has none to give.
        Ok(host.state_dir(SERVICE).is_ok()
            && host
                .config(SERVICE)
                .and_then(|text| Config::parse(&text))
                .is_ok_and(|config| config.offers_tools(assistant)))
    }

    // typed-boundary: free-form an agent's tool arguments are checked against the tool's schema by the tools
    fn call(
        &self,
        context: Context,
        call: ToolCall,
        _reach: &dyn HostReach,
    ) -> Result<Outcome, ProviderError> {
        // What a call writes is marked with what its session was exposed to, so a call from no known session has nothing to be
        // marked by and is refused instead of written unmarked.
        let Some(session) = call.session else {
            return Ok(failed_call(
                "the host does not know which session this call is from, so it was not run",
            ));
        };
        let arguments = if call.arguments.trim().is_empty() {
            Value::Object(serde_json::Map::new())
        } else {
            serde_json::from_str::<Value>(&call.arguments).unwrap_or(Value::Null)
        };
        let caller = Caller::Agent {
            session,
            exposed: call.exposed,
            answer: None,
        };
        Ok(Self::run(&context, &call.tool, &arguments, &caller)
            .unwrap_or_else(|why| failed_call(&why)))
    }

    fn resume(
        &self,
        context: Context,
        resume: Resume,
        _reach: &dyn HostReach,
    ) -> Result<Outcome, ProviderError> {
        let Ok(pending) = serde_json::from_str::<Pending>(&resume.state) else {
            return Ok(failed_call(
                "the question this answers is not one of the memory's",
            ));
        };
        let caller = Caller::Agent {
            session: pending.session,
            exposed: pending.exposed,
            answer: Some(match resume.answer {
                Answer::Allowed | Answer::Silent => Asked::Allow,
                Answer::Declined => Asked::Decline,
            }),
        };
        Ok(
            Self::run(&context, &resume.tool, &pending.arguments, &caller)
                .unwrap_or_else(|why| failed_call(&why)),
        )
    }

    fn control(
        &self,
        context: Context,
        call: ControlCall,
        _reach: &dyn HostReach,
    ) -> Result<ControlReply, ProviderError> {
        let host = host_of(&context)?;
        Ok(match control(&*host, &call) {
            Ok(text) => ControlReply::ok(text),
            Err(reply) => reply,
        })
    }
}

fn bad(why: impl Into<String>) -> ControlReply {
    ControlReply::refused(Why::BadParams, why)
}

fn refused(why: impl Into<String>) -> ControlReply {
    ControlReply::refused(Why::Refused, why)
}

fn params<P: for<'a> Deserialize<'a>>(call: &ControlCall) -> Result<P, ControlReply> {
    let text = if call.params.trim().is_empty() {
        "{}"
    } else {
        &call.params
    };
    serde_json::from_str::<P>(text)
        .map_err(|why| bad(format!("the parameters of {}: {why}", call.method)))
}

/// What `memory/list` takes.
#[derive(Deserialize, Default)]
#[serde(default)]
struct ListParams {
    words: Option<String>,
    kind: Option<String>,
    topics: Vec<String>,
    title: Option<String>,
    /// Only the memories that hold a mark.
    marked: bool,
}

/// What `memory/read` and `memory/versions` take.
#[derive(Deserialize)]
struct IdParams {
    id: String,
}

/// What `memory/forget` and `memory/clear` take.
#[derive(Deserialize)]
struct RevisionParams {
    id: String,
    revision: u64,
}

/// What `memory/context` takes.
#[derive(Deserialize, Default)]
#[serde(default)]
struct ContextParams {
    /// The bytes the block may take; left out, the limit `context_bytes`.
    budget: Option<usize>,
}

fn found(store: &FileStore, id: &str) -> Result<Memory, ControlReply> {
    store
        .read(id)
        .map_err(|why| refused(why.to_string()))?
        .ok_or_else(|| ControlReply::refused(Why::NotFound, "there is no such memory"))
}

/// What a refusal of the tools says: its `error` code and its `message`.
#[derive(Deserialize, Default)]
#[serde(default)]
struct Refused {
    error: Option<String>,
    message: Option<String>,
}

/// What the person's tools answer, as the control methods give it: a result is the JSON it holds, a refusal is why.
fn as_reply(reply: Reply) -> Result<String, ControlReply> {
    match reply {
        Reply::Result(text) => text
            .split_once('\n')
            .and_then(|(_, rest)| rest.rsplit_once('\n'))
            .map(|(body, _)| body.to_owned())
            .ok_or_else(|| refused("the answer is not JSON")),
        Reply::Refused(text) => {
            let wire = serde_json::from_str::<Refused>(&text).unwrap_or_default();
            let message = wire.message.unwrap_or_else(|| "refused".to_owned());
            Err(match wire.error.as_deref() {
                Some("invalid" | "hidden_character") => bad(message),
                Some("not_found") => ControlReply::refused(Why::NotFound, message),
                _ => refused(message),
            })
        }
        Reply::Waiting(_) => Err(refused("a person's own change asks no one")),
    }
}

/// The arguments of `memory_versions`.
#[derive(Serialize)]
struct IdArguments<'a> {
    id: &'a str,
}

/// The arguments of `memory_forget`.
#[derive(Serialize)]
struct RevisionArguments<'a> {
    id: &'a str,
    revision: u64,
}

/// The arguments of `memory_write` that name the whole memory again.
#[derive(Serialize)]
struct RewriteArguments<'a> {
    id: &'a str,
    revision: u64,
    title: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    summary: Option<&'a str>,
    topics: &'a [String],
    text: &'a str,
}

/// The person's call of a tool: `arguments` as the tool's JSON.
fn as_person<A: Serialize>(
    tools: &Tools<'_, FileStore, Host>,
    tool: &str,
    arguments: &A,
) -> Result<String, ControlReply> {
    let arguments = serde_json::to_value(arguments).map_err(|why| refused(why.to_string()))?;
    as_reply(tools.call(&Caller::Person, tool, &arguments))
}

fn control(service: &dyn ServiceHost, call: &ControlCall) -> Result<String, ControlReply> {
    let open = Open::of(service).map_err(refused)?;
    let host = open.host().map_err(refused)?;
    let tools = Tools::new(&open.store, &host);
    let scopes = [SCOPE.to_owned()];
    match call.method.as_str() {
        "list" => {
            let asked: ListParams = params(call)?;
            let all = open
                .store
                .candidates(&scopes, &[])
                .map_err(|why| refused(why.to_string()))?;
            let query = Query {
                words: asked.words,
                kind: asked.kind,
                topics: asked.topics,
                title: asked.title,
                scope: None,
            };
            let ranked: Vec<&Memory> = rank(&all, &query)
                .into_iter()
                .filter(|memory| !asked.marked || memory.exposed())
                .collect();
            Ok(Json::Object(vec![
                (
                    "memories",
                    Json::Array(ranked.iter().map(|memory| record_json(memory)).collect()),
                ),
                ("total", Json::Int(ranked.len() as u64)),
                ("scopes", Json::strings(&scopes)),
            ])
            .canonical())
        }
        "read" => {
            let asked: IdParams = params(call)?;
            let memory = found(&open.store, &asked.id)?;
            let versions = open
                .store
                .versions(&asked.id)
                .map_err(|why| refused(why.to_string()))?;
            Ok(Json::Object(vec![
                ("memory", record_json(&memory)),
                (
                    "versions",
                    Json::Array(versions.iter().map(record_json).collect()),
                ),
            ])
            .canonical())
        }
        "versions" => {
            let asked: IdParams = params(call)?;
            as_person(&tools, "memory_versions", &IdArguments { id: &asked.id })
        }
        "write" => {
            let arguments: Value = params(call)?;
            as_reply(tools.call(&Caller::Person, "memory_write", &arguments))
        }
        "forget" => {
            let asked: RevisionParams = params(call)?;
            as_person(
                &tools,
                "memory_forget",
                &RevisionArguments {
                    id: &asked.id,
                    revision: asked.revision,
                },
            )
        }
        "clear" => {
            // A person's own change clears a memory's marks: the same text, as the next revision.
            let asked: RevisionParams = params(call)?;
            let memory = found(&open.store, &asked.id)?;
            as_person(
                &tools,
                "memory_write",
                &RewriteArguments {
                    id: &memory.id,
                    revision: asked.revision,
                    title: &memory.title,
                    summary: memory.summary.as_deref(),
                    topics: &memory.topics,
                    text: &memory.text,
                },
            )
        }
        "context" => {
            let asked: ContextParams = params(call)?;
            let all = open
                .store
                .candidates(&scopes, &[])
                .map_err(|why| refused(why.to_string()))?;
            let limits = crate::model::MemoryHost::limits(&host);
            let block = summaries_block(
                &all,
                &scopes,
                LEAD,
                &crate::model::MemoryHost::fence_name(&host),
                Some(asked.budget.unwrap_or(limits.context_bytes)),
            );
            Ok(Json::Object(vec![
                ("block", Json::opt(block.text.as_deref())),
                ("shown", Json::strings(&block.shown)),
                ("not_shown", Json::Int(block.not_shown as u64)),
                ("marked_not_shown", Json::Int(block.marked_not_shown as u64)),
            ])
            .canonical())
        }
        _ => Err(ControlReply::refused(
            Why::NotFound,
            "this service has no such method",
        )),
    }
}

coqui_acp_api::guatiao::local_providers!(
    id = "canoa-memory",
    version = env!("CARGO_PKG_VERSION"),
    providers = [MemoryService]
);
