#![allow(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    reason = "tests name what they use from std"
)]

use std::path::PathBuf;

use super::args::{Cli, Command};
use super::commands::adopt_legacy_name;
use crate::Config;

fn scratch(name: &str) -> PathBuf {
    let dir = crate::test_isolation::temp_dir()
        .join(format!("canoa-config-name-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a directory");
    dir
}

/// Whether the folder's file system treats `Canoa.cfg` and `canoa.cfg` as one file (Windows, and macOS by default).
fn ignores_case(dir: &std::path::Path) -> bool {
    std::fs::write(dir.join("Probe.case"), "").expect("written");
    let same = dir.join("probe.case").exists();
    std::fs::remove_file(dir.join("Probe.case")).expect("removed");
    same
}

#[test]
fn a_legacy_name_is_renamed_once_when_nothing_has_the_new_one() {
    let dir = scratch("rename");
    if ignores_case(&dir) {
        let _ = std::fs::remove_dir_all(&dir);
        return;
    }
    std::fs::write(dir.join("Canoa.cfg"), "[host]\n").expect("written");
    assert!(adopt_legacy_name(&dir.join("canoa.cfg"), &|_| ()));
    assert_eq!(
        std::fs::read_to_string(dir.join("canoa.cfg")).expect("read"),
        "[host]\n"
    );
    assert!(!dir.join("Canoa.cfg").exists());
    assert!(
        !adopt_legacy_name(&dir.join("canoa.cfg"), &|_| ()),
        "nothing is left to rename"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_legacy_name_never_replaces_the_new_one() {
    let dir = scratch("keep");
    if ignores_case(&dir) {
        let _ = std::fs::remove_dir_all(&dir);
        return;
    }
    std::fs::write(dir.join("Canoa.cfg"), "old").expect("written");
    std::fs::write(dir.join("canoa.cfg"), "new").expect("written");
    assert!(!adopt_legacy_name(&dir.join("canoa.cfg"), &|_| ()));
    assert_eq!(
        std::fs::read_to_string(dir.join("canoa.cfg")).expect("read"),
        "new"
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("Canoa.cfg")).expect("read"),
        "old"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_canoa_cfg_that_exists_is_read_by_the_new_name_where_case_is_ignored() {
    let dir = scratch("insensitive");
    if !ignores_case(&dir) {
        let _ = std::fs::remove_dir_all(&dir);
        return;
    }
    std::fs::write(dir.join("Canoa.cfg"), "[host]\n").expect("written");
    assert!(
        !adopt_legacy_name(&dir.join("canoa.cfg"), &|_| ()),
        "nothing to rename: it is the same file"
    );
    Config::load(&dir.join("canoa.cfg")).expect("the file with the old spelling loads");
    let names: Vec<_> = std::fs::read_dir(&dir)
        .expect("listed")
        .map(|entry| entry.expect("entry").file_name())
        .collect();
    assert_eq!(names, ["Canoa.cfg"], "it keeps the name it was given");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_command_line_is_well_formed() {
    Cli::command().debug_assert();
}

#[test]
fn chat_start_without_a_command() {
    let cli = Cli::try_parse_from(["canoa"]).expect("parses");
    let chat = cli.terminal_chat().expect("terminal chat");
    assert!(chat.agent.is_none() && chat.resume.is_none() && !chat.plain);
}

#[test]
fn chat_start_takes_terminal_options() {
    let cli = Cli::try_parse_from([
        "canoa", "--resume", "session", "--agent", "example", "--plain",
    ])
    .expect("parses");
    let chat = cli.terminal_chat().expect("terminal chat");
    assert_eq!(chat.agent.as_deref(), Some("example"));
    assert_eq!(
        chat.resume.as_ref().and_then(|id| id.as_deref()),
        Some("session")
    );
    assert!(chat.plain);
    let cli = Cli::try_parse_from(["canoa", "--resume", "--plain"]).expect("parses");
    assert_eq!(
        cli.terminal_chat().expect("terminal chat").resume,
        Some(None)
    );
}

#[test]
fn chat_start_options_cannot_be_combined_with_a_command() {
    for args in [
        &["--agent", "example", "serve"][..],
        &["--resume", "session", "serve"],
        &["--resume", "--plain", "serve"],
        &["--plain", "ui"],
        &["serve", "--plain"],
        &["ui", "--resume"],
    ] {
        assert!(
            Cli::try_parse_from(["canoa"].iter().chain(args)).is_err(),
            "{args:?}"
        );
    }
}

#[test]
fn chat_start_keeps_subcommands() {
    let cli =
        Cli::try_parse_from(["canoa", "ui", "--conversation", "session:agent/s1"]).expect("parses");
    assert!(cli.terminal_chat().is_none());
    let Some(Command::Ui(args)) = cli.command else {
        panic!("expected the desktop command");
    };
    assert_eq!(args.conversation.as_deref(), Some("session:agent/s1"));
    assert!(!args.locate);
    let cli = Cli::try_parse_from(["canoa", "ui", "--locate"]).expect("parses");
    assert!(matches!(cli.command, Some(Command::Ui(args)) if args.locate));
    let cli = Cli::try_parse_from(["canoa", "native-host", "chrome-extension://example/"])
        .expect("native messaging invocation parses");
    assert!(matches!(cli.command, Some(Command::NativeHost { .. })));
}

/// The help names the build's file, folder, home and program, and no other brand's.
#[test]
fn the_help_speaks_in_the_names_of_the_brand() {
    use canoa::brand::{CONFIG_FILE, HOME_DIR, PROGRAM};
    let mut command = Cli::command();
    let top = command.render_long_help().to_string();
    let serve = command
        .find_subcommand_mut("serve")
        .expect("serve")
        .render_long_help()
        .to_string();
    let config = command
        .find_subcommand_mut("check")
        .expect("check")
        .render_long_help()
        .to_string();
    assert!(top.contains(&format!("Usage: {PROGRAM}")), "{top}");
    assert!(
        top.contains(&format!("default: {HOME_DIR} in the user's home folder")),
        "{top}"
    );
    assert!(serve.contains(CONFIG_FILE), "{serve}");
    assert!(config.contains(CONFIG_FILE), "{config}");
    for shown in [&top, &serve, &config] {
        for own in ["canoa.cfg", ".canoa ", "`canoa "] {
            assert!(
                canoa::brand::PROGRAM == "canoa" || !shown.contains(own),
                "{own:?} is Canoa's own name: {shown}"
            );
        }
    }
}

#[test]
fn serve_takes_a_config_flag() {
    let cli = Cli::try_parse_from(["canoa", "serve", "--config", "x.cfg"]).expect("parses");
    let Some(Command::Serve(args)) = cli.command else {
        panic!("serve");
    };
    assert_eq!(args.config.config.as_deref(), Some("x.cfg"));
    assert!(!args.until_stdin_closes);
}

#[test]
fn serve_takes_the_web_app_with_or_without_a_directory() {
    let parsed = |args: &[&str]| {
        let cli = Cli::try_parse_from(["canoa", "serve"].iter().chain(args)).expect("parses");
        let Some(Command::Serve(args)) = cli.command else {
            panic!("serve");
        };
        (args.web, args.web_listen)
    };
    assert_eq!(parsed(&[]), (None, None));
    assert_eq!(parsed(&["--web"]), (Some(None), None));
    assert_eq!(parsed(&["--web", "--config", "x.cfg"]), (Some(None), None));
    assert_eq!(
        parsed(&["--web", "site", "--web-listen", "127.0.0.1:0"]),
        (
            Some(Some(PathBuf::from("site"))),
            Some("127.0.0.1:0".parse().expect("an address"))
        )
    );
    assert!(Cli::try_parse_from(["canoa", "serve", "--web-listen", "nowhere"]).is_err());
}

#[test]
fn a_provider_needs_its_library_and_id() {
    assert!(Cli::try_parse_from(["canoa", "provider", "--library", "x"]).is_err());
    let cli = Cli::try_parse_from([
        "canoa",
        "provider",
        "--library",
        "x",
        "--provider",
        "echo",
        "--working-root",
        "/a",
        "--working-root",
        "/b",
    ])
    .expect("parses");
    let Some(Command::Provider {
        working_roots,
        max_sessions,
        ..
    }) = cli.command
    else {
        panic!("provider");
    };
    assert_eq!(working_roots, [PathBuf::from("/a"), PathBuf::from("/b")]);
    assert_eq!(max_sessions, crate::config::DEFAULT_MAX_SESSIONS);
}

#[test]
fn only_what_a_host_runs_for_itself_counts_as_its_own() {
    let own = |args: &[&str]| {
        Cli::try_parse_from(["canoa"].iter().chain(args))
            .expect("parses")
            .is_a_hosts_own()
    };
    assert!(own(&["launch", "x"]));
    assert!(own(&["mcp-bridge"]));
    assert!(own(&["browser-mcp", "--browser", "edge"]));
    assert!(own(&["helper", "a-library", "--model", "m"]));
    assert!(own(&["hook-forward", "--channel", "x", "start"]));
    assert!(own(&["hook-forward", "--channel", "x", "env-tool"]));
    assert!(own(&["hook-forward", "--channel", "x", "env-start"]));
    assert!(own(&["hook-forward", "--channel", "x", "env-exec", "0a1b"]));
    #[cfg(unix)]
    assert!(own(&[crate::spawn::SPAWNER_COMMAND]));
    assert!(own(&["tool", "--name", "t", "--spec", "{}"]));
    assert!(own(&["provider", "--library", "x", "--provider", "p"]));
    assert!(!own(&["serve"]));
    assert!(!own(&["peers"]));
}

#[test]
fn serve_takes_allow_empty() {
    let cli = Cli::try_parse_from(["canoa", "serve", "--allow-empty"]).expect("parses");
    let Some(Command::Serve(args)) = cli.command else {
        panic!("serve");
    };
    assert!(args.allow_empty);
}

#[test]
fn serve_knows_which_library_flags_the_command_line_gave() {
    let given = |line: &[&str]| {
        let cli = Cli::try_parse_from(line).expect("parses");
        let Some(Command::Serve(args)) = cli.command else {
            panic!("serve");
        };
        args.given.0.clone()
    };
    assert!(given(&["canoa", "serve"]).is_empty());
    assert!(given(&["canoa", "serve", "--method", "noise", "--key-limit", "5"]).is_empty());
    assert_eq!(
        given(&["canoa", "serve", "--max-peers", "4"]),
        ["--max-peers"]
    );
    assert_eq!(
        given(&[
            "canoa",
            "serve",
            "--no-peer-proof",
            "--listen",
            "127.0.0.1:1"
        ]),
        ["--listen", "--no-peer-proof"]
    );
}

#[test]
fn accept_needs_a_peer() {
    assert!(Cli::try_parse_from(["canoa", "accept"]).is_err());
}

fn agent_run(args: &[&str]) -> crate::harness::AgentRun {
    let cli = Cli::try_parse_from(["canoa", "agent"].iter().chain(args)).expect("parses");
    assert!(cli.is_a_hosts_own(), "it takes the standard streams");
    let Some(Command::Agent(agent)) = cli.command else {
        panic!("agent");
    };
    agent.run()
}

#[test]
fn agent_serves_the_id_it_is_given_with_the_settings_it_is_given_and_what_a_host_narrows() {
    let run = agent_run(&[
        "claude",
        "--executable",
        "/opt/claude",
        "--model",
        "claude-haiku-5-5",
        "--effort",
        "low",
        "--setting",
        "setting_sources=[]",
        "--setting",
        "allow_client_plugins=true",
        "--setting",
        "permission_mode=plan",
        "--working-root",
        "/w",
        "--no-client-mcp-servers",
        "--max-acp-version",
        "1",
    ]);
    assert_eq!(run.id, "claude");
    assert_eq!(
        run.executable.as_deref(),
        Some(std::ffi::OsStr::new("/opt/claude"))
    );
    let settings = &run.settings;
    assert_eq!(settings["model"], "claude-haiku-5-5");
    assert_eq!(settings["effort"], "low");
    assert_eq!(settings["setting_sources"], serde_json::json!([]));
    assert_eq!(settings["allow_client_plugins"], true);
    assert_eq!(settings["permission_mode"], "plan", "text stays text");
    assert_eq!(settings["client_mcp_servers"], false);
    assert_eq!(settings["max_acp_version"], 1);
    assert_eq!(run.roots, [PathBuf::from("/w")]);

    let bare = agent_run(&["claude"]);
    assert!(
        bare.settings.is_empty(),
        "a setting nobody gave is the provider's own: {:?}",
        bare.settings
    );
    assert!(!bare.access_asked && bare.roots.is_empty());
}

#[test]
fn agent_takes_a_cache_lifetime_for_any_agent() {
    use coqui_acp_api::CacheLifetime;
    for lifetime in crate::config::CACHE_LIFETIMES {
        assert_eq!(
            agent_run(&["claude", "--cache-lifetime", lifetime]).lifetime,
            crate::config::cache_lifetime_named(lifetime).expect("a lifetime")
        );
    }
    assert_eq!(agent_run(&["codex"]).lifetime, CacheLifetime::Default);
    assert!(
        Cli::try_parse_from(["canoa", "agent", "claude", "--cache-lifetime", "forever"]).is_err()
    );
}

/// Whether the provider of `run` takes the settings `canoa agent` would give it.
fn provider_takes(run: &crate::harness::AgentRun) -> Result<(), String> {
    let registry = crate::kind::registry(None).map_err(|e| e.to_string())?;
    let settings = run.provider_settings(&registry)?;
    crate::kind::Harness::new(
        &registry,
        &run.id,
        (&settings, &crate::config::Settings::default()),
        false,
        Vec::new(),
        std::sync::Arc::default(),
    )
    .map(|_| ())
    .map_err(|error| error.to_string())
}

#[test]
fn the_command_lines_that_start_an_agent_are_accepted_by_every_bundled_agents_provider() {
    // What the host's tests and documents start `canoa agent` with, and what every agent takes alike (a flag that sets a provider setting is
    // left out of the loop over every agent: a provider need not declare it, and says so).
    let documented: [&[&str]; 3] = [
        &[
            "claude",
            "--executable",
            "none",
            "--setting",
            "setting_sources=[\"user\",\"project\"]",
            "--setting",
            "allow_client_plugins=true",
        ],
        &["claude", "--executable", "none"],
        &["codex", "--executable", "none"],
    ];
    for args in documented {
        let run = agent_run(args);
        provider_takes(&run).unwrap_or_else(|why| panic!("{args:?}: {why}"));
    }
    for id in crate::bundled::harnesses() {
        let run = agent_run(&[
            id,
            "--executable",
            "none",
            "--working-root",
            "/w",
            "--cache-lifetime",
            "short",
        ]);
        provider_takes(&run).unwrap_or_else(|why| panic!("{id}: {why}"));
    }
}

#[test]
fn a_canoa_cfg_from_two_layers_dispatches_cleanly() {
    let dir = scratch("two-layers");
    std::fs::write(dir.join("Canoa.cfg"), "[host]\n").expect("written");
    Config::load(&dir.join("Canoa.cfg")).expect("loads");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn agent_takes_the_access_every_agent_takes_the_same_way_and_any_id() {
    use coqui_acp_harness::{Access, Approvals, Sandbox};
    let run = agent_run(&[
        "codex",
        "--approvals",
        "edits",
        "--sandbox",
        "workspace",
        "--no-network",
    ]);
    let mut expected = Access::STANDARD;
    expected.approvals = Approvals::Edits;
    expected.sandbox = Sandbox::Workspace;
    expected.network = false;
    assert_eq!(run.access, Some(expected.to_json()));
    assert!(run.access_asked);
    assert_eq!(
        agent_run(&["claude"]).access,
        Some(Access::STANDARD.to_json()),
        "no flag asks for the standard access, the same for every agent"
    );
    // The id is whatever the host carries: the command line does not know which.
    assert_eq!(agent_run(&["gemini"]).id, "gemini");
    for wrong in [
        &["codex", "--permission-mode", "plan"][..],
        &["codex", "--approval-policy", "never"],
        &["claude", "--sandbox", "workspace-write"],
        &["claude", "--max-acp-version", "3"],
        &["claude", "--setting", "no-equals-sign"],
        &["claude", "--setting", "=empty"],
        &[],
    ] {
        assert!(
            Cli::try_parse_from(["canoa", "agent"].iter().chain(wrong)).is_err(),
            "{wrong:?}"
        );
    }
}

#[test]
fn the_command_line_parses_from_a_thread_with_a_small_stack() {
    // A debug build's parse needs more than the 1 MiB a Windows main thread has; it must not depend on the caller's stack.
    let parsed = std::thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(|| Cli::try_parse_from(["canoa", "peers"]).is_ok())
        .expect("a thread starts")
        .join()
        .expect("the parse does not overflow");
    assert!(parsed);
}

#[test]
fn stop_hook_writes_before_confirming_and_prints_once() {
    use std::sync::Mutex;

    struct HookFront {
        home: PathBuf,
        stderr: Mutex<Vec<String>>,
        state_during_write: Mutex<Option<canoa_asks::model::Sending>>,
        fail_write: bool,
    }

    impl super::Front for HookFront {
        fn print(&self, _line: &str) -> std::io::Result<()> {
            Ok(())
        }
        fn say(&self, line: &str) {
            self.stderr.lock().unwrap().push(line.to_owned());
        }
        fn write_err(&self, line: &str) -> std::io::Result<()> {
            // Observe the stored ask while writing stderr: it must still be in flight (not confirmed yet).
            let asks = canoa_asks::store::Asks::open(&self.home.join("asks")).unwrap();
            let ask = asks.get("a1").unwrap().expect("a1");
            *self.state_during_write.lock().unwrap() = Some(ask.sending);
            if self.fail_write {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::BrokenPipe,
                    "stderr closed",
                ));
            }
            self.stderr.lock().unwrap().push(line.to_owned());
            Ok(())
        }
        fn when_input_closes(
            &self,
            _status: u8,
            _then: Box<dyn FnOnce() + Send>,
        ) -> std::io::Result<()> {
            Ok(())
        }
        fn program(&self) -> std::io::Result<super::Program> {
            Err(std::io::Error::other("unused"))
        }
        fn home(&self) -> Option<PathBuf> {
            Some(self.home.clone())
        }
        fn holder(&self) -> &str {
            "test"
        }
        fn ask(&self, _prompt: &str, _secret: bool) -> std::io::Result<Option<String>> {
            Ok(None)
        }
    }

    let seed = |name: &str| {
        let dir = scratch(name);
        let home = dir.join("home");
        std::fs::create_dir_all(&home).unwrap();
        let asks = canoa_asks::store::Asks::open(&home.join("asks")).unwrap();
        let who = canoa_asks::tools::Who {
            session: "ext:stop".to_owned(),
            workspace: String::new(),
            agent: None,
        };
        let call = canoa::session_service::ToolCall::new("ask_add", r#"{"title":"Ship?"}"#)
            .in_session(Some("ext:stop".to_owned()), Vec::new());
        let done = canoa_asks::tools::run(
            &asks,
            &canoa_asks::config::Config::default(),
            &who,
            &call,
            1000,
        );
        assert!(done.added.is_some());
        let ctrl = canoa::session_service::ControlCall::new(
            "answer",
            r#"{"id":"a1","revision":1,"text":"Go ahead"}"#,
        );
        let answered = canoa_asks::control::run(&asks, &ctrl, 1001);
        assert!(answered.reply.refusal.is_none());
        (dir, home)
    };

    // Case 1: write succeeds -> written while still in flight, then confirmed, then exit status 2 with no duplicate print.
    let (dir_ok, home_ok) = seed("stop-hook-ok");
    let front_ok = HookFront {
        home: home_ok.clone(),
        stderr: Mutex::new(Vec::new()),
        state_during_write: Mutex::new(None),
        fail_write: false,
    };
    let parsed = Cli::try_parse_from([
        "canoa",
        "asks",
        "waiting",
        "--session",
        "ext:stop",
        "--stop-hook",
    ])
    .expect("parses");
    let err = super::run(parsed, &front_ok).expect_err("stop hook exits with status 2");
    assert_eq!(err.status, 2);
    assert!(
        err.why.is_empty(),
        "words must be written before confirming, not returned to main to print after: {err:?}"
    );
    assert_eq!(
        *front_ok.state_during_write.lock().unwrap(),
        Some(canoa_asks::model::Sending::InFlight),
        "ask must still be in flight until stderr write succeeds"
    );
    let said = front_ok.stderr.lock().unwrap();
    assert_eq!(said.len(), 1, "printed once: {said:?}");
    assert!(said[0].contains("Go ahead"), "{said:?}");
    let after_ok = canoa_asks::store::Asks::open(&home_ok.join("asks"))
        .unwrap()
        .get("a1")
        .unwrap()
        .unwrap();
    assert_eq!(after_ok.state, canoa_asks::model::State::Delivered);
    let _ = std::fs::remove_dir_all(&dir_ok);

    // Case 2: stderr write fails -> ask is marked not_confirmed (never delivered), exit status 1.
    let (dir_fail, home_fail) = seed("stop-hook-fail");
    let front_fail = HookFront {
        home: home_fail.clone(),
        stderr: Mutex::new(Vec::new()),
        state_during_write: Mutex::new(None),
        fail_write: true,
    };
    let parsed = Cli::try_parse_from([
        "canoa",
        "asks",
        "waiting",
        "--session",
        "ext:stop",
        "--stop-hook",
    ])
    .expect("parses");
    let err = super::run(parsed, &front_fail).expect_err("write failure exits non-zero");
    assert_eq!(err.status, 1);
    let after_fail = canoa_asks::store::Asks::open(&home_fail.join("asks"))
        .unwrap()
        .get("a1")
        .unwrap()
        .unwrap();
    assert_eq!(after_fail.state, canoa_asks::model::State::Answered);
    assert_eq!(after_fail.sending, canoa_asks::model::Sending::NotConfirmed);
    let _ = std::fs::remove_dir_all(&dir_fail);
}

#[test]
fn asks_json_output_escapes_direction_marks_for_terminals() {
    use std::sync::Mutex;

    struct CaptureFront {
        home: PathBuf,
        stdout: Mutex<Vec<String>>,
    }

    impl super::Front for CaptureFront {
        fn print(&self, line: &str) -> std::io::Result<()> {
            self.stdout.lock().unwrap().push(line.to_owned());
            Ok(())
        }
        fn say(&self, _line: &str) {}
        fn when_input_closes(
            &self,
            _status: u8,
            _then: Box<dyn FnOnce() + Send>,
        ) -> std::io::Result<()> {
            Ok(())
        }
        fn program(&self) -> std::io::Result<super::Program> {
            Err(std::io::Error::other("unused"))
        }
        fn home(&self) -> Option<PathBuf> {
            Some(self.home.clone())
        }
        fn holder(&self) -> &str {
            "test"
        }
        fn ask(&self, _prompt: &str, _secret: bool) -> std::io::Result<Option<String>> {
            Ok(None)
        }
    }

    let dir = scratch("asks-json-esc");
    let home = dir.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let asks = canoa_asks::store::Asks::open(&home.join("asks")).unwrap();
    let who = canoa_asks::tools::Who {
        session: "ext:esc".to_owned(),
        workspace: String::new(),
        agent: None,
    };
    let call = canoa::session_service::ToolCall::new("ask_add", r#"{"title":"Direction check"}"#)
        .in_session(Some("ext:esc".to_owned()), Vec::new());
    let done = canoa_asks::tools::run(
        &asks,
        &canoa_asks::config::Config::default(),
        &who,
        &call,
        1000,
    );
    assert!(done.added.is_some());
    // Person text may carry raw direction marks (U+202E); terminal JSON output must escape them as \u202e.
    let raw_rlo = "safe \u{202e}txt.exe";
    let params = serde_json::json!({"id": "a1", "revision": 1, "text": raw_rlo}).to_string();
    let ctrl = canoa::session_service::ControlCall::new("answer", params);
    assert!(
        canoa_asks::control::run(&asks, &ctrl, 1001)
            .reply
            .refusal
            .is_none()
    );
    drop(asks);

    let front = CaptureFront {
        home: home.clone(),
        stdout: Mutex::new(Vec::new()),
    };
    let parsed = Cli::try_parse_from(["canoa", "asks", "show", "a1", "--json"]).expect("parses");
    super::run(parsed, &front).expect("show succeeds");
    let line = front.stdout.lock().unwrap().join("\n");
    assert!(
        !line.contains('\u{202e}'),
        "raw direction mark must be escaped for terminals: {line:?}"
    );
    assert!(
        line.contains("\\u202e"),
        "expected \\u202e escape: {line:?}"
    );
    let decoded: serde_json::Value = serde_json::from_str(&line).expect("valid json");
    assert_eq!(decoded["ask"]["answer"]["text"], raw_rlo);
    let _ = std::fs::remove_dir_all(&dir);
}
