//! `canoa task report`, `ask` and `attach`: the task tools from the shell of a run's agent that takes no MCP server. The address
//! and the task's bearer are in its environment (`CANOA_TASK_URL`, `CANOA_TASK_TOKEN`), never on the command line, and each
//! command is one `tools/call` of the run's `canoa-task` server: the same tools, the same limits, the same answers.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "the environment and the clock are std's"
)]

use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::commands::print;
use super::{Failed, Front};
use crate::delegate::bridge::Target;

/// How long an answer other than `ask`'s may take. A question waits for as long as the run holds it, its role's `ask_minutes`
/// at most, and the run's end closes the request.
const CALL_WAIT: Duration = Duration::from_secs(120);

/// What `report` sends.
#[derive(Serialize)]
pub(super) struct Report<'a> {
    pub(super) text: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) percent: Option<u32>,
}

/// What `ask` sends.
#[derive(Serialize)]
pub(super) struct Ask<'a> {
    pub(super) question: &'a str,
    #[serde(skip_serializing_if = "<[String]>::is_empty")]
    pub(super) options: &'a [String],
}

/// What `attach` sends.
#[derive(Serialize)]
pub(super) struct Attach<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) text: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) name: Option<&'a str>,
}

#[derive(Serialize)]
struct Request<'a, A> {
    jsonrpc: &'static str,
    id: u32,
    method: &'static str,
    params: Call<'a, A>,
}

#[derive(Serialize)]
struct Call<'a, A> {
    name: &'a str,
    arguments: A,
}

#[derive(Deserialize)]
struct Answered {
    result: Option<Outcome>,
    error: Option<Error>,
}

#[derive(Deserialize)]
struct Outcome {
    #[serde(default)]
    content: Vec<Content>,
    #[serde(rename = "isError", default)]
    is_error: bool,
}

#[derive(Deserialize)]
struct Content {
    #[serde(default)]
    text: String,
}

#[derive(Deserialize)]
struct Error {
    message: String,
}

/// The run's task tools, as the environment names them; a usage error outside a run's agent.
fn target() -> Result<Target, Failed> {
    let read = |name: &str| std::env::var(name).ok();
    Target::new(
        read(canoa::brand::TASK_URL).as_deref(),
        read(canoa::brand::TASK_TOKEN).as_deref(),
    )
    .map_err(|_| {
        Failed::usage(format!(
            "this runs in the shell of a run's agent that takes no MCP server: {} and {} name its task tools, and they are not set \
             here (an agent that takes one has the server {} instead)",
            canoa::brand::TASK_URL,
            canoa::brand::TASK_TOKEN,
            crate::delegate::task_tools::SERVER_NAME
        ))
    })
}

/// Calls the tool `name` with `arguments` and prints what it answered; a refusal is exit 2 with its words.
pub(super) fn call<A: Serialize>(
    front: &dyn Front,
    name: &str,
    arguments: A,
) -> Result<(), Failed> {
    let target = target()?;
    let request = Request {
        jsonrpc: "2.0",
        id: 1,
        method: "tools/call",
        params: Call { name, arguments },
    };
    let body = serde_json::to_vec(&request).map_err(|error| Failed::run(error.to_string()))?;
    let wait = (name != "ask").then_some(CALL_WAIT);
    let (status, answer) = target
        .post_for(&body, wait)
        .map_err(|why| Failed::run(format!("the run's task tools: {why}")))?;
    if status != 200 {
        return Err(Failed::run(format!(
            "the run's task tools answered {status}: the run may have ended"
        )));
    }
    let answered = serde_json::from_slice::<Answered>(&answer)
        .map_err(|_| Failed::run("the run's task tools answered something else than JSON-RPC"))?;
    if let Some(error) = answered.error {
        return Err(Failed::usage(error.message));
    }
    let outcome = answered
        .result
        .ok_or_else(|| Failed::run("the run's task tools answered nothing"))?;
    let text: Vec<String> = outcome
        .content
        .into_iter()
        .map(|content| content.text)
        .collect();
    let text = text.join("\n");
    if outcome.is_error {
        return Err(Failed::usage(text));
    }
    print(front, &text)
}
