//! The gateway over a real model: each API, streamed and whole, with a tool and with thinking. Run by hand; nothing here is
//! asserted about what a small model says, only about what the gateway makes of it.

use std::sync::Arc;

use crate::Engine;
use serde_json::{Value, json};

use super::Running;
use super::tests::{Got, fetch};

/// The engine the person's setup would use: `CANOA_LIVE_ENGINE` is `service` (Foundry Local's running service) or `sdk` (the
/// library in this process, which `CANOA_FOUNDRY_LIBRARY` may name); `CANOA_FOUNDRY_MODEL` is the model's id.
fn engine() -> Arc<dyn Engine> {
    let model = std::env::var("CANOA_FOUNDRY_MODEL")
        .unwrap_or_else(|_| "qwen3-1.7b-generic-gpu:2".to_owned());
    match std::env::var("CANOA_LIVE_ENGINE").as_deref() {
        #[cfg(feature = "sdk")]
        Ok("sdk") => {
            let mut config = crate::sdk::SdkConfig::new(model);
            config.library = std::env::var_os("CANOA_FOUNDRY_LIBRARY").map(Into::into);
            let engine = crate::sdk::SdkEngine::open(&config).expect("the sdk engine opens");
            engine.load().expect("the model loads");
            Arc::new(engine)
        }
        #[cfg(feature = "daemon")]
        Ok("service") => {
            let home = std::env::home_dir().expect("a home");
            let config = crate::daemon::DaemonConfig::new(model);
            Arc::new(
                crate::daemon::DaemonEngine::open(&config, &home)
                    .expect("the service engine opens"),
            )
        }
        other => panic!("CANOA_LIVE_ENGINE is service or sdk (with its feature), not {other:?}"),
    }
}

fn say(label: &str, got: &Got) {
    let shown: String = got.body.chars().take(700).collect();
    eprintln!("--- {label}: {} ---\n{shown}", got.status);
}

fn weather() -> Value {
    json!({"type": "object", "properties": {"city": {"type": "string"}}, "required": ["city"]})
}

const ASK: &str = "What is the weather in Paris? Use the get_weather tool.";

#[test]
#[ignore = "needs a Foundry Local model; loads it (CANOA_LIVE_ENGINE, CANOA_FOUNDRY_MODEL)"]
fn every_api_streamed_and_whole_with_a_tool_and_thinking_over_a_real_model() {
    let running = Running::start(engine(), None).expect("starts");
    let ticket = running.mint().expect("mints");
    let post =
        |path: &str, body: &Value| fetch(&running, "POST", path, Some(ticket.bearer()), Some(body));
    let mut seen: Vec<String> = Vec::new();

    // Chat completions.
    let chat = json!({"model": "any", "max_tokens": 64, "messages": [{"role": "user", "content": "Say OK."}]});
    let got = post("/v1/chat/completions", &chat);
    say("chat", &got);
    assert_eq!(got.status, 200, "{}", got.body);
    assert!(got.json()["choices"][0]["message"]["content"].is_string());
    let mut streamed = chat.clone();
    streamed["stream"] = true.into();
    let got = post("/v1/chat/completions", &streamed);
    say("chat stream", &got);
    assert_eq!(got.status, 200);
    assert!(
        got.body.trim_end().ends_with("data: [DONE]"),
        "{}",
        got.body
    );

    // Responses.
    let responses = json!({"model": "any", "max_output_tokens": 64, "input": "Say OK."});
    let got = post("/v1/responses", &responses);
    say("responses", &got);
    assert_eq!(got.status, 200, "{}", got.body);
    assert!(got.json()["output"].is_array());
    let mut streamed = responses.clone();
    streamed["stream"] = true.into();
    let got = post("/v1/responses", &streamed);
    say("responses stream", &got);
    assert_eq!(got.status, 200);
    let events = got.events();
    assert!(
        events
            .iter()
            .any(|e| e == "response.completed" || e == "response.incomplete"),
        "{events:?}"
    );

    // Anthropic messages.
    let messages = json!({"model": "any", "max_tokens": 64, "messages": [{"role": "user", "content": "Say OK."}]});
    let got = post("/v1/messages", &messages);
    say("messages", &got);
    assert_eq!(got.status, 200, "{}", got.body);
    assert_eq!(got.json()["type"], "message");
    let mut streamed = messages.clone();
    streamed["stream"] = true.into();
    let got = post("/v1/messages", &streamed);
    say("messages stream", &got);
    assert_eq!(got.status, 200);
    let events = got.events();
    assert_eq!(events.first().map(String::as_str), Some("message_start"));
    assert_eq!(events.last().map(String::as_str), Some("message_stop"));

    // Tool use in each API, whole and streamed. A small model sometimes makes a call the native tool plan refuses (a required
    // property missing), which is a 502 and not the gateway's to mend: the run records it, and any other status fails.
    let mut tool = |label: &str, path: &str, body: &Value, needle: &str| {
        let got = post(path, body);
        say(label, &got);
        assert!(
            got.status == 200 || got.status == 502,
            "{label}: {} {}",
            got.status,
            got.body
        );
        seen.push(format!(
            "{label}: {} ({})",
            got.body.contains(needle) && got.status == 200,
            got.status
        ));
    };
    let chat_tools = json!({"model": "any", "max_tokens": 300, "tools": [{"type": "function",
        "function": {"name": "get_weather", "description": "The weather in a city", "parameters": weather()}}],
        "messages": [{"role": "user", "content": ASK}]});
    tool(
        "chat tool call",
        "/v1/chat/completions",
        &chat_tools,
        "tool_calls",
    );
    let response_tools = json!({"model": "any", "max_output_tokens": 300, "stream": true, "tools": [{"type": "function",
        "name": "get_weather", "description": "The weather in a city", "parameters": weather()}], "input": ASK});
    tool(
        "responses tool call streamed",
        "/v1/responses",
        &response_tools,
        "function_call",
    );
    let message_tools = json!({"model": "any", "max_tokens": 300, "tools": [{"name": "get_weather",
        "description": "The weather in a city", "input_schema": weather()}],
        "messages": [{"role": "user", "content": ASK}]});
    tool(
        "messages tool use",
        "/v1/messages",
        &message_tools,
        "tool_use",
    );
    let mut streamed = message_tools.clone();
    streamed["stream"] = true.into();
    tool(
        "messages tool use streamed",
        "/v1/messages",
        &streamed,
        "tool_use",
    );

    // Thinking, asked for in the Anthropic API and as a reasoning effort in the others.
    let thinking = json!({"model": "any", "max_tokens": 1200, "thinking": {"type": "enabled", "budget_tokens": 800},
        "messages": [{"role": "user", "content": "What is 17 times 23?"}]});
    let got = post("/v1/messages", &thinking);
    say("messages thinking", &got);
    assert_eq!(got.status, 200, "{}", got.body);
    seen.push(format!(
        "messages thinking block: {}",
        got.body.contains("\"type\":\"thinking\"")
    ));
    let effort = json!({"model": "any", "max_output_tokens": 1200, "reasoning": {"effort": "high"},
        "input": "What is 17 times 23?"});
    let got = post("/v1/responses", &effort);
    say("responses reasoning", &got);
    assert_eq!(got.status, 200, "{}", got.body);
    seen.push(format!(
        "responses reasoning item: {}",
        got.body.contains("\"type\":\"reasoning\"")
    ));

    // Models and counted tokens.
    let got = fetch(&running, "GET", "/v1/models", Some(ticket.bearer()), None);
    say("models", &got);
    assert_eq!(got.status, 200);
    let got = post("/v1/messages/count_tokens", &messages);
    assert_eq!(got.status, 200);

    eprintln!("LIVE SUMMARY\n{}", seen.join("\n"));
}

/// What the engine itself returns for a question, with its thinking left on and turned off, so a difference between the
/// engines shows before the translations touch it.
#[test]
#[ignore = "needs a Foundry Local model; loads it (CANOA_LIVE_ENGINE, CANOA_FOUNDRY_MODEL)"]
fn the_engine_answers_with_its_thinking_off_and_says_where_it_thinks_when_on() {
    let engine = engine();
    let ask = |kwargs: Option<Value>| {
        let mut request = json!({"max_tokens": 600, "messages": [{"role": "user", "content": "What is 17 times 23?"}]});
        if let Some(kwargs) = kwargs {
            request["chat_template_kwargs"] = kwargs;
        }
        engine
            .chat(&request, &crate::Cancel::new())
            .expect("answers")
    };
    let on = ask(None);
    eprintln!("ON: {}", on["choices"][0]);
    let off = ask(Some(json!({"enable_thinking": false})));
    eprintln!("OFF: {}", off["choices"][0]);
    let said = off["choices"][0]["message"]["content"]
        .as_str()
        .unwrap_or("");
    assert!(!said.trim().is_empty(), "thinking off still answers: {off}");
    assert!(said.contains("391"), "{said}");
}
