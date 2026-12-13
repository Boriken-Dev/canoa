//! The add-in as a provider of the host's `@tools`: registers the open application (`outlook`, `word`, `excel` or `powerpoint`),
//! answers each session's `tools/list` and `tools/call`, and asks the person before anything that changes their things.
//!
//! The wire is the host's (`client_tools` in `canoa-host`): provider to host `{"type":"register","provider":P}`, then
//! `{"type":"mcp","stream":S,"message":M}`; host to provider `registered` or `refused`, `open` (a session began), `mcp` (what its agent
//! sent) and `close`. One thread does it all, so the object model, which Office wants called from one place, is never entered twice at
//! once; a call that waits for the person holds the others, which the host's own timeout bounds.

use std::collections::BTreeMap;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use super::model::{Obj, clean_line};
use super::tool::{Access, Tool};
use crate::text::Said;

/// The most sessions of one connection held at once.
const MAX_STREAMS: usize = 256;
/// How long a connection waits for the host to take or refuse the registration.
const REGISTER_WAIT: Duration = Duration::from_secs(10);
/// How often the connection looks at whether it is to stop.
const LOOK: Duration = Duration::from_millis(250);

/// What the person is told when a change is not made.
const REFUSED: &str = "The person did not allow this in Office, so nothing was changed.";

/// A message link to the host: whole messages in, whole messages out.
pub trait Link {
    /// The next message, or `None` when none came in `wait`.
    ///
    /// # Errors
    ///
    /// When the link is closed or broken.
    fn receive(&mut self, wait: Duration) -> io::Result<Option<Vec<u8>>>;

    /// Sends one message.
    ///
    /// # Errors
    ///
    /// When the link is closed or broken.
    fn send(&mut self, message: &[u8]) -> io::Result<()>;
}

/// What the person is asked before a tool that changes something runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    /// The agent that asked, as the host names it.
    pub agent: String,
    /// Where it runs, in English.
    pub whence: String,
    /// Where it runs, in Spanish.
    pub whence_es: String,
    /// The tool.
    pub tool: String,
    /// What it would do, in English.
    pub summary: String,
    /// What it would do, in Spanish.
    pub summary_es: String,
    /// Whether it sends something to other people.
    pub send: bool,
}

/// Puts a [`Question`] to the person.
pub trait Asker {
    /// Whether the person allows it. No answer in time is no.
    fn ask(&self, question: &Question) -> bool;
}

/// Why a connection ended.
#[derive(Debug)]
pub enum Ended {
    /// The host does not take this provider; why, in its words.
    Refused(String),
    /// The link broke or the host stopped.
    Link(io::Error),
    /// The add-in is being unloaded.
    Stopped,
}

/// What the host sends a provider.
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum FromHost {
    Registered,
    Refused {
        #[serde(default)]
        why: String,
    },
    Open {
        stream: String,
        #[serde(default)]
        session: Option<Session>,
    },
    Mcp {
        stream: String,
        message: Request,
    },
    Close {
        stream: String,
    },
    #[serde(other)]
    Other,
}

/// What the host says of a session.
#[derive(Debug, Deserialize)]
struct Session {
    #[serde(default)]
    agent: String,
    #[serde(default)]
    via: String,
}

/// An MCP request or notice.
#[derive(Debug, Deserialize)]
struct Request {
    #[serde(default)]
    id: Option<Json>,
    #[serde(default)]
    method: Option<String>,
    #[serde(default)]
    params: Option<CallParams>,
}

/// A `tools/call`'s parameters.
#[derive(Debug, Deserialize)]
struct CallParams {
    #[serde(default)]
    name: String,
    #[serde(default)]
    arguments: Option<Json>,
}

/// What a provider sends the host.
#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum ToHost<'a> {
    Register { provider: &'a str },
    Mcp { stream: &'a str, message: Reply<'a> },
}

/// A JSON-RPC answer.
#[derive(Debug, Serialize)]
struct Reply<'a> {
    jsonrpc: &'static str,
    id: &'a Json,
    #[serde(flatten)]
    body: Body<'a>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "lowercase")]
enum Body<'a> {
    Result(Answer<'a>),
    Error { code: i32, message: &'static str },
}

#[derive(Debug, Serialize)]
#[serde(untagged)]
enum Answer<'a> {
    List {
        tools: Vec<super::tool::Listing<'a>>,
    },
    Call(CallResult),
}

/// What `tools/call` answers.
#[derive(Debug, Serialize)]
struct CallResult {
    #[serde(rename = "isError")]
    is_error: bool,
    content: Vec<Content>,
}

#[derive(Debug, Serialize)]
struct Content {
    #[serde(rename = "type")]
    kind: &'static str,
    text: String,
}

fn said(text: String, is_error: bool) -> CallResult {
    CallResult {
        is_error,
        content: vec![Content { kind: "text", text }],
    }
}

/// Where an agent runs, as the add-in words it, shown to the person as a claim.
fn whence(via: &str) -> Said {
    if via == "paired" {
        Said::new(
            "a program paired with Canoa on this computer",
            "un programa emparejado con Canoa en este equipo",
        )
    } else {
        Said::new(
            "the Canoa app on this computer",
            "la aplicación de Canoa en este equipo",
        )
    }
}

struct Stream {
    agent: String,
    whence: Said,
}

/// The provider: a name, its tools and the person to ask.
pub struct Offer<'a> {
    /// `outlook`, `word`, `excel` or `powerpoint`.
    pub provider: &'static str,
    /// The tools.
    pub tools: &'a [Tool],
    /// The application's top object.
    pub app: &'a Obj,
    /// Who is asked before a change.
    pub asker: &'a dyn Asker,
}

impl Offer<'_> {
    /// Serves one connection until the host drops it or `stop` is set.
    ///
    /// # Errors
    ///
    /// Why it ended.
    pub fn serve(&self, link: &mut dyn Link, stop: &AtomicBool) -> Ended {
        let register = ToHost::Register {
            provider: self.provider,
        };
        let Ok(text) = serde_json::to_vec(&register) else {
            return Ended::Stopped;
        };
        if let Err(why) = link.send(&text) {
            return Ended::Link(why);
        }
        let mut waited = Duration::ZERO;
        loop {
            if stop.load(Ordering::SeqCst) {
                return Ended::Stopped;
            }
            match link.receive(LOOK) {
                Ok(Some(bytes)) => match serde_json::from_slice::<FromHost>(&bytes) {
                    Ok(FromHost::Registered) => break,
                    Ok(FromHost::Refused { why }) => {
                        return Ended::Refused(clean_line(&why, 300));
                    }
                    _ => {}
                },
                Ok(None) => {
                    waited += LOOK;
                    if waited >= REGISTER_WAIT {
                        return Ended::Link(io::Error::new(
                            io::ErrorKind::TimedOut,
                            "the host did not answer the registration",
                        ));
                    }
                }
                Err(why) => return Ended::Link(why),
            }
        }
        let mut streams: BTreeMap<String, Stream> = BTreeMap::new();
        loop {
            if stop.load(Ordering::SeqCst) {
                return Ended::Stopped;
            }
            let bytes = match link.receive(LOOK) {
                Ok(Some(bytes)) => bytes,
                Ok(None) => continue,
                Err(why) => return Ended::Link(why),
            };
            // A message this provider does not understand is not its to answer.
            let Ok(message) = serde_json::from_slice::<FromHost>(&bytes) else {
                continue;
            };
            match message {
                FromHost::Open { stream, session } => {
                    if streams.len() < MAX_STREAMS && !streams.contains_key(&stream) {
                        let session = session.unwrap_or(Session {
                            agent: String::new(),
                            via: String::new(),
                        });
                        streams.insert(
                            stream,
                            Stream {
                                agent: if session.agent.is_empty() {
                                    "An agent".to_owned()
                                } else {
                                    clean_line(&session.agent, 80)
                                },
                                whence: whence(&session.via),
                            },
                        );
                    }
                }
                FromHost::Close { stream } => {
                    streams.remove(&stream);
                }
                FromHost::Mcp { stream, message } => {
                    let Some(held) = streams.get(&stream) else {
                        continue;
                    };
                    if let Some(answer) = self.answer(held, &stream, &message)
                        && let Err(why) = link.send(&answer)
                    {
                        return Ended::Link(why);
                    }
                }
                FromHost::Registered | FromHost::Refused { .. } | FromHost::Other => {}
            }
        }
    }

    /// The answer to one MCP message, written; `None` for a notice.
    fn answer(&self, stream: &Stream, id: &str, request: &Request) -> Option<Vec<u8>> {
        let request_id = request.id.as_ref()?;
        let method = request.method.as_deref()?;
        let body = match method {
            "tools/list" => Body::Result(Answer::List {
                tools: self.tools.iter().map(Tool::listing).collect(),
            }),
            "tools/call" => Body::Result(Answer::Call(self.call(stream, request.params.as_ref()))),
            _ => Body::Error {
                code: -32601,
                message: "no such method",
            },
        };
        serde_json::to_vec(&ToHost::Mcp {
            stream: id,
            message: Reply {
                jsonrpc: "2.0",
                id: request_id,
                body,
            },
        })
        .ok()
    }

    fn call(&self, stream: &Stream, params: Option<&CallParams>) -> CallResult {
        let Some(params) = params else {
            return said("tools/call names a tool.".to_owned(), true);
        };
        let Some(tool) = self.tools.iter().find(|tool| tool.name == params.name) else {
            return said(
                format!("No tool is called {}.", clean_line(&params.name, 80)),
                true,
            );
        };
        let arguments = params
            .arguments
            .as_ref()
            .map_or_else(String::new, Json::to_string);
        let prepared = match tool.prepare(&arguments) {
            Ok(prepared) => prepared,
            Err(why) => return said(format!("{}: {}", tool.name, clean_line(&why, 400)), true),
        };
        if tool.access.asks() {
            let summary = (prepared.summary)(self.app);
            let question = Question {
                agent: stream.agent.clone(),
                whence: stream.whence.en.clone(),
                whence_es: stream.whence.es.clone(),
                tool: tool.name.to_owned(),
                summary: clean_line(&summary.en, 600),
                summary_es: clean_line(&summary.es, 600),
                send: tool.access == Access::Send,
            };
            if !self.asker.ask(&question) {
                return said(REFUSED.to_owned(), true);
            }
        }
        match (prepared.run)(self.app) {
            Ok(text) => said(text, false),
            Err(why) => said(
                format!("{} failed: {}", tool.name, clean_line(&why, 400)),
                true,
            ),
        }
    }
}

impl core::fmt::Debug for Offer<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Offer")
            .field("provider", &self.provider)
            .field("tools", &self.tools.len())
            .finish_non_exhaustive()
    }
}
