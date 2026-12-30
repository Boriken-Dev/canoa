//! `canoa mcp-tasks` through the real program, as an MCP client sees it over its standard streams, on a fresh home with no host
//! running: a subscriber told at a question and at the end, a runner killed while subscribed, a server whose input closed while a
//! run goes on, a wait its caller canceled, a run of another home, control characters, and a run started past `max_depth`.

use std::io::{BufRead as _, BufReader, Write as _};
use std::process::{Child, ChildStdin, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::run_both_ways::{raw_control, reaches, scripted_with, steps, tool};
use super::{Place, said, scripted, two_members};

/// How long a test waits for anything the server says.
const ANSWER: Duration = Duration::from_secs(120);

/// `canoa mcp-tasks` on a place, and what it said.
struct Mcp {
    child: Child,
    input: Option<ChildStdin>,
    from: mpsc::Receiver<String>,
    /// Messages read while another was looked for.
    kept: Vec<Value>,
    /// Every line it wrote, as it wrote it.
    raw: Vec<String>,
    next_id: i64,
}

impl Mcp {
    fn start(place: &Place, env: &[(&str, &str)]) -> Self {
        let mut command = place.command(&["mcp-tasks"]);
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        for (name, value) in env {
            command.env(name, value);
        }
        let mut child = command.spawn().expect("started");
        let out = child.stdout.take().expect("piped");
        let (to, from) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines() {
                let Ok(line) = line else { break };
                if to.send(line).is_err() {
                    break;
                }
            }
        });
        let input = child.stdin.take();
        let mut mcp = Self {
            child,
            input,
            from,
            kept: Vec::new(),
            raw: Vec::new(),
            next_id: 0,
        };
        let init = mcp.call(
            "initialize",
            &json!({"protocolVersion": "2025-06-18", "capabilities": {},
                "clientInfo": {"name": "test", "version": "0"}}),
        );
        assert_eq!(init["result"]["protocolVersion"], "2025-06-18", "{init}");
        assert_eq!(
            init["result"]["capabilities"]["resources"]["subscribe"], true,
            "{init}"
        );
        mcp.write(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        mcp
    }

    fn write(&mut self, message: &Value) {
        let input = self.input.as_mut().expect("its input is open");
        writeln!(input, "{message}").expect("written");
        input.flush().expect("sent");
    }

    /// Sends a request; its id.
    fn ask(&mut self, method: &str, params: &Value) -> i64 {
        self.next_id += 1;
        let id = self.next_id;
        self.write(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        id
    }

    /// The next message the server wrote before `until`.
    fn next(&mut self, until: Instant) -> Option<Value> {
        let line = self
            .from
            .recv_timeout(until.saturating_duration_since(Instant::now()))
            .ok()?;
        self.raw.push(line.clone());
        Some(serde_json::from_str(&line).expect("each line is JSON"))
    }

    /// The answer to request `id`.
    fn answer(&mut self, id: i64) -> Value {
        let answers = |message: &Value| message["id"] == id && message.get("method").is_none();
        if let Some(at) = self.kept.iter().position(answers) {
            return self.kept.remove(at);
        }
        let until = Instant::now() + ANSWER;
        loop {
            let message = self
                .next(until)
                .unwrap_or_else(|| panic!("no answer to {id}"));
            if answers(&message) {
                return message;
            }
            self.kept.push(message);
        }
    }

    fn call(&mut self, method: &str, params: &Value) -> Value {
        let id = self.ask(method, params);
        self.answer(id)
    }

    /// A tool's call: whether it failed, and its texts.
    fn tool(&mut self, name: &str, arguments: &Value) -> (bool, Vec<String>) {
        let answer = self.call("tools/call", &json!({"name": name, "arguments": arguments}));
        let result = &answer["result"];
        assert!(result.is_object(), "{answer}");
        let texts = result["content"]
            .as_array()
            .expect("content")
            .iter()
            .map(|block| block["text"].as_str().expect("text").to_owned())
            .collect();
        (result["isError"] == true, texts)
    }

    /// The row a tool answered with: its last text.
    fn row_of(texts: &[String]) -> Value {
        serde_json::from_str(texts.last().expect("a text")).expect("a row")
    }

    /// Starts a run with `brief` on the role `r`; its id.
    fn run(&mut self, place: &Place, brief: &str) -> String {
        let work = place.work();
        let (failed, texts) = self.tool(
            "run",
            &json!({"brief": brief, "cwd": work, "role": "r", "title": "a run"}),
        );
        assert!(!failed, "{texts:?}");
        Self::row_of(&texts)["id"]
            .as_str()
            .expect("an id")
            .to_owned()
    }

    /// Whether an update of `uri` came before `until`.
    fn updated(&mut self, uri: &str, until: Instant) -> bool {
        let update = |message: &Value| {
            message["method"] == "notifications/resources/updated"
                && message["params"]["uri"] == uri
        };
        if let Some(at) = self.kept.iter().position(update) {
            self.kept.remove(at);
            return true;
        }
        while let Some(message) = self.next(until) {
            if update(&message) {
                return true;
            }
            self.kept.push(message);
        }
        false
    }

    /// The resource `uri`, read: a run's row.
    fn read(&mut self, uri: &str) -> Value {
        let answer = self.call("resources/read", &json!({"uri": uri}));
        let text = answer["result"]["contents"][0]["text"]
            .as_str()
            .unwrap_or_else(|| panic!("{answer}"));
        serde_json::from_str(text).expect("a row")
    }

    /// Reads `uri` after each of its updates until it reads `state` (and `also` holds); the row, and how many updates it took.
    fn told(&mut self, uri: &str, state: &str, also: impl Fn(&Value) -> bool) -> (Value, usize) {
        let until = Instant::now() + ANSWER;
        let mut updates = 0;
        loop {
            assert!(
                self.updated(uri, until),
                "no update of {uri} read {state}; kept {:?}",
                self.kept
            );
            updates += 1;
            let row = self.read(uri);
            if row["state"] == state && also(&row) {
                return (row, updates);
            }
        }
    }

    /// Closes its input, and waits for it to end.
    fn closed(&mut self) -> Option<std::process::ExitStatus> {
        self.input = None;
        let until = Instant::now() + Duration::from_secs(60);
        while Instant::now() < until {
            if let Ok(Some(status)) = self.child.try_wait() {
                return Some(status);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        None
    }

    /// Every line it wrote until its output ended.
    fn rest(&mut self) -> Vec<Value> {
        let until = Instant::now() + ANSWER;
        let mut all = std::mem::take(&mut self.kept);
        while let Some(message) = self.next(until) {
            all.push(message);
        }
        all
    }
}

impl Drop for Mcp {
    fn drop(&mut self) {
        self.input = None;
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
        }
        let _ = self.child.wait();
    }
}

fn uri(id: &str) -> String {
    format!("{}-task://{id}", canoa::brand::PROGRAM)
}

#[test]
fn mcp_tasks_tells_a_subscriber_at_the_question_and_at_the_end_and_wait_and_send_answer_it() {
    let place = Place::new(&scripted_with(&["--mcp-http"], ""));
    let mut mcp = Mcp::start(&place, &[]);
    let listed = mcp.call("tools/list", &json!({}));
    let names: Vec<&str> = listed["result"]["tools"]
        .as_array()
        .expect("tools")
        .iter()
        .filter_map(|tool| tool["name"].as_str())
        .collect();
    assert_eq!(names, ["run", "status", "wait", "send", "stop", "roles"]);
    let brief = steps(&[
        "Permission".to_owned(),
        tool(
            "report",
            &json!({"text": "halfway \u{1b}[2J there", "percent": 50}),
        ),
        tool(
            "ask",
            &json!({"question": "Go on? \u{1b}]0;owned\u{7}", "options": ["yes", "no \u{9b}1m"]}),
        ),
    ]);
    let id = mcp.run(&place, &brief);
    let uri = uri(&id);
    let subscribed = mcp.call("resources/subscribe", &json!({"uri": uri}));
    assert!(subscribed.get("result").is_some(), "{subscribed}");
    // The permission it asks first is answered through the tools, so the question comes after the subscription began.
    let (failed, texts) = mcp.tool("wait", &json!({"ids": [id]}));
    assert!(!failed, "{texts:?}");
    assert!(texts[0].starts_with("exit 5, "), "{texts:?}");
    let row = Mcp::row_of(&texts);
    assert_eq!(row["from_agent"]["question"]["kind"], "permission", "{row}");
    let (failed, texts) = mcp.tool("send", &json!({"id": id, "option": "yes"}));
    assert!(!failed, "{texts:?}");
    assert!(Mcp::row_of(&texts)["answered"].is_string(), "{texts:?}");
    let (row, mut updates) = mcp.told(&uri, "input_required", |row| {
        row["from_agent"]["question"]["kind"] == "ask"
    });
    // What the agent asked is its own, under from_agent, and reads back as it said it.
    assert_eq!(
        row["from_agent"]["question"]["text"], "Go on? \u{1b}]0;owned\u{7}",
        "{row}"
    );
    let (failed, texts) = mcp.tool("wait", &json!({"ids": [id], "timeout": 60}));
    assert!(!failed && texts[0].starts_with("exit 5, "), "{texts:?}");
    assert_eq!(
        Mcp::row_of(&texts)["from_agent"]["question"]["options"][1]["name"],
        "no \u{9b}1m"
    );
    let (failed, texts) = mcp.tool("send", &json!({"id": id, "text": "yes"}));
    assert!(!failed, "{texts:?}");
    let (row, more) = mcp.told(&uri, "completed", |_| true);
    updates += more;
    let reply = row["reply"].as_str().expect("a reply");
    assert!(
        reply.contains("reported") && reply.trim_end().ends_with("yes"),
        "{reply}"
    );
    // One update a change of state, never one an event: working, the permission, working, the question, working, the end.
    assert!(updates <= 6, "{updates} updates");
    let (failed, texts) = mcp.tool("wait", &json!({"ids": [id]}));
    assert!(!failed, "{texts:?}");
    assert_eq!(Mcp::row_of(&texts)["state"], "completed");
    let listed = mcp.call("resources/list", &json!({}));
    assert!(listed.to_string().contains(&uri), "{listed}");
    // Nothing it wrote holds a character a terminal acts on, nor the brief.
    for line in &mcp.raw {
        assert!(!raw_control(line), "{line:?}");
        assert!(!line.contains("CallOn"), "the brief was shown: {line}");
    }
}

#[test]
fn mcp_tasks_tells_a_subscriber_once_a_killed_runner_s_run_reads_lost() {
    let place = Place::new(&scripted());
    let mut mcp = Mcp::start(&place, &[]);
    let id = mcp.run(&place, "McpCall");
    let uri = uri(&id);
    let (failed, texts) = mcp.tool("wait", &json!({"ids": [id]}));
    assert!(!failed && texts[0].starts_with("exit 5, "), "{texts:?}");
    let subscribed = mcp.call("resources/subscribe", &json!({"uri": uri}));
    assert!(subscribed.get("result").is_some(), "{subscribed}");
    let pid = Mcp::row_of(&texts)["pid"]
        .as_u64()
        .expect("the runner's pid");
    super::kill(u32::try_from(pid).expect("a pid"));
    let (row, _) = mcp.told(&uri, "lost", |_| true);
    assert_eq!(row["id"], id.as_str());
    let (failed, texts) = mcp.tool("status", &json!({"id": id}));
    assert!(failed && texts[0].starts_with("exit 3, "), "{texts:?}");
}

#[test]
fn mcp_tasks_ends_when_its_input_closes_and_its_run_goes_on() {
    let place = Place::new(&scripted());
    let mut mcp = Mcp::start(&place, &[]);
    let id = mcp.run(&place, "Wait");
    reaches(&place, &id, "working");
    let subscribed = mcp.call("resources/subscribe", &json!({"uri": uri(&id)}));
    assert!(subscribed.get("result").is_some(), "{subscribed}");
    // A wait in flight is no reason to stay.
    mcp.ask(
        "tools/call",
        &json!({"name": "wait", "arguments": {"ids": [id], "timeout": 600}}),
    );
    let status = mcp.closed().expect("it ended once its input closed");
    assert!(status.success(), "{status:?}");
    let row = place.tasks()[&id].clone();
    assert_eq!(row["state"], "working", "{row}");
    let output = place.run(&["task", &id, "--stop"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
}

#[test]
fn mcp_tasks_a_canceled_wait_ends_and_is_not_answered_and_the_run_goes_on() {
    let place = Place::new(&scripted());
    let mut mcp = Mcp::start(&place, &[]);
    let id = mcp.run(&place, "Wait");
    reaches(&place, &id, "working");
    let waiting = mcp.ask(
        "tools/call",
        &json!({"name": "wait", "arguments": {"ids": [id], "timeout": 600}}),
    );
    mcp.write(
        &json!({"jsonrpc": "2.0", "method": "notifications/cancelled",
        "params": {"requestId": waiting, "reason": "the person moved on"}}),
    );
    // The wait has ended once its id may be used again: a call under an id being answered is refused.
    let until = Instant::now() + ANSWER;
    loop {
        mcp.write(
            &json!({"jsonrpc": "2.0", "id": waiting, "method": "tools/call",
            "params": {"name": "status", "arguments": {"id": id}}}),
        );
        let answer = mcp.answer(waiting);
        if answer.get("result").is_some() {
            assert_ne!(answer["result"]["isError"], true, "{answer}");
            break;
        }
        assert!(
            Instant::now() < until,
            "the canceled wait goes on: {answer}"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    let (failed, texts) = mcp.tool("status", &json!({"id": id}));
    assert!(!failed, "{texts:?}");
    assert_eq!(Mcp::row_of(&texts)["state"], "working");
    let (failed, texts) = mcp.tool("stop", &json!({"id": id}));
    assert!(!failed, "{texts:?}");
    assert_eq!(Mcp::row_of(&texts)["state"], "canceled");
    assert!(mcp.closed().is_some_and(|status| status.success()));
    // The run ended canceled with no answer to the wait, which would have said so.
    for message in mcp.rest() {
        assert!(
            message["id"] != waiting || message["result"]["isError"] != true,
            "{message}"
        );
    }
}

#[test]
fn mcp_tasks_refuses_a_run_of_another_home_in_the_commands_words() {
    let other = Place::new(&scripted());
    let id = other.detached("Wait", &["--role", "r"]);
    let place = Place::new(&scripted());
    let mut mcp = Mcp::start(&place, &[]);
    let (failed, texts) = mcp.tool("status", &json!({"id": id}));
    assert!(failed, "{texts:?}");
    assert_eq!(
        texts[0],
        format!(
            "exit 2, usage, or refused (an answer to a question that has ended, a run deeper than max_depth): no run {id}"
        )
    );
    for method in ["resources/subscribe", "resources/read"] {
        let answer = mcp.call(method, &json!({"uri": uri(&id)}));
        assert_eq!(answer["error"]["code"], -32002, "{method}: {answer}");
        assert!(
            answer["error"]["message"]
                .as_str()
                .is_some_and(|why| why.contains("no run")),
            "{answer}"
        );
    }
    let (failed, texts) = mcp.tool("send", &json!({"id": id, "text": "hello"}));
    assert!(failed && texts[0].contains("no run"), "{texts:?}");
    let answer = mcp.call("resources/read", &json!({"uri": "file:///etc/passwd"}));
    assert_eq!(answer["error"]["code"], -32602, "{answer}");
    let output = other.run(&["task", &id, "--stop"]);
    assert_eq!(output.status.code(), Some(0), "{}", said(&output));
}

#[test]
fn mcp_tasks_shows_what_a_run_s_agent_said_as_its_own_with_no_control_character() {
    let place = Place::new(&scripted());
    let mut mcp = Mcp::start(&place, &[]);
    let id = mcp.run(&place, "Say one \u{1b}[31mred \u{9b}2J");
    let (failed, texts) = mcp.tool("wait", &json!({"ids": [id]}));
    assert!(!failed, "{texts:?}");
    for text in &texts {
        assert!(!raw_control(text), "{text:?}");
    }
    let row = Mcp::row_of(&texts);
    assert_eq!(row["reply"], "one \u{1b}[31mred \u{9b}2J", "{row}");
    for line in &mcp.raw {
        assert!(!raw_control(line), "{line:?}");
    }
}

#[test]
fn mcp_tasks_run_starts_and_says_what_git_work_is_in_progress() {
    let place = Place::new(&scripted());
    let work = place.work();
    let git = work.join(".git");
    std::fs::create_dir(&git).expect("git directory");
    std::fs::write(git.join("CHERRY_PICK_HEAD"), "0\n").expect("state");
    let mut mcp = Mcp::start(&place, &[]);
    let (failed, texts) = mcp.tool("run", &json!({"brief": "Say hi", "cwd": work, "role": "r"}));
    assert!(!failed, "{texts:?}");
    assert_eq!(
        texts
            .iter()
            .filter(|text| text.contains("in the middle of a cherry-pick"))
            .count(),
        1,
        "{texts:?}"
    );
    assert!(Mcp::row_of(&texts)["id"].is_string());
}

#[test]
fn mcp_tasks_run_from_a_run_at_max_depth_is_refused_naming_it() {
    let place = Place::new(&scripted());
    let mut mcp = Mcp::start(&place, &[(canoa::brand::RUN_DEPTH, "2")]);
    let work = place.work();
    let (failed, texts) = mcp.tool(
        "run",
        &json!({"brief": "Say deepest", "cwd": work, "role": "r"}),
    );
    assert!(failed, "{texts:?}");
    assert!(
        texts[0].starts_with("exit 2, ") && texts[0].contains("max_depth is 2"),
        "{texts:?}"
    );
    assert!(place.tasks().is_empty());
}

#[test]
fn mcp_tasks_run_leaves_out_the_members_it_is_told_to() {
    let place = Place::new(&two_members());
    let mut mcp = Mcp::start(&place, &[]);
    let work = place.work();
    let (failed, texts) = mcp.tool(
        "run",
        &json!({"brief": "Say hello", "cwd": work, "role": "r", "not": ["ana"]}),
    );
    assert!(!failed, "{texts:?}");
    let id = Mcp::row_of(&texts)["id"]
        .as_str()
        .expect("an id")
        .to_owned();
    assert_eq!(place.tasks()[&id]["agent"], "bo");
    let (failed, texts) = mcp.tool(
        "run",
        &json!({"brief": "Say hello", "cwd": work, "role": "r", "not": ["ana", "bo"]}),
    );
    assert!(failed, "{texts:?}");
    assert!(
        texts[0].starts_with("exit 4, ") && texts[0].contains("left out of this run: ana, bo"),
        "{texts:?}"
    );
}
