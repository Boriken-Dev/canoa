//! Environments through the real host, with a stand-in library (`environment_standin`) that offers two: `alpha` has every
//! capability and a folder of files, `beta` only runs programs. Each writes what it was asked to a log, so what reached it can be
//! read back. A session runs its agent in an environment, has its standard file and terminal tools served from one, or is given
//! environments as tools; the agent is told which it has and what each lacks. Everything is loopback and in folders of the test's
//! own; the agent is the scripted stand-in.
#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

mod linked;
mod support;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use canoa_host::Link;
use linked::{Hosted, ask, entry, next, said};
use serde_json::{Value, json};
use support::{Scratch, example, quoted};

const META: &str = "dev.boriken.canoa/environments";

/// The stand-in library, as the table of an environment names it.
fn standin(name: &str, kind: &str, dir: &Path) -> String {
    standin_with(name, kind, dir, "")
}

/// [`standin`] with more lines of its table (`extra`).
fn standin_with(name: &str, kind: &str, dir: &Path, extra: &str) -> String {
    let root = dir.join(name);
    std::fs::create_dir_all(&root).expect("a folder");
    format!(
        "[host.environments.{name}]\nkind = \"{kind}\"\nlibrary = {}\nroot = {}\nlog = {}\n{extra}\n\n",
        quoted(&example("environment_standin", true).to_string_lossy()),
        quoted(&root.to_string_lossy()),
        quoted(&dir.join(format!("{name}.log")).to_string_lossy()),
    )
}

/// Both environments and two entries of the scripted agent: `placed` runs in `alpha`, `plain` names none.
fn config(dir: &Path) -> String {
    let flags = "args = [\"--scripted\", \"--mcp-http\"]";
    format!(
        "{}{}{}{}",
        standin("alpha", "standin_a", dir),
        standin("beta", "standin_b", dir),
        entry("plain", flags),
        entry("placed", &format!("{flags}\nenvironment = \"alpha\"")),
    )
}

/// What `name` was asked, as its log says it, oldest first.
fn log(dir: &Path, name: &str) -> Vec<String> {
    std::fs::read_to_string(dir.join(format!("{name}.log")))
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect()
}

fn stdio_agent() -> String {
    example("stdio_agent", false).to_string_lossy().into_owned()
}

/// Opens a connection that asks `meta` of environments and a session on it; the agent's first words.
fn session_with(link: &Link, meta: &Value, work: &Path) -> String {
    let mut params = json!({"protocolVersion": 1, "clientCapabilities": {}});
    if !meta.is_null() {
        params["_meta"] = json!({ META: meta });
    }
    ask(link, 1, "initialize", params).expect("initialize is answered");
    let (session, _) = ask(
        link,
        2,
        "session/new",
        json!({"cwd": work.to_string_lossy(), "mcpServers": []}),
    )
    .expect("a session");
    session["sessionId"].as_str().expect("an id").to_owned()
}

/// What the agent says to `text`.
fn say(link: &Link, id: u64, session: &str, text: &str) -> String {
    let (_, updates) = ask(
        link,
        id,
        "session/prompt",
        json!({"sessionId": session, "prompt": [{"type": "text", "text": text}]}),
    )
    .expect("the turn is answered");
    said(&updates)
}

fn work(dir: &Scratch) -> PathBuf {
    let work = dir.0.join("work");
    std::fs::create_dir_all(&work).expect("a folder");
    work
}

fn tools_of(said: &str) -> Vec<String> {
    said.split(',').map(str::to_owned).collect()
}

#[test]
fn an_entry_that_names_an_environment_starts_its_agent_there_and_one_that_names_none_does_not() {
    let dir = Scratch::new();
    let work = work(&dir);
    let host = Hosted::start_with_setup(config, &[]);
    let path = host.scratch.0.clone();

    let there = host.local.open("placed").expect("a link");
    let session = session_with(&there, &Value::Null, &work);
    assert!(say(&there, 3, &session, "Pid").starts_with("pid: "));
    assert_eq!(
        log(&path, "alpha"),
        [format!("standin_a spawn {}", stdio_agent())],
        "the agent's program was started through the environment's spawner"
    );

    // The control: the entry with no environment starts its agent here, and nothing reaches the environment.
    let before = log(&path, "alpha").len();
    let here = host.local.open("plain").expect("a link");
    let session = session_with(&here, &Value::Null, &work);
    assert!(say(&here, 3, &session, "Pid").starts_with("pid: "));
    assert_eq!(log(&path, "alpha").len(), before);
    host.stop();
}

#[test]
fn a_client_may_ask_for_the_environment_the_agent_runs_in_and_a_name_the_host_lacks_is_refused() {
    let dir = Scratch::new();
    let work = work(&dir);
    let host = Hosted::start_with_setup(config, &[]);
    let path = host.scratch.0.clone();

    let link = host.local.open("plain").expect("a link");
    let session = session_with(&link, &json!({"run": "beta"}), &work);
    // The first prompt carries what the agent is told about where it runs.
    let told = say(&link, 3, &session, "Briefing");
    assert!(
        told.contains("Environments available in this session"),
        "{told}"
    );
    assert!(told.contains("- beta (Stand-in B"), "{told}");
    assert!(told.contains("the agent's program runs here"), "{told}");
    assert!(
        told.contains("Lacks: no interactive shell here; no files here"),
        "{told}"
    );
    assert_eq!(
        log(&path, "beta"),
        [format!("standin_b spawn {}", stdio_agent())]
    );

    let refused = host.local.open("plain").expect("a link");
    let error = ask(
        &refused,
        1,
        "initialize",
        json!({"protocolVersion": 1, "clientCapabilities": {}, "_meta": {META: {"run": "nowhere"}}}),
    )
    .expect_err("turned away");
    assert!(error.contains("nowhere"), "{error}");
    host.stop();
}

#[test]
fn an_agent_that_cannot_start_in_its_environment_answers_the_client_why() {
    let dir = Scratch::new();
    let missing = dir.0.join("no-such-agent");
    let host = Hosted::start_with_setup(
        |path| {
            format!(
                "{}[host.agents.lost]\nprogram = {}\nlisten = \"127.0.0.1:0\"\nenvironment = \"alpha\"\n",
                standin("alpha", "standin_a", path),
                quoted(&missing.to_string_lossy()),
            )
        },
        &[],
    );
    let link = host.local.open("lost").expect("a link");
    let refused = ask(
        &link,
        1,
        "initialize",
        json!({"protocolVersion": 1, "clientCapabilities": {}}),
    )
    .expect_err("there is no agent to answer");
    assert!(
        refused.contains("-32603")
            && refused.contains("could not start in the environment alpha")
            && refused.contains("the program was not found"),
        "{refused}"
    );
    host.stop();
}

#[test]
fn a_session_reopened_in_a_folder_the_environment_lacks_is_refused_and_one_it_has_is_not() {
    let dir = Scratch::new();
    let work = work(&dir);
    let host = Hosted::start_with_setup(config, &[]);
    let path = host.scratch.0.clone();
    // The folder exists in alpha's files and nowhere on this computer, so only the environment can say so.
    std::fs::create_dir_all(path.join("alpha").join("srv").join("project")).expect("a folder");
    let present = "/srv/project";
    assert!(
        !Path::new(present).exists(),
        "the control needs a path this computer lacks"
    );

    let link = host.local.open("placed").expect("a link");
    let session = session_with(&link, &Value::Null, &work);
    let reopen = |id: u64, method: &str, cwd: &str| {
        ask(
            &link,
            id,
            method,
            json!({"sessionId": session, "cwd": cwd, "mcpServers": []}),
        )
    };
    for (id, method) in [(3, "session/load"), (4, "session/resume")] {
        let refused = reopen(id, method, "/srv/deleted").expect_err("the folder is not in alpha");
        assert!(
            refused.contains("-32602")
                && refused.contains("/srv/deleted")
                && refused.contains("no longer exists")
                && refused.contains("alpha"),
            "{refused}"
        );
    }
    assert!(
        log(&path, "alpha").contains(&"standin_a open_dir /srv/deleted".to_owned()),
        "the environment was asked: {:?}",
        log(&path, "alpha")
    );
    reopen(5, "session/load", present).expect("a folder alpha has is loaded");
    host.stop();
}

#[test]
fn a_session_reopened_where_the_environment_cannot_be_asked_about_files_is_not_refused() {
    let dir = Scratch::new();
    let work = work(&dir);
    let host = Hosted::start_with_setup(config, &[]);
    let link = host.local.open("plain").expect("a link");
    // beta runs programs only: it has no file service to ask.
    let session = session_with(&link, &json!({"run": "beta"}), &work);
    ask(
        &link,
        3,
        "session/load",
        json!({"sessionId": session, "cwd": "/srv/anywhere", "mcpServers": []}),
    )
    .expect("a folder that cannot be checked is passed on to the agent");
    host.stop();
}

#[test]
fn an_agents_file_and_terminal_calls_are_answered_from_the_environment_that_offers_them() {
    let dir = Scratch::new();
    let work = work(&dir);
    let host = Hosted::start_with_setup(config, &[]);
    let path = host.scratch.0.clone();
    std::fs::create_dir_all(path.join("alpha").join("src")).expect("a folder");
    std::fs::write(path.join("alpha").join("src").join("a.txt"), "one\ntwo\n").expect("a file");

    let link = host.local.open("plain").expect("a link");
    let session = session_with(&link, &json!({"serve": "alpha"}), &work);
    // The first prompt carries the briefing: how the environment is attached.
    let told = say(&link, 3, &session, "Briefing");
    assert!(
        told.contains("files it reads and writes and commands it runs"),
        "{told}"
    );
    assert!(told.contains("snapshot"), "{told}");
    assert!(!told.contains("Lacks"), "alpha lacks nothing: {told}");

    let caps: Value = serde_json::from_str(
        say(&link, 4, &session, "ClientCaps")
            .strip_prefix("client: ")
            .expect("what the client advertised"),
    )
    .expect("JSON");
    assert_eq!(
        caps,
        json!({"fs": {"readTextFile": true, "writeTextFile": true}, "terminal": true})
    );

    assert_eq!(
        say(&link, 5, &session, "ClientRead /src/a.txt"),
        "one\ntwo\n"
    );
    assert_eq!(
        say(&link, 6, &session, "ClientWrite /out/b.txt hello"),
        "written"
    );
    assert_eq!(
        std::fs::read_to_string(path.join("alpha").join("out").join("b.txt"))
            .expect("written there"),
        "hello"
    );
    let run = if cfg!(windows) {
        "ClientRun cmd.exe /c echo served"
    } else {
        "ClientRun echo served"
    };
    assert_eq!(say(&link, 7, &session, run), "exit=0 output=served");

    let asked = log(&path, "alpha");
    assert!(
        asked.contains(&"standin_a open_dir /src".to_owned()),
        "{asked:?}"
    );
    assert!(
        asked.contains(&"standin_a open_dir /out".to_owned()),
        "{asked:?}"
    );
    assert!(
        asked
            .iter()
            .any(|line| line.starts_with("standin_a spawn ") && !line.contains("stdio_agent")),
        "the program the agent ran went through the environment: {asked:?}"
    );
    host.stop();
}

#[test]
fn a_capability_the_environment_lacks_is_not_advertised_and_a_call_for_it_is_refused_naming_it() {
    let dir = Scratch::new();
    let work = work(&dir);
    let host = Hosted::start_with_setup(config, &[]);
    let path = host.scratch.0.clone();

    let link = host.local.open("plain").expect("a link");
    let session = session_with(&link, &json!({"serve": "beta"}), &work);
    let told = say(&link, 3, &session, "Briefing");
    assert!(
        told.contains("Lacks: no interactive shell here; no files here"),
        "{told}"
    );
    let caps = say(&link, 4, &session, "ClientCaps");
    assert!(
        caps.contains(r#""readTextFile":false"#) && caps.contains(r#""terminal":true"#),
        "{caps}"
    );

    // The agent calls anyway: the host refuses and never asks the environment.
    let read = say(&link, 5, &session, "ClientRead /a.txt");
    assert!(read.starts_with("refused: "), "{read}");
    assert!(read.contains("no capability fs.read"), "{read}");
    let write = say(&link, 6, &session, "ClientWrite /a.txt x");
    assert!(write.contains("no capability fs.write"), "{write}");
    assert!(
        !log(&path, "beta")
            .iter()
            .any(|line| line.contains("open_dir")),
        "{:?}",
        log(&path, "beta")
    );
    host.stop();
}

#[test]
fn an_agent_whose_vendor_takes_no_server_is_offered_no_environment_as_tools_and_is_told_of_none() {
    let dir = Scratch::new();
    let work = work(&dir);
    let flags = "args = [\"--scripted\", \"--mcp-http\"]";
    let host =
        Hosted::start_with_setup(|dir| format!("{}{}", config(dir), entry("Pi", flags)), &[]);
    let tools = json!({"tools": ["alpha", "beta"]});

    let link = host.local.open("Pi").expect("a link");
    let session = session_with(&link, &tools, &work);
    let told = say(&link, 3, &session, "Briefing");
    assert!(!told.contains("env_alpha"), "{told}");
    assert!(!told.contains("- alpha (Stand-in A"), "{told}");

    // The control: the same program under a name no vendor answers for is given both.
    let link = host.local.open("plain").expect("a link");
    let session = session_with(&link, &tools, &work);
    let told = say(&link, 3, &session, "Briefing");
    assert!(
        told.contains("env_alpha") && told.contains("env_beta"),
        "{told}"
    );
    host.stop();
}

#[test]
fn environments_offered_as_tools_are_one_server_each_with_a_tool_for_each_capability() {
    let dir = Scratch::new();
    let work = work(&dir);
    let host = Hosted::start_with_setup(config, &[]);
    let path = host.scratch.0.clone();

    let link = host.local.open("plain").expect("a link");
    let session = session_with(&link, &json!({"tools": ["alpha", "beta"]}), &work);
    // Opening the session gave it the servers: the agent says which it was given.
    let told = say(&link, 3, &session, "Briefing");
    assert!(
        told.contains("env_alpha") && told.contains("env_beta"),
        "{told}"
    );
    assert!(told.contains("- alpha (Stand-in A"), "{told}");
    assert!(told.contains("- beta (Stand-in B"), "{told}");

    let mut all = tools_of(&say(&link, 4, &session, "ListOn env_alpha"));
    all.sort();
    assert_eq!(
        all,
        [
            "apply_patch",
            "call_snapshot",
            "edit",
            "exec",
            "fs_list",
            "fs_read",
            "fs_write",
            "terminal_close",
            "terminal_open",
            "terminal_read",
            "terminal_send"
        ]
    );
    assert_eq!(say(&link, 5, &session, "ListOn env_beta"), "exec");

    assert_eq!(
        say(
            &link,
            6,
            &session,
            r#"CallOn env_alpha fs_write {"path":"/t/x.txt","content":"tool-written"}"#
        ),
        "written"
    );
    assert_eq!(
        say(
            &link,
            7,
            &session,
            r#"CallOn env_alpha fs_read {"path":"/t/x.txt"}"#
        ),
        "tool-written"
    );
    let listed = say(
        &link,
        8,
        &session,
        r#"CallOn env_alpha fs_list {"path":"/t"}"#,
    );
    assert!(listed.starts_with("x.txt"), "{listed}");
    assert_eq!(
        say(
            &link,
            9,
            &session,
            r#"CallOn env_alpha call_snapshot {"arguments":{"label":"a"}}"#
        ),
        "snapshot taken"
    );
    assert!(
        log(&path, "alpha").contains(&r#"standin_a call snapshot {"label":"a"}"#.to_owned()),
        "{:?}",
        log(&path, "alpha")
    );
    let exec = if cfg!(windows) {
        r#"CallOn env_alpha exec {"program":"cmd.exe","args":["/c","echo","by-tool"]}"#
    } else {
        r#"CallOn env_alpha exec {"program":"echo","args":["by-tool"]}"#
    };
    let ran = say(&link, 10, &session, exec);
    assert!(
        ran.starts_with("exit: 0") && ran.contains("by-tool"),
        "{ran}"
    );

    // `beta` lacks files: the tool is not listed, and a call for it is refused naming the capability, never made.
    let refused = say(
        &link,
        11,
        &session,
        r#"CallOn env_beta fs_read {"path":"/x.txt"}"#,
    );
    assert!(refused.starts_with("error: "), "{refused}");
    assert!(refused.contains("no capability fs.read"), "{refused}");
    assert!(
        !log(&path, "beta")
            .iter()
            .any(|line| line.contains("open_dir"))
    );
    host.stop();
}

/// The text of the `terminal/output` notices among `messages`.
fn output_of(messages: &[Value]) -> String {
    let mut text = String::new();
    for message in messages {
        if message["method"] == "terminal/output"
            && let Some(data) = message["params"]["data"].as_str()
        {
            text.push_str(&String::from_utf8_lossy(
                &data_encoding::BASE64
                    .decode(data.as_bytes())
                    .expect("base64"),
            ));
        }
    }
    text
}

/// The output a terminal pushed, until `wanted` is in it. `before` is what `ask` kept while it waited for an answer: a shell's
/// output may reach the link ahead of the answer to the request that caused it, so it is part of what was pushed.
fn output_until(link: &Link, before: &[Value], wanted: &str) -> String {
    let until = Instant::now() + Duration::from_secs(20);
    let mut seen = output_of(before);
    while Instant::now() < until && !seen.contains(wanted) {
        let Ok(message) = next(link) else { break };
        seen.push_str(&output_of(&[message]));
    }
    seen
}

#[test]
fn a_terminal_opens_in_an_environment_that_offers_one_and_is_refused_by_one_that_does_not() {
    let host = Hosted::start_with_setup(config, &[]);
    let path = host.scratch.0.clone();
    let control = host.local.open("@control").expect("a link");

    let (opened, mut pushed) = ask(
        &control,
        1,
        "terminal/open",
        json!({"environment": "alpha"}),
    )
    .expect("a terminal opens in alpha");
    assert_eq!(opened["environment"], "alpha", "{opened}");
    let id = opened["id"].as_u64().expect("an id");
    let shell = opened["shell"].as_str().expect("the shell alpha names");
    assert!(
        log(&path, "alpha").contains(&format!("standin_a spawn {shell} (terminal)")),
        "{:?}",
        log(&path, "alpha")
    );
    let typed = data_encoding::BASE64.encode(b"echo typed-in-alpha\r\n");
    let (_, typed_updates) = ask(
        &control,
        2,
        "terminal/write",
        json!({"id": id, "data": typed}),
    )
    .expect("typed");
    pushed.extend(typed_updates);
    let seen = output_until(&control, &pushed, "typed-in-alpha");
    assert!(seen.contains("typed-in-alpha"), "{seen}");
    ask(&control, 3, "terminal/close", json!({"id": id})).expect("closed");

    // `beta` runs programs and has no terminal: the request is refused naming the capability, and nothing is started.
    let before = log(&path, "beta").len();
    let refused =
        ask(&control, 4, "terminal/open", json!({"environment": "beta"})).expect_err("refused");
    assert!(refused.contains("no capability terminal"), "{refused}");
    assert_eq!(log(&path, "beta").len(), before);
    let missing = ask(
        &control,
        5,
        "terminal/open",
        json!({"environment": "nowhere"}),
    )
    .expect_err("refused");
    assert!(missing.contains("nowhere"), "{missing}");
    host.stop();
}

/// Gives Claude's provider a login of the tests' own, in a folder every test of this process shares, so it asks nobody.
fn claude_has_a_login() {
    static HOME: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    HOME.get_or_init(|| {
        let home = std::env::temp_dir().join(format!("ct{}-claude-home", std::process::id()));
        std::fs::create_dir_all(&home).expect("a folder");
        std::fs::write(home.join(".credentials.json"), "{\"fixture\":true}").expect("a login");
        // SAFETY: set once, before the host of any test that reads it starts.
        unsafe { std::env::set_var("CLAUDE_CONFIG_DIR", &home) };
        home
    });
}

/// Makes a stand-in this computer's Claude Code, for what the host reads here of an entry that names no program (its login, its
/// models): every test of this process shares it. An environment's own lookup does not use it.
fn claude_here_is_a_stand_in() {
    static HERE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    HERE.get_or_init(|| {
        let dir = std::env::temp_dir().join(format!("ct{}-claude-program", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a folder");
        let here = dir.join(format!("claude{}", std::env::consts::EXE_SUFFIX));
        std::fs::copy(example("harness_standin", false), &here).expect("the stand-in is copied");
        // SAFETY: set once, before the host of any test that reads it starts.
        unsafe { std::env::set_var("COQUI_ACP_CLAUDE_EXECUTABLE", &here) };
        here
    });
}

/// Waits until `name`'s log has a line that `wanted` accepts.
fn log_holds(dir: &Path, name: &str, wanted: impl Fn(&str) -> bool) -> bool {
    let until = Instant::now() + Duration::from_secs(20);
    while Instant::now() < until {
        if log(dir, name).iter().any(|line| wanted(line)) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}

#[test]
fn a_harness_entry_in_an_environment_has_its_program_started_through_the_environments_spawner() {
    let dir = Scratch::new();
    let work = work(&dir);
    // The harness's program is a stand-in that reads nobody's login; its home is a folder of the test's own all the same.
    let claude = dir
        .0
        .join(format!("claude{}", std::env::consts::EXE_SUFFIX));
    std::fs::copy(example("harness_standin", false), &claude).expect("the stand-in is copied");
    claude_has_a_login();
    let host = Hosted::start_with_setup(
        |path| {
            format!(
                "{}[host.agents.Claude]\nharness = \"claude\"\nexecutable = {}\nlisten = \"127.0.0.1:0\"\nenvironment = \"beta\"\n",
                standin("beta", "standin_b", path),
                quoted(&claude.to_string_lossy()),
            )
        },
        &[],
    );
    let path = host.scratch.0.clone();
    let link = host.local.open("Claude").expect("a link");
    let session = session_with(&link, &Value::Null, &work);
    assert!(!session.is_empty());
    let started = claude.to_string_lossy().into_owned();
    assert!(
        log_holds(&path, "beta", |line| line
            == format!("standin_b spawn {started}")),
        "the harness's program was started through the environment: {:?}",
        log(&path, "beta")
    );
    host.stop();
}

#[test]
fn an_agents_program_is_looked_up_in_the_install_folders_of_the_environments_own_system() {
    let dir = Scratch::new();
    let work = work(&dir);
    let installed = dir.0.join("claude");
    std::fs::copy(example("harness_standin", false), &installed).expect("the stand-in is copied");
    claude_has_a_login();
    claude_here_is_a_stand_in();
    let host = Hosted::start_with_setup(
        |path| {
            let text = standin_with(
                "alpha",
                "standin_a",
                path,
                "os = \"linux\"\nhome = \"/home/ana\"",
            );
            // Claude's install folder on Linux, under the folder the environment's files are in; on this computer the file that
            // is run has the suffix its system asks for.
            let bin = path.join("alpha/home/ana/.local/bin");
            std::fs::create_dir_all(&bin).expect("a folder");
            std::fs::copy(&installed, bin.join("claude")).expect("the program is there");
            if cfg!(windows) {
                std::fs::copy(&installed, bin.join("claude.exe")).expect("and here");
            }
            format!(
                "{text}[host.agents.Claude]\nharness = \"claude\"\nlisten = \"127.0.0.1:0\"\nenvironment = \"alpha\"\n"
            )
        },
        &[],
    );
    let path = host.scratch.0.clone();
    let link = host.local.open("Claude").expect("a link");
    // What the session does after the program starts is not the point; where it was looked for is.
    let _ = ask(
        &link,
        1,
        "initialize",
        json!({"protocolVersion": 1, "clientCapabilities": {}}),
    );
    let _ = ask(
        &link,
        2,
        "session/new",
        json!({"cwd": work.to_string_lossy(), "mcpServers": []}),
    );
    assert!(
        log_holds(&path, "alpha", |line| line
            == "standin_a spawn /home/ana/.local/bin/claude"),
        "the program was found in the Linux install folder and started by its Linux path: {:?}",
        log(&path, "alpha")
    );
    assert!(
        log(&path, "alpha")
            .iter()
            .all(|line| !line.contains(".exe") && !line.contains('\\')),
        "no path or suffix of this computer's reached the environment: {:?}",
        log(&path, "alpha")
    );
    host.stop();
}

/// What each start and terminal of `name` set and removed, by variable name, a line each.
fn variables(dir: &Path, name: &str) -> Vec<String> {
    std::fs::read_to_string(dir.join(format!("{name}.variables")))
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect()
}

#[test]
fn nothing_about_the_agents_mark_is_sent_to_an_environment_on_another_computer() {
    const MARK: &str = "CANOA_AGENT_STARTED";
    let dir = Scratch::new();
    let work = work(&dir);
    let installed = dir.0.join("claude");
    std::fs::copy(example("harness_standin", false), &installed).expect("the stand-in is copied");
    claude_has_a_login();
    claude_here_is_a_stand_in();
    // `alpha` says it is another computer, a Linux one; `beta` is this computer, the control.
    let host = Hosted::start_with_setup(
        |path| {
            let alpha = standin_with(
                "alpha",
                "standin_a",
                path,
                "os = \"linux\"\nhome = \"/home/ana\"",
            );
            let bin = path.join("alpha/home/ana/.local/bin");
            std::fs::create_dir_all(&bin).expect("a folder");
            std::fs::copy(&installed, bin.join("claude")).expect("the program is there");
            if cfg!(windows) {
                std::fs::copy(&installed, bin.join("claude.exe")).expect("and here");
            }
            // The stand-in for another computer runs an absolute path as the file of that path under its folder, so what
            // the entry and the terminal name is there too. A Windows path is not rewritten.
            #[cfg(unix)]
            for program in [example("stdio_agent", false), PathBuf::from("/bin/sh")] {
                let there = path
                    .join("alpha")
                    .join(program.strip_prefix("/").expect("an absolute path"));
                std::fs::create_dir_all(there.parent().expect("a folder")).expect("a folder");
                std::os::unix::fs::symlink(&program, there).expect("the program is there");
            }
            let flags = "args = [\"--scripted\", \"--mcp-http\"]";
            format!(
                "{alpha}{}{}{}[host.agents.Claude]\nharness = \"claude\"\nlisten = \"127.0.0.1:0\"\nenvironment = \"alpha\"\n",
                standin("beta", "standin_b", path),
                entry("plain", flags),
                entry("placed", &format!("{flags}\nenvironment = \"alpha\"")),
            )
        },
        &[],
    );
    let path = host.scratch.0.clone();

    // An entry's program, and a harness's program.
    let there = host.local.open("placed").expect("a link");
    let session = session_with(&there, &Value::Null, &work);
    assert!(say(&there, 3, &session, "Pid").starts_with("pid: "));
    let claude = host.local.open("Claude").expect("a link");
    let _ = session_with(&claude, &Value::Null, &work);
    assert!(log_holds(&path, "alpha", |line| line
        == "standin_a spawn /home/ana/.local/bin/claude"));

    // A command an agent's tool starts.
    let tools = host.local.open("plain").expect("a link");
    let session = session_with(&tools, &json!({"tools": ["alpha"]}), &work);
    let exec = if cfg!(windows) {
        r#"CallOn env_alpha exec {"program":"cmd.exe","args":["/c","echo","by-tool"]}"#
    } else {
        r#"CallOn env_alpha exec {"program":"echo","args":["by-tool"]}"#
    };
    let ran = say(&tools, 3, &session, exec);
    assert!(ran.contains("by-tool"), "{ran}");

    // The person's terminal.
    let control = host.local.open("@control").expect("a link");
    let (opened, _) = ask(
        &control,
        1,
        "terminal/open",
        json!({"environment": "alpha"}),
    )
    .expect("a terminal opens in alpha");
    ask(&control, 2, "terminal/close", json!({"id": opened["id"]})).expect("closed");

    let sent = variables(&path, "alpha");
    let agent = stdio_agent();
    for wanted in [
        agent.as_str(),
        "/home/ana/.local/bin/claude",
        if cfg!(windows) {
            "standin_a spawn cmd.exe sets="
        } else {
            "standin_a spawn echo sets="
        },
        "(terminal)",
    ] {
        assert!(
            sent.iter().any(|line| line.contains(wanted)),
            "nothing recorded for {wanted}: {sent:?}"
        );
    }
    let marked: Vec<&String> = sent.iter().filter(|line| line.contains(MARK)).collect();
    assert!(
        marked.is_empty(),
        "a computer that is not this one was told of the mark: {marked:#?}"
    );

    // The control: the environment that is this computer is told.
    let here = host.local.open("plain").expect("a link");
    let _ = session_with(&here, &json!({"run": "beta"}), &work);
    let told = variables(&path, "beta");
    assert!(
        told.iter().any(|line| line.contains(MARK)),
        "the environment that is this computer was not told: {told:?}"
    );
    host.stop();
}

fn row_named(listed: &Value, name: &str) -> Value {
    listed["environments"]
        .as_array()
        .expect("rows")
        .iter()
        .find(|row| row["name"] == name)
        .cloned()
        .unwrap_or_else(|| panic!("no row {name} in {listed}"))
}

#[test]
fn the_control_channel_lists_the_environments_with_what_each_offers_and_the_agents_that_run_in_them()
 {
    let host = Hosted::start_with_setup(config, &[]);
    let control = host.local.open("@control").expect("a link");
    let (listed, _) = ask(&control, 1, "environments/list", json!({})).expect("listed");
    let names: Vec<&str> = listed["environments"]
        .as_array()
        .expect("rows")
        .iter()
        .filter_map(|row| row["name"].as_str())
        .collect();
    assert_eq!(names, ["here", "alpha", "beta"], "{listed}");

    let here = row_named(&listed, "here");
    assert_eq!(
        (here["here"].clone(), here["state"].clone()),
        (json!(true), json!("ready"))
    );
    assert!(
        here["settings"].is_null(),
        "this computer has no table: {here}"
    );

    let alpha = row_named(&listed, "alpha");
    assert_eq!(alpha["kind"], "standin_a");
    assert_eq!(alpha["state"], "ready");
    assert_eq!(alpha["agents"], json!(["placed"]), "{alpha}");
    let offers: Vec<&str> = alpha["offers"]
        .as_array()
        .expect("offers")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    for wanted in ["exec", "terminal", "fs.read", "fs.write", "snapshot"] {
        assert!(
            offers.contains(&wanted),
            "alpha offers {wanted}: {offers:?}"
        );
    }
    let beta = row_named(&listed, "beta");
    let beta_offers: Vec<&str> = beta["offers"]
        .as_array()
        .expect("offers")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert_eq!(beta_offers, ["exec"], "beta only runs programs: {beta}");
    assert_eq!(beta["agents"], json!([]));
    host.stop();
}

#[test]
fn a_waiting_environment_lists_the_id_and_command_that_approve_this_host_and_a_ready_one_lists_none()
 {
    const ID: &str = "sha256:2222222222222222222222222222222222222222222222222222222222222222";
    let setup = |dir: &Path| {
        format!(
            "{}{}{}",
            standin("alpha", "standin_a", dir),
            standin_with("lab", "standin_b", dir, &format!("waiting_for = \"{ID}\"")),
            entry("plain", "args = [\"--scripted\", \"--mcp-http\"]"),
        )
    };
    let host = Hosted::start_with_setup(setup, &[]);
    let control = host.local.open("@control").expect("a link");
    let (listed, _) = ask(&control, 1, "environments/list", json!({})).expect("listed");
    let lab = row_named(&listed, "lab");
    assert_eq!(lab["state"], "waiting", "{lab}");
    assert_eq!(
        lab["approval"],
        json!({
            "client": ID,
            "allow": ["exec"],
            "command": format!("standin approve {ID} --allow exec"),
        }),
        "{lab}"
    );
    assert!(
        row_named(&listed, "alpha")["approval"].is_null(),
        "a ready environment has nothing to approve: {listed}"
    );
    host.stop();
}

#[test]
fn the_control_channel_offers_the_kinds_the_libraries_add_with_the_form_of_their_settings() {
    let host = Hosted::start_with_setup(config, &[]);
    let control = host.local.open("@control").expect("a link");
    let (offered, _) = ask(&control, 1, "environments/offers", json!({})).expect("offered");
    let offers = offered["offers"].as_array().expect("offers");
    let kind = |id: &str| {
        offers
            .iter()
            .find(|offer| offer["kind"] == id)
            .unwrap_or_else(|| panic!("no kind {id} in {offered}"))
            .clone()
    };
    // The kinds Bohío's providers offer are carried by the host, each with the schema of the settings it takes.
    for id in ["bohio", "ssh", "local", "standin_a", "standin_b"] {
        kind(id);
    }
    let bohio = kind("bohio");
    assert!(
        bohio["schema"]["properties"]["endpoint"].is_object(),
        "the node's settings are described: {bohio}"
    );
    host.stop();
}

#[test]
fn an_environment_is_written_through_the_host_judged_first_and_one_an_agent_runs_in_is_not_removed()
{
    let host = Hosted::start_with_setup(config, &[]);
    let path = host.scratch.0.clone();
    let control = host.local.open("@control").expect("a link");
    let root = path.join("gamma");
    std::fs::create_dir_all(&root).expect("a folder");
    let log = path.join("gamma.log");
    let settings = json!({"root": root.to_string_lossy(), "log": log.to_string_lossy()});

    // A kind nobody offers, a setting the provider refuses and the name of this computer write nothing.
    let before = std::fs::read_to_string(path.join("canoa.cfg")).expect("canoa.cfg");
    for (name, kind, given) in [
        ("gamma", "nowhere", settings.clone()),
        ("gamma", "standin_a", json!({"root": 1})),
        ("here", "standin_a", settings.clone()),
    ] {
        let refused = ask(
            &control,
            1,
            "environments/set",
            json!({"name": name, "kind": kind, "settings": given}),
        );
        assert!(refused.is_err(), "{name} {kind} {given}: {refused:?}");
    }
    assert_eq!(
        std::fs::read_to_string(path.join("canoa.cfg")).expect("canoa.cfg"),
        before,
        "a refusal writes nothing"
    );

    let (made, _) = ask(
        &control,
        2,
        "environments/set",
        json!({"name": "gamma", "kind": "standin_a", "settings": settings}),
    )
    .expect("made");
    assert_eq!(
        (made["name"].clone(), made["restart"].clone()),
        (json!("gamma"), json!(true))
    );
    let text = std::fs::read_to_string(path.join("canoa.cfg")).expect("canoa.cfg");
    assert!(text.contains("[host.environments.gamma]"), "{text}");
    let (listed, _) = ask(&control, 3, "environments/list", json!({})).expect("listed");
    let gamma = row_named(&listed, "gamma");
    assert_eq!(gamma["state"], "ready", "{gamma}");
    assert_eq!(
        gamma["active"], false,
        "the running host serves it once it starts again"
    );
    assert_eq!(row_named(&listed, "alpha")["active"], true);

    // Changing it keeps the keys that are not the provider's: where its library is.
    ask(
        &control,
        4,
        "environments/set",
        json!({"name": "gamma", "kind": "standin_a", "settings": {"root": root.to_string_lossy(), "log": log.to_string_lossy(), "os": "linux", "home": "/home/ana"}}),
    )
    .expect("changed");
    let (listed, _) = ask(&control, 5, "environments/list", json!({})).expect("listed");
    assert_eq!(row_named(&listed, "gamma")["settings"]["os"], "linux");

    // `alpha` has an agent entry that runs in it; `gamma` has none.
    let refused =
        ask(&control, 6, "environments/remove", json!({"name": "alpha"})).expect_err("kept");
    assert!(refused.contains("placed"), "{refused}");
    ask(&control, 7, "environments/remove", json!({"name": "gamma"})).expect("removed");
    let text = std::fs::read_to_string(path.join("canoa.cfg")).expect("canoa.cfg");
    assert!(!text.contains("gamma"), "{text}");
    let missing =
        ask(&control, 8, "environments/remove", json!({"name": "gamma"})).expect_err("gone");
    assert!(missing.contains("gamma"), "{missing}");
    host.stop();
}
