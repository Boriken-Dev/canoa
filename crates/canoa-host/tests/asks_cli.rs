//! End-to-end checks for `canoa mcp-asks`, `canoa asks`, the dedicated `asks` grant, and what a notice sent to a ntfy-style server
//! contains.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests spawn processes and read files"
)]

mod linked;
mod support;

use std::io::{BufRead as _, BufReader, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use linked::{Hosted, ask, next};
use serde_json::{Value, json};
use support::{Host, with_link};

fn canoa_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_canoa"))
}

/// The next `asks/changed` push of `link` that says `id` stands as `state`; other pushes of the same ask come between.
fn changed(link: &canoa_host::Link, id: &str, state: &str) -> Value {
    loop {
        let push = next(link).unwrap_or_else(|why| panic!("no push for {id} {state}: {why}"));
        if push["method"] == "asks/changed"
            && push["params"]["id"] == id
            && push["params"]["state"] == state
        {
            return push;
        }
    }
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("canoa-asks-cli-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch dir");
    dir
}

fn run_cli(home: &Path, args: &[&str], extra_env: &[(&str, &str)]) -> std::process::Output {
    let mut cmd = Command::new(canoa_bin());
    cmd.args(args)
        .env("AGENTIC_PEER_HOME", home)
        .env("CANOA_CONFIG", home.join("canoa.cfg"))
        .env_remove("CLAUDE_CONFIG_DIR")
        .env_remove("CODEX_HOME")
        .env_remove("CANOA_ASKS_SESSION")
        .env_remove("CLAUDE_PROJECT_DIR")
        .env_remove(canoa::brand::AGENT_STARTED);
    for (k, v) in extra_env {
        cmd.env(k, v);
    }
    cmd.output().expect("canoa ran")
}

/// A stand-in terminal agent talking MCP JSON-RPC over stdio to `canoa mcp-asks`.
struct McpClient {
    child: Child,
    out: BufReader<std::process::ChildStdout>,
    next_id: u64,
}

impl McpClient {
    fn start(home: &Path, cwd: &Path, extra_args: &[&str]) -> Self {
        let mut cmd = Command::new(canoa_bin());
        cmd.arg("mcp-asks")
            .arg("--cwd")
            .arg(cwd)
            .args(extra_args)
            .env("AGENTIC_PEER_HOME", home)
            .env("CANOA_CONFIG", home.join("canoa.cfg"))
            .env_remove("CLAUDE_CONFIG_DIR")
            .env_remove("CODEX_HOME")
            .env_remove("CANOA_ASKS_SESSION")
            .env_remove("CLAUDE_PROJECT_DIR")
            .env_remove(canoa::brand::AGENT_STARTED)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = cmd.spawn().expect("mcp-asks spawned");
        let stdout = child.stdout.take().expect("stdout");
        Self {
            child,
            out: BufReader::new(stdout),
            next_id: 1,
        }
    }

    fn call(&mut self, method: &str, params: Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        let line = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });
        let stdin = self.child.stdin.as_mut().expect("stdin");
        writeln!(stdin, "{line}").expect("write");
        stdin.flush().expect("flush");
        let mut reply = String::new();
        self.out.read_line(&mut reply).expect("read");
        serde_json::from_str(&reply).unwrap_or_else(|why| panic!("invalid JSON {reply:?}: {why}"))
    }

    fn tool(&mut self, name: &str, arguments: Value) -> Value {
        let answer = self.call(
            "tools/call",
            json!({ "name": name, "arguments": arguments }),
        );
        assert!(answer["error"].is_null(), "MCP error for {name}: {answer}");
        let text = answer["result"]["content"][0]["text"]
            .as_str()
            .expect("tool content text");
        serde_json::from_str(text).unwrap_or_else(|why| panic!("tool text {text:?}: {why}"))
    }

    fn close(mut self) {
        drop(self.child.stdin.take());
        let status = self.child.wait().expect("wait");
        assert!(status.success(), "mcp-asks exited with {status}");
    }
}

#[test]
fn mcp_asks_and_cli_work_with_a_running_host_pushing_changes_and_delivering_answers() {
    let dir = scratch("with-host");
    let workspace = dir.join("project");
    std::fs::create_dir_all(&workspace).expect("workspace");

    // Start a real host with a link door on a home of its own.
    let hosted = Hosted::start("[host.services.asks]\ntick_ms = 50\nnotice_seconds = 0\n");
    let home = hosted.scratch.0.join("home");
    // Open an owner control link and watch asks/changed.
    let control = hosted.local.open("@control").expect("control link");
    let (watched, _) = ask(&control, 1, "asks/watch", json!({})).expect("asks/watch");
    assert!(watched.is_object(), "{watched}");

    // Stand-in terminal agent connects to `canoa mcp-asks` (no host session; workspace & session settled without asking agent).
    let mut agent = McpClient::start(&home, &workspace, &[]);
    let init = agent.call("initialize", json!({"protocolVersion": "2025-03-26"}));
    assert_eq!(init["result"]["serverInfo"]["name"], "canoa-asks");
    let listed_tools = agent.call("tools/list", json!({}));
    let names: Vec<&str> = listed_tools["result"]["tools"]
        .as_array()
        .expect("tools array")
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    assert_eq!(
        names,
        [
            "ask_add",
            "ask_list",
            "ask_read",
            "ask_update",
            "ask_withdraw"
        ]
    );

    // Agent leaves ask 1 through mcp-asks.
    let added1 = agent.tool(
        "ask_add",
        json!({
            "title": "Pick a cache backend",
            "choices": [{"label": "SQLite"}, {"label": "Memory"}],
            "meanwhile": "Keeping Memory for now"
        }),
    );
    let id1 = added1["ask"]["id"].as_str().expect("id1").to_owned();
    assert_eq!(added1["ask"]["state"], "open");
    assert!(
        added1["ask"]["session"]
            .as_str()
            .is_some_and(|s| s.starts_with("ext:")),
        "session settled externally: {added1}"
    );
    assert_eq!(
        added1["ask"]["workspace"],
        canoa_asks::workspace::key(&workspace.to_string_lossy())
    );

    // The running host finds what another program wrote, and its watched link is told.
    let push = changed(&control, &id1, "open");
    assert_eq!(push["params"]["by"], "agent", "{push}");

    let (listed, _) = ask(&control, 2, "asks/list", json!({})).expect("asks/list");
    assert_eq!(listed["total"], 1, "{listed}");
    assert_eq!(listed["asks"][0]["id"], id1);

    // Answer ask 1 through the running host.
    let (answered, _) = ask(
        &control,
        3,
        "asks/answer",
        json!({"id": id1, "revision": 1, "choices": ["1"], "text": "Use SQLite"}),
    )
    .expect("asks/answer");
    assert_eq!(answered["ask"]["state"], "answered");

    // Agent's next call to mcp-asks brings the answer in `from_the_person`, once only.
    let next_call = agent.tool("ask_list", json!({"state": "all"}));
    let from_person = next_call["from_the_person"]
        .as_array()
        .expect("from_the_person");
    assert_eq!(from_person.len(), 1, "{next_call}");
    assert_eq!(from_person[0]["id"], id1);
    assert_eq!(from_person[0]["text"], "Use SQLite");
    assert_eq!(from_person[0]["picked"][0]["label"], "SQLite");
    assert!(next_call["note"].as_str().is_some());

    // A subsequent tool call does NOT receive the same answer twice.
    let again = agent.tool("ask_list", json!({"state": "all"}));
    assert!(
        again.get("from_the_person").is_none()
            || again["from_the_person"]
                .as_array()
                .is_some_and(Vec::is_empty),
        "delivered once only: {again}"
    );

    // Leave ask 2 via mcp-asks, answer it in the host, and read it via `canoa asks waiting` (the hook path).
    let added2 = agent.tool(
        "ask_add",
        json!({"title": "Ship today?", "meanwhile": "Preparing notes"}),
    );
    let id2 = added2["ask"]["id"].as_str().expect("id2").to_owned();
    changed(&control, &id2, "open");
    let (answered2, _) = ask(
        &control,
        4,
        "asks/answer",
        json!({"id": id2, "revision": 1, "text": "Yes, ship it"}),
    )
    .expect("asks/answer");
    assert_eq!(answered2["ask"]["state"], "answered");

    // The host runs in this test's own process, so a program the test starts is one the host started: it answers nothing for
    // the person.
    let below = run_cli(&home, &["asks", "answer", &id2, "--text", "spoofed"], &[]);
    assert!(!below.status.success(), "{below:?}");
    assert!(
        String::from_utf8_lossy(&below.stderr).contains("what an agent starts does not answer"),
        "{below:?}"
    );

    // `canoa asks waiting --cwd <workspace> --json` delivers the waiting answer to a hook once.
    let cwd_str = workspace.to_string_lossy().into_owned();
    let wait_out = run_cli(
        &home,
        &["asks", "waiting", "--cwd", &cwd_str, "--json"],
        &[],
    );
    assert!(
        wait_out.status.success(),
        "waiting failed: {}",
        String::from_utf8_lossy(&wait_out.stderr)
    );
    let wait_json: Value = serde_json::from_slice(&wait_out.stdout).expect("waiting json");
    assert_eq!(wait_json["from_the_person"].as_array().unwrap().len(), 1);
    assert_eq!(wait_json["from_the_person"][0]["id"], id2);
    assert_eq!(wait_json["from_the_person"][0]["text"], "Yes, ship it");
    assert!(wait_json["note"].as_str().is_some());

    // Taking it is a write of another program too: the windows see it delivered.
    changed(&control, &id2, "delivered");

    // Second `canoa asks waiting` returns nothing waiting.
    let wait_empty = run_cli(
        &home,
        &["asks", "waiting", "--cwd", &cwd_str, "--json"],
        &[],
    );
    assert!(wait_empty.status.success());
    let wait_empty_json: Value =
        serde_json::from_slice(&wait_empty.stdout).expect("waiting empty json");
    assert!(
        wait_empty_json["from_the_person"]
            .as_array()
            .unwrap()
            .is_empty()
    );

    agent.close();
    hosted.stop();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cli_and_mcp_asks_work_without_a_host_running_and_refuse_agent_marked_answers() {
    let dir = scratch("without-host");
    let home = dir.join("home");
    let workspace = dir.join("work");
    std::fs::create_dir_all(&home).expect("home");
    std::fs::create_dir_all(&workspace).expect("workspace");
    let cwd_str = workspace.to_string_lossy().into_owned();

    // Add via `canoa asks add`, inspect via `list` and `show`, update, answer, and read via `waiting`.
    let added = run_cli(
        &home,
        &[
            "asks",
            "add",
            "Keep feature flag?",
            "--details",
            "Details here",
            "--choice",
            "Keep",
            "--choice",
            "Remove",
            "--meanwhile",
            "Keeping it",
            "--cwd",
            &cwd_str,
            "--json",
        ],
        &[],
    );
    assert!(
        added.status.success(),
        "add failed: {}",
        String::from_utf8_lossy(&added.stderr)
    );
    let added_json: Value = serde_json::from_slice(&added.stdout).expect("added json");
    let id1 = added_json["ask"]["id"].as_str().expect("id1").to_owned();

    let listed = run_cli(&home, &["asks", "list", "--json"], &[]);
    assert!(listed.status.success());
    let listed_json: Value = serde_json::from_slice(&listed.stdout).expect("list json");
    assert_eq!(listed_json["total"], 1);
    assert_eq!(listed_json["asks"][0]["id"], id1);

    let shown = run_cli(&home, &["asks", "show", &id1, "--json"], &[]);
    assert!(shown.status.success());
    let shown_json: Value = serde_json::from_slice(&shown.stdout).expect("show json");
    assert_eq!(shown_json["ask"]["title"], "Keep feature flag?");

    let updated = run_cli(
        &home,
        &[
            "asks",
            "update",
            &id1,
            "--title",
            "Keep the feature flag?",
            "--cwd",
            &cwd_str,
            "--json",
        ],
        &[],
    );
    assert!(
        updated.status.success(),
        "update failed: {}",
        String::from_utf8_lossy(&updated.stderr)
    );
    let updated_json: Value = serde_json::from_slice(&updated.stdout).expect("update json");
    assert_eq!(updated_json["ask"]["revision"], 2);

    // An agent-marked process cannot answer or dismiss asks.
    let blocked = run_cli(
        &home,
        &["asks", "answer", &id1, "--text", "spoofed"],
        &[(canoa::brand::AGENT_STARTED, "1")],
    );
    assert!(
        !blocked.status.success(),
        "agent-marked process must not answer asks"
    );

    let answered = run_cli(
        &home,
        &["asks", "answer", &id1, "--choice", "2", "--json"],
        &[],
    );
    assert!(
        answered.status.success(),
        "answer failed: {}",
        String::from_utf8_lossy(&answered.stderr)
    );

    // `canoa asks waiting` without a host prints the waiting answer and marks it delivered.
    let waiting = run_cli(
        &home,
        &["asks", "waiting", "--cwd", &cwd_str, "--json"],
        &[],
    );
    assert!(waiting.status.success());
    let waiting_json: Value = serde_json::from_slice(&waiting.stdout).expect("waiting json");
    assert_eq!(waiting_json["from_the_person"][0]["id"], id1);
    assert_eq!(
        waiting_json["from_the_person"][0]["picked"][0]["label"],
        "Remove"
    );

    // A stop hook is told on standard error with status 2, once; with nothing waiting it says nothing and ends with 0.
    let a0 = run_cli(
        &home,
        &["asks", "add", "Stop hook?", "--cwd", &cwd_str, "--json"],
        &[],
    );
    let id0 = serde_json::from_slice::<Value>(&a0.stdout).expect("json")["ask"]["id"]
        .as_str()
        .expect("id0")
        .to_owned();
    let said = run_cli(&home, &["asks", "answer", &id0, "--text", "Stop here"], &[]);
    assert!(
        said.status.success(),
        "{}",
        String::from_utf8_lossy(&said.stderr)
    );
    let stopped = run_cli(
        &home,
        &["asks", "waiting", "--cwd", &cwd_str, "--stop-hook"],
        &[],
    );
    assert_eq!(stopped.status.code(), Some(2), "{stopped:?}");
    assert!(stopped.stdout.is_empty(), "{stopped:?}");
    assert!(
        String::from_utf8_lossy(&stopped.stderr).contains("Stop here"),
        "{stopped:?}"
    );
    let again = run_cli(
        &home,
        &["asks", "waiting", "--cwd", &cwd_str, "--stop-hook"],
        &[],
    );
    assert_eq!(again.status.code(), Some(0), "{again:?}");
    assert!(
        again.stdout.is_empty() && again.stderr.is_empty(),
        "{again:?}"
    );

    // Add two more asks through mcp-asks with no host running: withdraw one, dismiss the other.
    let mut agent = McpClient::start(&home, &workspace, &[]);
    let a2 = agent.tool("ask_add", json!({"title": "Withdraw me"}));
    let id2 = a2["ask"]["id"].as_str().expect("id2").to_owned();
    let a3 = agent.tool("ask_add", json!({"title": "Dismiss me"}));
    let id3 = a3["ask"]["id"].as_str().expect("id3").to_owned();

    let withdrawn = run_cli(
        &home,
        &[
            "asks",
            "withdraw",
            &id2,
            "no longer needed",
            "--cwd",
            &cwd_str,
            "--json",
        ],
        &[],
    );
    assert!(withdrawn.status.success());
    let withdrawn_json: Value = serde_json::from_slice(&withdrawn.stdout).expect("withdrawn json");
    assert_eq!(withdrawn_json["ask"]["state"], "withdrawn");

    let dismissed = run_cli(
        &home,
        &["asks", "dismiss", &id3, "--text", "your call", "--json"],
        &[],
    );
    assert!(dismissed.status.success());
    let dismissed_json: Value = serde_json::from_slice(&dismissed.stdout).expect("dismissed json");
    assert_eq!(dismissed_json["ask"]["state"], "dismissed");

    // Next mcp-asks call gets the dismissal without any host running.
    let read_dismissal = agent.tool("ask_list", json!({"state": "all"}));
    assert_eq!(read_dismissal["from_the_person"][0]["id"], id3);
    assert_eq!(read_dismissal["from_the_person"][0]["what"], "dismissed");
    assert_eq!(
        read_dismissal["from_the_person"][0]["follow_ups"][0],
        "your call"
    );

    // A line over the limit is refused and skipped whole, and the next call is answered.
    let stdin = agent.child.stdin.as_mut().expect("stdin");
    writeln!(stdin, "{}", "x".repeat((8 << 20) + 10)).expect("write");
    stdin.flush().expect("flush");
    let mut refused = String::new();
    agent.out.read_line(&mut refused).expect("read");
    let refused: Value = serde_json::from_str(&refused).expect("refusal json");
    assert_eq!(refused["error"]["code"], -32600, "{refused}");
    assert!(agent.call("ping", json!({}))["error"].is_null());

    agent.close();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_paired_key_with_only_the_asks_grant_reads_watches_and_answers_asks_and_is_refused_services_and_notify()
 {
    let client = support::key();
    let peer_id = client.peer_id();
    let cfg = format!(
        "[host.control]\nlisten = \"127.0.0.1:0\"\ngrants = {{ \"{peer_id}\" = [\"asks\"] }}\n\
         [host.services.asks]\ntick_ms = 3600000\n"
    );
    let host = Host::start(&cfg, 1);
    host.pair(&client);
    let control_url = host.url("@control").to_owned();

    // Seed an ask directly in the host's home so the asks-only peer can read and answer it.
    let workspace = host.scratch.0.join("ws");
    std::fs::create_dir_all(&workspace).expect("ws");
    let added = run_cli(
        &host.home(),
        &[
            "asks",
            "add",
            "Approve icon?",
            "--cwd",
            &workspace.to_string_lossy(),
            "--json",
        ],
        &[],
    );
    assert!(
        added.status.success(),
        "add failed: {}",
        String::from_utf8_lossy(&added.stderr)
    );
    let id = serde_json::from_slice::<Value>(&added.stdout).unwrap()["ask"]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    with_link(&control_url, &client, host.peer, |rpc| {
        // Allowed: asks/watch, asks/list, asks/read, asks/answer.
        let watch = rpc
            .request("asks/watch", json!({}))
            .expect("asks/watch allowed");
        assert!(watch.is_object(), "{watch}");
        let listed = rpc
            .request("asks/list", json!({}))
            .expect("asks/list allowed");
        assert_eq!(listed["total"], 1, "{listed}");
        let answered = rpc
            .request(
                "asks/answer",
                json!({"id": id, "revision": 1, "text": "Approved"}),
            )
            .expect("asks/answer allowed");
        assert_eq!(answered["ask"]["state"], "answered", "{answered}");

        // `canoa asks dismiss` in another terminal goes through this host, which tells its windows: its own timer is an hour.
        rpc.updates.borrow_mut().clear();
        let dismissed = run_cli(&host.home(), &["asks", "dismiss", &id, "--json"], &[]);
        assert!(
            dismissed.status.success(),
            "{}",
            String::from_utf8_lossy(&dismissed.stderr)
        );
        // The push of the answer above may still be on its way.
        loop {
            let push = rpc
                .next_message(Duration::from_secs(10))
                .expect("the dismissal is pushed");
            assert_eq!(push["method"], "asks/changed", "{push}");
            if push["params"]["state"] == "dismissed" {
                break;
            }
        }

        // Refused: other session services, setup, and every notify/* method.
        for (method, params) in [
            ("mail/accounts", json!({})),
            ("memory/list", json!({})),
            ("setup/submit", json!({"need": "x", "values": {}})),
            ("notify/subscribe", json!({})),
            ("notify/attended", json!({})),
            ("notify/notifiers", json!({})),
            ("notify/events", json!({})),
            ("notify/test", json!({"name": "desktop"})),
            ("notify/keep", json!({"name": "desktop"})),
        ] {
            let error = rpc
                .request(method, params)
                .expect_err(&format!("asks-only key must be refused {method}"));
            assert_eq!(
                error["code"], -32001,
                "asks-only key must be refused {method}: {error}"
            );
        }
    })
    .expect("control link");
}

#[test]
fn ntfy_notice_for_an_ask_leaks_none_of_the_asks_text_and_carries_only_documented_fields() {
    let standin = canoa_ntfy::standin::Standin::start();
    let canaries = [
        "SECRET_ASK_TITLE_CANARY",
        "SECRET_ASK_DETAILS_CANARY",
        "SECRET_CHOICE_LABEL_CANARY",
        "SECRET_CHOICE_DETAIL_CANARY",
        "SECRET_MEANWHILE_CANARY",
        "SECRET_NEEDED_BY_CANARY",
        "SECRET_REFERENCE_CANARY",
    ];
    for redact in [false, true] {
        let cfg = format!(
            "[host.services.asks]\nnotice_seconds = 0\ntick_ms = 50\n\
             [notifications]\nask = [\"phone\"]\n\
             [notifications.notifiers.phone]\nprovider = \"ntfy\"\n\
             settings = {{ server = {:?}, topic = \"canoa-test\", page = \"https://canoa.example.test/\", redact = {redact} }}\n",
            standin.url()
        );
        let before = standin.published().len();
        let hosted = Hosted::start(&cfg);
        let home = hosted.scratch.0.join("home");
        let workspace = hosted.scratch.0.join("repo");
        std::fs::create_dir_all(&workspace).expect("ws");

        // Add an ask via `canoa mcp-asks` containing unique canaries in every agent-written field.
        let mut agent = McpClient::start(&home, &workspace, &[]);
        let added = agent.tool(
            "ask_add",
            json!({
                "title": canaries[0],
                "details": canaries[1],
                "choices": [{"label": canaries[2], "detail": canaries[3]}],
                "meanwhile": canaries[4],
                "needed_by": canaries[5],
                "references": [canaries[6]]
            }),
        );
        let id = added["ask"]["id"].as_str().expect("id").to_owned();

        // Wait for the notice to reach the standin ntfy server.
        let until = Instant::now() + Duration::from_secs(10);
        let notice = loop {
            let published = standin.published();
            if published.len() > before {
                break published[before].clone();
            }
            assert!(
                Instant::now() < until,
                "timed out waiting for ntfy notice (redact={redact})"
            );
            std::thread::sleep(Duration::from_millis(50));
        };

        let serialized = notice.body.to_string();
        for canary in &canaries {
            assert!(
                !serialized.contains(canary),
                "ntfy body leaked {canary} (redact={redact}): {serialized}"
            );
        }
        assert_eq!(notice.body["topic"], "canoa-test");
        assert_eq!(
            notice.body["click"],
            format!("https://canoa.example.test/?ask={id}"),
            "click link carries page and ask id: {}",
            notice.body
        );
        assert!(
            notice.body.get("actions").is_none(),
            "ask notice has no answer buttons: {}",
            notice.body
        );
        if redact {
            assert_eq!(notice.body["title"], "Canoa");
            assert_eq!(notice.body["message"], "ask");
        } else {
            assert_eq!(notice.body["title"], "A conversation");
            assert!(
                notice.body["message"]
                    .as_str()
                    .is_some_and(|m| m.contains("left something for you")),
                "unexpected plain message: {}",
                notice.body
            );
        }

        agent.close();
        hosted.stop();
    }
}

#[test]
fn canoa_run_gets_canoa_asks_and_leaves_an_ask_in_the_homes_store() {
    let scratch = support::Scratch::new();
    let home = scratch.0.join("home");
    let work = scratch.0.join("work");
    std::fs::create_dir_all(&home).expect("home");
    std::fs::create_dir_all(&work).expect("work");
    let cfg_path = scratch.0.join("canoa.cfg");
    let agent = support::example("stdio_agent", false);
    std::fs::write(
        &cfg_path,
        format!(
            "[host.agents.scripted]\nprogram = {}\nargs = [\"--scripted\", \"--mcp-http\", \"--modes=default,bypassPermissions\"]\n",
            support::quoted(&agent.to_string_lossy())
        ),
    )
    .expect("canoa.cfg");
    let brief_path = scratch.0.join("brief.txt");
    std::fs::write(
        &brief_path,
        r#"CallOn canoa-asks ask_add {"title":"From canoa run","meanwhile":"Keeping defaults"}"#,
    )
    .expect("brief");

    let mut cmd = support::host_command();
    let output = cmd
        .args([
            "run",
            "--agent",
            "scripted",
            "--cwd",
            &work.to_string_lossy(),
            "--brief",
            &brief_path.to_string_lossy(),
        ])
        .env("AGENTIC_PEER_HOME", &home)
        .env(canoa::brand::CONFIG, &cfg_path)
        .env_remove(canoa::brand::RUN_DEPTH)
        .output()
        .expect("canoa run");
    assert!(
        output.status.success(),
        "canoa run failed ({:?}):\nstdout: {}\nstderr: {}",
        output.status.code(),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let listed = run_cli(&home, &["asks", "list", "--json"], &[]);
    assert!(
        listed.status.success(),
        "asks list failed: {}",
        String::from_utf8_lossy(&listed.stderr)
    );
    let listed_json: Value = serde_json::from_slice(&listed.stdout).expect("list json");
    assert_eq!(listed_json["total"], 1, "{listed_json}");
    assert_eq!(listed_json["asks"][0]["title"], "From canoa run");
    assert_eq!(listed_json["asks"][0]["state"], "open");
}

#[test]
fn generic_service_command_refuses_agent_marked_and_host_descendant_calls() {
    let dir = scratch("service-check");
    let home = dir.join("home");
    let workspace = dir.join("work");
    std::fs::create_dir_all(&home).expect("home");
    std::fs::create_dir_all(&workspace).expect("workspace");
    let cwd_str = workspace.to_string_lossy().into_owned();

    let added = run_cli(
        &home,
        &[
            "asks",
            "add",
            "Check generic service?",
            "--cwd",
            &cwd_str,
            "--json",
        ],
        &[],
    );
    assert!(
        added.status.success(),
        "{}",
        String::from_utf8_lossy(&added.stderr)
    );
    let id = serde_json::from_slice::<Value>(&added.stdout).unwrap()["ask"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let params = json!({"id": id, "revision": 1, "text": "spoofed"}).to_string();

    // Without a running host, CANOA_AGENT_STARTED must block `canoa service asks answer` just like `canoa asks answer`.
    let marked = run_cli(
        &home,
        &["service", "asks", "answer", "--params", &params],
        &[(canoa::brand::AGENT_STARTED, "1")],
    );
    assert!(
        !marked.status.success(),
        "agent-marked `canoa service` must be refused: {marked:?}"
    );
    let shown = run_cli(&home, &["asks", "show", &id, "--json"], &[]);
    let shown_json: Value = serde_json::from_slice(&shown.stdout).unwrap();
    assert_eq!(shown_json["ask"]["state"], "open", "{shown_json}");

    // What reads, and every other service, is as it was: only the person's word on an ask is theirs alone.
    for (service, method) in [("asks", "list"), ("memory", "list")] {
        let read = run_cli(
            &home,
            &["service", service, method],
            &[(canoa::brand::AGENT_STARTED, "1")],
        );
        assert!(
            read.status.success(),
            "`canoa service {service} {method}`: {}",
            String::from_utf8_lossy(&read.stderr)
        );
    }

    // As the person (no mark, no host rejecting ancestry), `canoa service asks answer` succeeds.
    let ok = run_cli(
        &home,
        &["service", "asks", "answer", "--params", &params],
        &[],
    );
    assert!(
        ok.status.success(),
        "{}",
        String::from_utf8_lossy(&ok.stderr)
    );

    // With a running host in this process, a descendant without CANOA_AGENT_STARTED is refused by ancestry.
    let hosted = Hosted::start("[host.services.asks]\ntick_ms = 3600000\n");
    let host_home = hosted.scratch.0.join("home");
    let added2 = run_cli(
        &host_home,
        &["asks", "add", "Hosted check?", "--cwd", &cwd_str, "--json"],
        &[],
    );
    assert!(
        added2.status.success(),
        "{}",
        String::from_utf8_lossy(&added2.stderr)
    );
    let id2 = serde_json::from_slice::<Value>(&added2.stdout).unwrap()["ask"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let params2 = json!({"id": id2, "revision": 1, "text": "spoofed"}).to_string();
    let below = run_cli(
        &host_home,
        &["service", "asks", "answer", "--params", &params2],
        &[],
    );
    assert!(
        !below.status.success(),
        "descendant `canoa service` must be refused: {below:?}"
    );
    assert!(
        String::from_utf8_lossy(&below.stderr).contains("what an agent starts does not answer"),
        "{below:?}"
    );

    hosted.stop();
    let _ = std::fs::remove_dir_all(&dir);
}
